
const NL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

fn nl_read() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::*;
    let (key, val): (Vec<u16>, Vec<u16>) = (NL_KEY.encode_utf16().chain([0]).collect(), "Data".encode_utf16().chain([0]).collect());
    let mut buf = vec![0u8; 256];
    let mut len = buf.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut len) };
    (r == 0).then(|| {
        buf.truncate(len as usize);
        buf
    })
}

/// The night-light state the blob says (None: no blob or a layout we do not know).
pub fn night_light_of(d: &[u8]) -> Option<bool> {
    match d.get(18)? {
        0x15 => Some(true),
        0x13 => Some(false),
        _ => None,
    }
}

/// The blob switched to `on`, with its change counter bumped so Windows applies it; None when it is already so or unknown.
pub fn night_light_blob(d: &[u8], on: bool) -> Option<Vec<u8>> {
    if night_light_of(d)? == on || d.len() < 25 {
        return None;
    }
    let mut v = d.to_vec();
    v[18] = if on { 0x15 } else { 0x13 };
    if on {
        v.splice(23..23, [0x10, 0x00]);
    } else {
        v.drain(23..25);
    }
    if let Some(b) = v[10..15].iter_mut().find(|b| **b != 0xff) {
        *b += 1;
    }
    Some(v)
}

/// Without Explorer Windows' own night light stops working after sleep (#225): then the tile switches WinRust Settings'
/// filter, the same one as on its Display page.
fn own_filter() -> Option<std::path::PathBuf> {
    // looked for once: the tile's arrow asks on every pointer move over the panel
    static EXE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let exe = EXE.get_or_init(crate::winrust_settings);
    exe.clone().filter(|_| !crate::EXPLORER_UP.load(std::sync::atomic::Ordering::Relaxed))
}

const NIGHT_KEY: &str = r"HKCU\Software\WinRust\NightLight";

/// The filter's strengths, light to strong: the same as WinRust Settings' Display page.
pub const NIGHT_STEPS: [u32; 5] = [5500, 4800, 4200, 3600, 2500];

/// Whether the tile can pick a strength: only WinRust Settings' own filter has them, Windows' night light has one.
pub fn night_strengths() -> bool {
    own_filter().is_some()
}

/// The own filter's strength in Kelvin, 0 when it is off.
pub fn night_kelvin() -> u32 {
    winrust_common::reg::get_dword(NIGHT_KEY, "Kelvin").unwrap_or(0)
}

/// Turns the own filter on at `k` Kelvin, or off with 0; WinRust Settings remembers it as the strength to come back to.
pub fn set_night_kelvin(k: u32) -> bool {
    if k == 0 {
        return set_night_light(false);
    }
    let Some(exe) = own_filter() else { return false };
    set_windows_night_light(false); // only one filter at a time
    std::process::Command::new(exe).args(["--nightset", &k.to_string()]).status().is_ok()
}

pub fn night_light() -> Option<bool> {
    let windows = nl_read().as_deref().and_then(night_light_of);
    if own_filter().is_none() {
        return windows;
    }
    let own = night_kelvin() > 0;
    Some(own || windows == Some(true))
}

pub fn set_night_light(on: bool) -> bool {
    let Some(exe) = own_filter() else { return set_windows_night_light(on) };
    if !on {
        set_windows_night_light(false); // whichever of the two was on
        // remember the strength in use (Settings writes it too; this covers a strength set before it did)
        if let Some(k) = winrust_common::reg::get_dword(NIGHT_KEY, "Kelvin").filter(|&k| k > 0) {
            winrust_common::reg::set_dword(NIGHT_KEY, "LastKelvin", k);
        }
    }
    // back on at the strength chosen last, not a fixed light one; 4800 K the first time
    let k = if on { winrust_common::reg::get_dword(NIGHT_KEY, "LastKelvin").filter(|&k| k > 0).unwrap_or(4800) } else { 0 };
    std::process::Command::new(exe).args(["--nightset", &k.to_string()]).status().is_ok()
}

fn set_windows_night_light(on: bool) -> bool {
    use windows_sys::Win32::System::Registry::*;
    let Some(v) = nl_read().and_then(|d| night_light_blob(&d, on)) else { return false };
    let (key, val): (Vec<u16>, Vec<u16>) = (NL_KEY.encode_utf16().chain([0]).collect(), "Data".encode_utf16().chain([0]).collect());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), REG_BINARY, v.as_ptr() as _, v.len() as u32) == 0 }
}

// ---- media (#166): what plays now, through Windows' media sessions (the same source as the volume flyout's player) ----
