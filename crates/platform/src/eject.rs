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

fn hotplug(letter: char) -> bool {
    unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(format!(r"\\.\{letter}:")), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) else {
            return false;
        };
        // STORAGE_PROPERTY_QUERY { StorageDeviceHotplugProperty, PropertyStandardQuery }
        let query = [7u32, 0, 0];
        let (mut out, mut n) = (Hotplug::default(), 0u32);
        let done = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, Some(query.as_ptr() as _), 12, Some(&mut out as *mut Hotplug as _), size_of::<Hotplug>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.is_ok() && (out.device_hotplug != 0 || out.media_hotplug != 0)
    }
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

/// Every drive that can be let go: removable media, optical, hotplug disks.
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
            kind == REMOVABLE || kind == CDROM || (kind == FIXED && hotplug(*l))
        })
        .map(|letter| Drive { label: label(letter), letter })
        .collect()
}

/// Lock, dismount, eject. False when something still holds the volume.
pub fn eject(letter: char) -> bool {
    unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(format!(r"\\.\{letter}:")), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) else {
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
        let done = locked && call(FSCTL_DISMOUNT_VOLUME) && call(IOCTL_STORAGE_EJECT_MEDIA);
        if locked {
            call(FSCTL_UNLOCK_VOLUME);
        }
        let _ = CloseHandle(h);
        done
    }
}
