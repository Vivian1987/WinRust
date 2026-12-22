use super::*;

pub(super) fn lcd_io(code: u32, input: Option<[u8; 3]>) -> Option<[u8; 3]> {
    use windows_sys::Win32::{
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::IO::DeviceIoControl,
    };
    unsafe {
        let h = CreateFileW(wide(r"\\.\LCD").as_ptr(), 0xC000_0000, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let (mut out, mut n) = ([0u8; 3], 0u32);
        let ok = match input {
            Some(i) => DeviceIoControl(h, code, i.as_ptr().cast(), 3, null_mut(), 0, &mut n, null_mut()),
            None => DeviceIoControl(h, code, null(), 0, out.as_mut_ptr().cast(), 3, &mut n, null_mut()),
        } != 0;
        CloseHandle(h);
        ok.then_some(out)
    }
}

/// The screen's brightness as the panel's driver gives it, None when there is no such panel (a desktop monitor).
/// Never WMI: the island asks twice a second.
pub(crate) fn brightness_fast() -> Option<i32> {
    let ac = unsafe {
        let mut s: windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS = zeroed();
        windows_sys::Win32::System::Power::GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus == 1
    };
    lcd_io(0x23_0498, None).map(|b| if ac { b[1] } else { b[2] } as i32).filter(|v| *v <= 100)
}

pub(in crate::fly) fn read_brightness() -> i32 {
    let ac = unsafe {
        let mut s: windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS = zeroed();
        windows_sys::Win32::System::Power::GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus == 1
    };
    lcd_io(0x23_0498, None).map(|b| if ac { b[1] } else { b[2] } as i32).filter(|v| *v <= 100).or_else(|| {
        // no answer from the driver: WMI (some panels only show up there)
        crate::wmi::int(r"root\WMI", "SELECT CurrentBrightness FROM WmiMonitorBrightness", "CurrentBrightness")
    }).unwrap_or(-1)
}

pub(in crate::fly) fn set_brightness(v: i32) {
    std::thread::spawn(move || {
        let b = v.clamp(0, 100) as u8;
        if lcd_io(0x23_049C, Some([3, b, b])).is_none() {
            crate::wmi::set_brightness(b);
        }
        wake_reads(BRIGHTNESS_CHANGED);
    });
}

