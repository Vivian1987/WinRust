//! The battery of connected devices (mice, keyboards, headsets, controllers) beside the PC's own battery on the bar.
//! Windows' Bluetooth battery property covers most of them; a DualSense, a Logitech receiver's mouse and an Arctis Nova 7
//! keep their level in their own HID reports, asked for here.
//! Polled every 30 s on a thread: SetupAPI walks every device of the PC, too slow for the bar's 1 s tick.

use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{Mutex, Once},
    time::Duration,
};
use windows_sys::{
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*, Properties::DEVPKEY_Device_FriendlyName},
        Foundation::{CloseHandle, DEVPROPKEY, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile},
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::GUID,
};

#[derive(Clone, Hash, PartialEq, Debug)]
pub(crate) struct Dev {
    pub name: String,
    pub pct: u8,
    pub glyph: &'static str, // Segoe Fluent Icons
}

static DEVS: Mutex<Vec<Dev>> = Mutex::new(Vec::new());

const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 }; // DEVPKEY_Bluetooth_Battery
const CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29), pid: 15 }; // a paired device's node stays "present" while it is off
const CLASS: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 10 }; // DEVPKEY_Bluetooth_ClassOfDevice

/// The devices last seen with a battery level, in a stable order.
pub(crate) fn list() -> Vec<Dev> {
    DEVS.lock().map(|d| d.clone()).unwrap_or_default()
}

/// Starts the polling thread (once).
pub(crate) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| loop {
            let mut v = unsafe { bluetooth() };
            let ds = v.iter().any(|d| d.name.contains("DualSense"));
            for d in unsafe { hid_devices(ds) } {
                if !v.iter().any(|x| x.name == d.name) {
                    v.push(d);
                }
            }
            if let Ok(mut d) = DEVS.lock() {
                *d = v;
            }
            std::thread::sleep(Duration::from_secs(30));
        });
    });
}

unsafe fn prop(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let (mut ty, mut n, mut buf) = (0u32, 0u32, [0u8; 512]);
    let ok = unsafe { SetupDiGetDevicePropertyW(set, info, key, &mut ty, buf.as_mut_ptr(), buf.len() as u32, &mut n, 0) } != 0;
    ok.then(|| buf[..n as usize].to_vec())
}

unsafe fn bluetooth() -> Vec<Dev> {
    let mut out: Vec<Dev> = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return out;
        }
        let mut info: SP_DEVINFO_DATA = zeroed();
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let mut i = 0;
        while SetupDiEnumDeviceInfo(set, i, &mut info) != 0 {
            i += 1;
            let Some(&pct) = prop(set, &info, &BATTERY).as_deref().and_then(<[u8]>::first) else { continue };
            // DEVPROP_TYPE_BOOLEAN: 0 = false; no such property = a device that does not say, taken as connected
            if pct > 100 || prop(set, &info, &CONNECTED).is_some_and(|c| c.first() == Some(&0)) {
                continue;
            }
            let name = prop(set, &info, &DEVPKEY_Device_FriendlyName).map(|b| utf16(&b)).unwrap_or_default();
            if name.is_empty() || out.iter().any(|d| d.name == name) {
                continue; // one device can carry the level on several of its nodes
            }
            let cod = prop(set, &info, &CLASS).and_then(|c| c.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))).unwrap_or(0);
            out.push(Dev { glyph: glyph(cod, &name), name, pct });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

fn utf16(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&w)
}

/// The icon by the Bluetooth class of device, else by the name.
fn glyph(cod: u32, name: &str) -> &'static str {
    let (major, minor) = ((cod >> 8) & 0x1f, (cod >> 2) & 0x3f);
    let (mouse, keyboard, pad, audio) = ("\u{E962}", "\u{E765}", "\u{E7FC}", "\u{E7F6}");
    match (major, minor & 0x30, minor & 0x0f) {
        (4, _, _) => return audio,
        (5, 0x20, _) => return mouse,
        (5, 0x10, _) => return keyboard,
        (5, _, 1 | 2) => return pad,
        _ => {}
    }
    let n = name.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| n.contains(w));
    if has(&["mouse", "souris", "mx master", "mx anywhere"]) {
        mouse
    } else if has(&["keyboard", "clavier", "keys"]) {
        keyboard
    } else if has(&["controller", "manette", "gamepad", "dualsense", "xbox"]) {
        pad
    } else if has(&["head", "casque", "buds", "airpods", "ear", "audio", "speaker", "wh-", "wf-"]) {
        audio
    } else {
        "\u{E702}" // Bluetooth
    }
}


mod hid;

use hid::hid_devices;
#[cfg(test)]
use hid::{hidpp_pair, arctis_level, battery_of_report};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_by_class_then_name() {
        assert_eq!(glyph(0x2508, "Wireless Controller"), "\u{E7FC}"); // DualSense: peripheral, gamepad
        assert_eq!(glyph(0x0580, "x"), "\u{E962}"); // peripheral, pointing
        assert_eq!(glyph(0x240404, "x"), "\u{E7F6}"); // audio, headset
        assert_eq!(glyph(0, "MX Master 3S"), "\u{E962}");
        assert_eq!(glyph(0, "Galaxy S25+"), "\u{E702}");
    }

    #[test]
    fn dualsense_report_level() {
        let mut bt = [0u8; 78];
        bt[0] = 0x31;
        bt[54] = 0x07; // discharging, level 7
        assert_eq!(battery_of_report(&bt), Some(75));
        bt[54] = 0x2a; // full
        assert_eq!(battery_of_report(&bt), Some(100));
        let mut usb = [0u8; 64];
        usb[0] = 0x01;
        usb[53] = 0x1a; // charging, level 10
        assert_eq!(battery_of_report(&usb), Some(100));
        assert_eq!(battery_of_report(&[0x01; 10]), None); // Bluetooth's short report has no battery
    }

    #[test]
    fn arctis_answer() {
        assert_eq!(arctis_level(&[0x00, 0xb0, 0x02, 0x4f, 0x00, 0x64]), Some(79)); // read from a Nova 7 Gen 2 that was on
        assert_eq!(arctis_level(&[0x00, 0xb0, 0x00, 0x00]), None); // headset off
        assert_eq!(arctis_level(&[0x00, 0xb7, 0x4f]), None); // an answer to something else
    }

    #[test]
    fn hidpp_collections_pair_up() {
        let short = r"\\?\hid#vid_046d&pid_c547&mi_02&col01#c&1eeec483&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let long = r"\\?\hid#vid_046d&pid_c547&mi_02&col02#c&1eeec483&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let other = r"\\?\hid#vid_046d&pid_c547&mi_02&col02#c&99999999&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(hidpp_pair(short, long));
        assert!(!hidpp_pair(short, other));
        assert!(!hidpp_pair(short, short));
    }
}
