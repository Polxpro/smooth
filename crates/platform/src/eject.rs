//! Removable drives, and letting them go without Explorer's slow menu.
//! Listing is a bitmask and a type check; ejecting locks the volume,
//! dismounts it and asks the media to eject, all in-process.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub letter: char,
    /// The volume label, empty when the drive has none.
    pub label: String,
}

/// STORAGE_HOTPLUG_INFO, asked for by hand so fixed USB disks count too.
#[repr(C)]
#[derive(Default)]
struct Hotplug {
    size: u32,
    media_removable: u8,
    media_hotplug: u8,
    device_hotplug: u8,
    write_cache_override: u8,
}

/// IOCTL_STORAGE_GET_HOTPLUG_INFO; the windows crate may not name it.
/// (The property-query id 7 an earlier version used is seek-penalty, not
/// hotplug, which is why USB SSD enclosures never showed up.)
const GET_HOTPLUG_INFO: u32 = 0x002d_0c14;

fn open(letter: char, access: u32) -> Option<HANDLE> {
    unsafe {
        CreateFileW(&HSTRING::from(format!(r"\\.\{letter}:")), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()
    }
}

fn hotplug(h: HANDLE) -> bool {
    unsafe {
        let (mut out, mut n) = (Hotplug::default(), 0u32);
        let done = DeviceIoControl(h, GET_HOTPLUG_INFO, None, 0, Some(&mut out as *mut Hotplug as _), size_of::<Hotplug>() as u32, Some(&mut n), None);
        done.is_ok() && (out.device_hotplug != 0 || out.media_hotplug != 0 || out.media_removable != 0)
    }
}

/// STORAGE_DEVICE_DESCRIPTOR by byte offset: RemovableMedia at 10,
/// BusType at 28. A USB SSD enclosure reports DRIVE_FIXED, but its bus
/// still says USB, and that is what makes it ejectable.
fn on_removable_bus(h: HANDLE) -> bool {
    // STORAGE_BUS_TYPE values that can be unplugged.
    const BUS_1394: u32 = 4;
    const BUS_USB: u32 = 7;
    const BUS_SD: u32 = 12;
    const BUS_MMC: u32 = 13;
    unsafe {
        // STORAGE_PROPERTY_QUERY { StorageDeviceProperty, PropertyStandardQuery }
        let query = [0u32, 0, 0];
        let (mut out, mut n) = ([0u8; 1024], 0u32);
        let done = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, Some(query.as_ptr() as _), 12, Some(out.as_mut_ptr() as _), out.len() as u32, Some(&mut n), None);
        if done.is_err() || n < 32 {
            return false;
        }
        let bus = u32::from_le_bytes(out[28..32].try_into().unwrap());
        out[10] != 0 || [BUS_USB, BUS_1394, BUS_SD, BUS_MMC].contains(&bus)
    }
}

fn ejectable(letter: char) -> bool {
    // No-access opens answer queries on most volumes; some enclosures
    // want read access before they talk.
    let Some(h) = open(letter, 0).or_else(|| open(letter, GENERIC_READ.0)) else {
        return false;
    };
    let yes = hotplug(h) || on_removable_bus(h);
    unsafe {
        let _ = CloseHandle(h);
    }
    yes
}

fn label(letter: char) -> String {
    unsafe {
        let mut name = [0u16; 261];
        let root = HSTRING::from(format!("{letter}:\\"));
        if GetVolumeInformationW(&root, Some(&mut name), None, None, None, None).is_err() {
            return String::new();
        }
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..end])
    }
}

/// Every drive that can be let go: removable media, optical, and fixed
/// disks on a bus that unplugs (USB SSD enclosures above all).
pub fn drives() -> Vec<Drive> {
    // GetDriveTypeW kinds; the windows crate does not export the names.
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const CDROM: u32 = 5;
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .filter(|l| mask & (1 << (*l as u32 - 'A' as u32)) != 0)
        .filter(|l| {
            let kind = unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) };
            kind == REMOVABLE || kind == CDROM || (kind == FIXED && ejectable(*l))
        })
        .map(|letter| Drive { label: label(letter), letter })
        .collect()
}

/// Lock, dismount, eject. False when something still holds the volume.
pub fn eject(letter: char) -> bool {
    unsafe {
        let Some(h) = open(letter, GENERIC_READ.0 | GENERIC_WRITE.0) else {
            return false;
        };
        let mut n = 0u32;
        let mut call = |code: u32| DeviceIoControl(h, code, None, 0, None, 0, Some(&mut n), None).is_ok();
        // A just-closed file can hold the lock for a moment; give it a few tries.
        let locked = (0..10).any(|i| {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            call(FSCTL_LOCK_VOLUME)
        });
        let dismounted = locked && call(FSCTL_DISMOUNT_VOLUME);
        // Fixed USB disks have no media to eject and refuse that call;
        // locked and dismounted is already flushed and safe to unplug.
        if dismounted {
            let _ = call(IOCTL_STORAGE_EJECT_MEDIA);
        }
        let done = dismounted;
        if locked {
            call(FSCTL_UNLOCK_VOLUME);
        }
        let _ = CloseHandle(h);
        done
    }
}
