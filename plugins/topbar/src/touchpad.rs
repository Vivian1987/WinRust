//! The three-finger touchpad swipes the bar takes over from Explorer while it replaces its taskbar.
//!
//! Explorer is not raced for them: while the bar runs, Windows' own swipe setting hands those directions to nobody (swipes.rs
//! has the plan, this file writes it and tells Explorer, the way Settings does), and the user's values come back when the bar
//! stops, also after a crash (`--restore`, or the next start). The pad's contacts come through Raw Input (the bar only listens:
//! every report still reaches Windows), ptp.rs puts them together into frames and gesture.rs recognizes the swipe.

use super::*;
use gesture::{Act, Tracker};
use ptp::{Axis, Frames};
use swipes::{Backup, Raw, Take};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidP_GetCaps, HidP_GetUsageValue, HidP_GetUsages, HidP_GetValueCaps, HidP_Input,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT, RAWHID, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK,
    RIDEV_REMOVE, RIDI_PREPARSEDDATA, RID_INPUT, RIM_TYPEHID, RegisterRawInputDevices,
};

const DIGITIZER: u16 = 0x0D; // HID usage page: digitizers
const TOUCH_PAD: u16 = 0x05;
const TIP_SWITCH: u16 = 0x42;
const CONTACT_COUNT: u16 = 0x54;
const GENERIC: u16 = 0x01; // HID usage page: generic desktop
const X: u16 = 0x30;
const Y: u16 = 0x31;
/// When no physical size is given: a common touchpad width, with square logical units.
const FALLBACK_WIDTH_MM: f32 = 100.0;

/// A precision touchpad reports continuously while a finger touches; this long without a report, every finger is gone
/// (the report saying so was lost) and the gesture ends as if they were lifted.
const QUIET_MS: u64 = 250;
const LIFT_TIMER: usize = 0x5450; // on the bar, with a procedure of its own

/// Explorer's settings cache, reached as a service of the immersive shell: what Settings calls after writing a touchpad value.
/// Its first method re-reads one value by id (swipes::IDS) and tells the shell's parts that it changed; its third reads the value
/// it holds.
#[windows::core::interface("4214f6fa-eb36-4e2f-9ca2-23fdc1832df7")]
unsafe trait IShellSettingsCache: windows::core::IUnknown {
    fn setting_changed(&self, id: u32) -> windows::core::HRESULT;
    fn unused(&self) -> windows::core::HRESULT; // not called: holds the second method's place
    fn value(&self, id: u32, out: *mut u32) -> windows::core::HRESULT;
}
const CLSID_IMMERSIVE_SHELL: windows::core::GUID = windows::core::GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const SID_SETTINGS_CACHE: windows::core::GUID = windows::core::GUID::from_u128(0x53660488_8855_460b_a9ab_5cfc6b5012ca);
/// What the cache sends round (WM_SETTINGCHANGE) once it re-read a value, ours or Settings'.
const CACHE_CHANGED: &str = "SettingsCacheChangeMessage";

/// One touchpad: its HID report layout, the X and Y axes of each finger collection, its frame in the making and its gesture.
struct Pad {
    pp: Vec<u64>, // HIDP_PREPARSED_DATA, kept 8-byte aligned
    fingers: Vec<(u16, Axis, Axis)>, // (link collection, X, Y)
    frames: Frames,
    track: Tracker,
    last: u64, // GetTickCount64 at its last report
}

thread_local! {
    /// The pads seen, by device handle; None for a device that is no usable precision touchpad (not looked at again).
    static PADS: RefCell<Vec<(isize, Option<Pad>)>> = const { RefCell::new(Vec::new()) };
    static BUF: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) }; // one WM_INPUT's data, kept between messages
    /// What the bar does per swipe direction, from the user's setting (swipes::plan).
    static TAKE: Cell<[Take; 4]> = const { Cell::new([Take::None; 4]) };
    /// The values the bar gave Windows, to tell its own write coming back from a change the user made in Settings.
    static WRITTEN: Cell<Option<Raw>> = const { Cell::new(None) };
    /// Our switcher is open for a swipe.
    static SWIPING: Cell<bool> = const { Cell::new(false) };
}

fn backup_file() -> PathBuf {
    appdata_file("topbar-touchpad-swipes.txt")
}

fn saved_backup() -> Option<Backup> {
    swipes::decode(&std::fs::read_to_string(backup_file()).ok()?)
}

/// Replaces the backup file whole: written beside it, then renamed over it, so a kill never leaves half a file.
fn save_backup(user: Raw, settled: bool) -> bool {
    let file = backup_file();
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, swipes::encode(Backup { user, settled })).is_ok() && std::fs::rename(&tmp, &file).is_ok()
}

fn read_windows() -> Raw {
    Raw(swipes::VALUES.map(|name| i18n::reg::get_dword(swipes::KEY, name)))
}

fn write_windows(r: Raw) -> bool {
    swipes::VALUES.iter().zip(r.0).fold(true, |ok, (name, v)| {
        ok & match v {
            Some(v) => i18n::reg::set_dword(swipes::KEY, name, v),
            None => i18n::reg::delete_value(swipes::KEY, name),
        }
    })
}

/// Explorer's settings cache. Immersive Shell runs as the interactive user (its AppID's RunAs), so this reaches the user's
/// Explorer from an elevated bar too. None: no Explorer (it reads the values when it starts).
unsafe fn settings_cache() -> Option<IShellSettingsCache> {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IServiceProvider};
    CoCreateInstance::<_, IServiceProvider>(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER)
        .and_then(|sp| sp.QueryService::<IShellSettingsCache>(&SID_SETTINGS_CACHE))
        .ok()
}

/// The cache re-reads the five values under one set of ids (what Settings does after writing one), so a change applies at once.
/// A set that is not this build's makes it re-read settings that did not change.
unsafe fn reread(cache: &IShellSettingsCache, ids: [u32; 5]) {
    for id in ids {
        let _ = cache.setting_changed(id);
    }
}

/// The cache holds exactly `w` under `ids`.
unsafe fn holds(cache: &IShellSettingsCache, ids: [u32; 5], w: Raw) -> bool {
    ids.iter().zip(w.0).all(|(&id, want)| {
        let mut v = 0;
        cache.value(id, &mut v).is_ok() && Some(v) == want
    })
}

/// Tells Explorer the values changed, under every known set of ids (this build's is among them, if it is known).
unsafe fn tell_explorer() {
    if let Some(cache) = settings_cache() {
        for ids in swipes::IDS {
            reread(&cache, ids);
        }
    }
}

/// Windows gets the bar's values `w`, and Explorer must confirm it holds them: on a build whose ids are not known it would go on
/// doing the swipes itself, next to the bar. The user's values are in the backup first, marked unsettled until all is done, so a
/// run killed at any point leaves a way back (swipes::recover). false: no backup, a failed write, or Explorer did not confirm.
unsafe fn take_over(user: Raw, w: Raw) -> bool {
    if !save_backup(user, false) {
        return false;
    }
    if read_windows() != w && !write_windows(w) {
        return false;
    }
    let Some(cache) = settings_cache() else { return false };
    swipes::IDS.into_iter().any(|ids| {
        reread(&cache, ids);
        holds(&cache, ids, w)
    }) && save_backup(user, true)
}

/// Windows gets the user's values back. The backup stays (unsettled) until they are all written, so a run killed half-way, or a
/// failed write, is put right by the next start or `--restore`.
unsafe fn put_back(user: Raw) {
    if read_windows() != user {
        save_backup(user, false);
        let ok = write_windows(user);
        tell_explorer();
        if !ok {
            return;
        }
    }
    let _ = std::fs::remove_file(backup_file());
}

/// Takes the swipes the user's setting gives the bar, and listens to the pad only while it has something to do.
unsafe fn apply(bar: HWND, user: Raw) {
    let plan = swipes::plan(user);
    let ours = plan.windows.filter(|&w| take_over(user, w));
    WRITTEN.set(ours);
    if ours.is_none() {
        put_back(user); // nothing to take, or no way back: Windows keeps the swipes
    }
    let take = if ours.is_some() { plan.take } else { [Take::None; 4] };
    TAKE.set(take);
    let rid = if ours.is_some() {
        RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCH_PAD, dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, hwndTarget: bar }
    } else {
        RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCH_PAD, dwFlags: RIDEV_REMOVE, hwndTarget: null_mut() }
    };
    RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32);
}

/// At start. A backup left by a run that did not stop cleanly says what the user's setting is (swipes::recover).
pub(crate) unsafe fn start(bar: HWND) {
    ChangeWindowMessageFilterEx(bar, WM_SETTINGCHANGE, MSGFLT_ALLOW, null_mut()); // the cache's notice comes from the unelevated shell
    apply(bar, swipes::recover(saved_backup(), read_windows()));
}

/// When the bar stops, and `topbar --restore` after it was killed: Windows gets the user's setting back (swipes::recover).
pub(crate) unsafe fn give_back() {
    TAKE.set([Take::None; 4]);
    WRITTEN.set(None);
    if let Some(b) = saved_backup() {
        put_back(swipes::recover(Some(b), read_windows()));
    }
}

/// WM_SETTINGCHANGE on the bar: after Explorer's cache re-read a value, a swipe value other than the bar's own is the user's new
/// choice in Settings, and the bar takes its part of that one.
pub(crate) unsafe fn setting_changed(bar: HWND, lp: LPARAM) {
    if lp == 0 || BAR.load(Relaxed) != bar as isize {
        return;
    }
    let s = lp as *const u16;
    let n = (0..64).take_while(|&i| *s.add(i) != 0).count();
    if String::from_utf16_lossy(std::slice::from_raw_parts(s, n)) != CACHE_CHANGED {
        return;
    }
    let now = read_windows();
    if Some(now) != WRITTEN.get() && (WRITTEN.get().is_some() || swipes::plan(now).windows.is_some()) {
        apply(bar, now);
    }
}

/// WM_INPUT_DEVICE_CHANGE: a pad that went away is forgotten (a new one is looked at on its first report).
pub(crate) fn device_change(wp: WPARAM, lp: LPARAM) {
    if wp == 2 {
        // GIDC_REMOVAL
        PADS.with_borrow_mut(|pads| pads.retain(|&(d, _)| d != lp));
    }
}

impl Pad {
    unsafe fn open(dev: isize) -> Option<Pad> {
        let mut n = 0u32;
        GetRawInputDeviceInfoW(dev as _, RIDI_PREPARSEDDATA, null_mut(), &mut n);
        if n == 0 {
            return None;
        }
        let mut pp = vec![0u64; (n as usize).div_ceil(8)];
        if GetRawInputDeviceInfoW(dev as _, RIDI_PREPARSEDDATA, pp.as_mut_ptr() as _, &mut n) == u32::MAX {
            return None;
        }
        let ppd = pp.as_ptr() as isize;
        let mut caps: HIDP_CAPS = zeroed();
        if HidP_GetCaps(ppd, &mut caps) != HIDP_STATUS_SUCCESS {
            return None;
        }
        let mut len = caps.NumberInputValueCaps;
        let mut vc: Vec<HIDP_VALUE_CAPS> = vec![zeroed(); len as usize];
        if len == 0 || HidP_GetValueCaps(HidP_Input, vc.as_mut_ptr(), &mut len, ppd) != HIDP_STATUS_SUCCESS {
            return None;
        }
        vc.truncate(len as usize);
        let usage = |c: &HIDP_VALUE_CAPS| if c.IsRange { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
        let cap = |link: u16, u: u16| vc.iter().find(|c| c.UsagePage == GENERIC && c.LinkCollection == link && usage(c) == u);
        let mm = |c: &HIDP_VALUE_CAPS| ptp::mm_per_unit((c.LogicalMin, c.LogicalMax), (c.PhysicalMin, c.PhysicalMax), c.Units, c.UnitsExp);
        let fingers: Vec<(u16, Axis, Axis)> = vc
            .iter()
            .filter(|c| c.UsagePage == GENERIC && usage(c) == X && c.LogicalMax > c.LogicalMin)
            .filter_map(|cx| {
                let cy = cap(cx.LinkCollection, Y).filter(|c| c.LogicalMax > c.LogicalMin)?;
                let fallback = FALLBACK_WIDTH_MM / (cx.LogicalMax - cx.LogicalMin) as f32;
                let (mx, my) = match (mm(cx), mm(cy)) {
                    (Some(x), Some(y)) => (x, y),
                    (Some(x), None) => (x, x),
                    (None, Some(y)) => (y, y),
                    (None, None) => (fallback, fallback),
                };
                Some((cx.LinkCollection, Axis { min: cx.LogicalMin, mm: mx }, Axis { min: cy.LogicalMin, mm: my }))
            })
            .collect();
        (!fingers.is_empty()).then(|| Pad { pp, fingers, frames: Frames::default(), track: Tracker::default(), last: 0 })
    }

    /// One HID report: its fingers go into the frame being built; each complete frame goes to the gesture.
    unsafe fn report(&mut self, report: *const u8, len: u32, take: [Take; 4], acts: &mut Vec<Act>) {
        let Pad { pp, fingers, frames, track, last } = self;
        let pp = pp.as_ptr() as isize;
        let mut cc = 0u32;
        let count = (HidP_GetUsageValue(HidP_Input, DIGITIZER, 0, CONTACT_COUNT, &mut cc, pp, report, len) == HIDP_STATUS_SUCCESS).then_some(cc);
        // read lazily: the fingers of slots past the frame's contact count are not looked at
        let read = fingers.iter().filter_map(|&(link, ax, ay)| {
            let (mut x, mut y) = (0u32, 0u32);
            if HidP_GetUsageValue(HidP_Input, GENERIC, link, X, &mut x, pp, report, len) != HIDP_STATUS_SUCCESS
                || HidP_GetUsageValue(HidP_Input, GENERIC, link, Y, &mut y, pp, report, len) != HIDP_STATUS_SUCCESS
            {
                return None;
            }
            let mut us = [0u16; 8];
            let mut ul = us.len() as u32;
            let tip = HidP_GetUsages(HidP_Input, DIGITIZER, link, us.as_mut_ptr(), &mut ul, pp, report as _, len) == HIDP_STATUS_SUCCESS
                && us[..ul as usize].contains(&TIP_SWITCH);
            Some((tip, (ax.at(x), ay.at(y))))
        });
        frames.report(count, read, |pts| acts.extend(track.frame(pts, take)));
        *last = GetTickCount64();
    }
}

/// WM_INPUT on the bar: the pad's reports go into frames and gestures; a recognized swipe is acted on.
pub(crate) unsafe fn input(lp: LPARAM) {
    let head = size_of::<RAWINPUTHEADER>() as u32;
    let mut n = 0u32;
    if GetRawInputData(lp as HRAWINPUT, RID_INPUT, null_mut(), &mut n, head) != 0 || n < head + 8 {
        return;
    }
    let take = TAKE.get();
    let mut acts = vec![];
    let mut busy = false;
    BUF.with_borrow_mut(|buf| {
        buf.clear();
        buf.resize((n as usize).div_ceil(8), 0);
        if GetRawInputData(lp as HRAWINPUT, RID_INPUT, buf.as_mut_ptr() as _, &mut n, head) == u32::MAX {
            return;
        }
        let base = buf.as_ptr() as *const u8;
        let h = &*(base as *const RAWINPUTHEADER);
        if h.dwType != RIM_TYPEHID {
            return;
        }
        let hid = &*(base.add(head as usize) as *const RAWHID);
        let (size, count) = (hid.dwSizeHid as usize, hid.dwCount as usize);
        if size == 0 || head as usize + 8 + size * count > n as usize {
            return;
        }
        let data = base.add(head as usize + 8); // RAWHID's bRawData
        let dev = h.hDevice as isize;
        PADS.with_borrow_mut(|pads| {
            let i = pads.iter().position(|&(d, _)| d == dev).unwrap_or_else(|| {
                pads.push((dev, Pad::open(dev)));
                pads.len() - 1
            });
            if let Some(pad) = pads[i].1.as_mut() {
                for r in 0..count {
                    pad.report(data.add(r * size), size as u32, take, &mut acts);
                }
                busy = pad.track.busy();
            }
        });
    });
    if busy {
        SetTimer(BAR.load(Relaxed) as HWND, LIFT_TIMER, QUIET_MS as u32, Some(lift)); // each report pushes it back
    }
    acts.into_iter().for_each(|a| act(a));
}

/// The pad went quiet mid-gesture: the fingers are taken as lifted (the switcher switches, the gesture ends).
unsafe extern "system" fn lift(bar: HWND, _: u32, id: usize, _: u32) {
    let now = GetTickCount64();
    let take = TAKE.get();
    let mut acts = vec![];
    let mut busy = false;
    PADS.with_borrow_mut(|pads| {
        for pad in pads.iter_mut().filter_map(|(_, p)| p.as_mut()) {
            if pad.track.busy() && now.saturating_sub(pad.last) >= QUIET_MS {
                pad.frames = Frames::default();
                acts.extend(pad.track.frame(&[], take));
            }
            busy |= pad.track.busy();
        }
    });
    if !busy {
        KillTimer(bar, id);
    }
    acts.into_iter().for_each(|a| act(a));
}

/// A shell surface in front (Task View, Windows' Start or search: CoreWindows of their own; apps sit in an ApplicationFrameWindow).
/// A swipe down closes Task View there; it must not also show the desktop.
unsafe fn shell_surface_in_front() -> bool {
    let mut cls = [0u16; 32];
    let n = GetClassNameW(GetForegroundWindow(), cls.as_mut_ptr(), cls.len() as i32);
    String::from_utf16_lossy(&cls[..n.max(0) as usize]) == "Windows.UI.Core.CoreWindow"
}

/// Our switcher, opened by this swipe, is still open (a click or the last window closing ends it early).
fn swipe_switching() -> bool {
    SWIPING.get() && SWITCHING.load(Relaxed)
}

unsafe fn act(a: Act) {
    let bar = BAR.load(Relaxed) as HWND;
    match a {
        Act::ShowDesktop => {
            if !shell_surface_in_front() {
                std::thread::spawn(i18n::desktop::toggle);
            }
        }
        // the same messages the keyboard hook posts for Alt+Tab, its arrows and the Alt release
        Act::Switch { back } => {
            if !SWITCHING.load(Relaxed) {
                SWIPING.set(true);
                SWITCHING.store(true, Relaxed);
                PostMessageW(bar, ALT_TAB, back as usize, 0);
            }
        }
        Act::Step { back } => {
            if swipe_switching() {
                PostMessageW(bar, ALT_TAB, back as usize, 0);
            }
        }
        Act::Commit | Act::Cancel => {
            if swipe_switching() {
                SWITCHING.store(false, Relaxed);
                PostMessageW(bar, ALT_UP, (a == Act::Cancel) as usize, 0);
            }
            SWIPING.set(false);
        }
    }
}

#[cfg(test)]
mod live {
    //! `cargo test -p topbar --bin topbar live_swipe_setting -- --ignored --nocapture --test-threads=1`
    //! Drives the real registry values, backup file and Explorer's settings cache through each way the bar can stop, without
    //! starting a bar, and checks what Explorer's cache holds after each. Puts the user's values and backup file back afterwards,
    //! also after a failure. Refuses to run next to a running bar, which would take each of its writes for the user's choice.
    use super::*;

    /// Puts the machine back as the test found it.
    struct Keep(Raw, Option<String>);
    impl Drop for Keep {
        fn drop(&mut self) {
            write_windows(self.0);
            match &self.1 {
                Some(text) => { let _ = std::fs::write(backup_file(), text); }
                None => { let _ = std::fs::remove_file(backup_file()); }
            }
            unsafe { tell_explorer(); }
        }
    }

    /// What Explorer's cache holds under `ids`.
    unsafe fn cached(cache: &IShellSettingsCache, ids: [u32; 5]) -> [Option<u32>; 5] {
        ids.map(|id| {
            let mut v = 0;
            cache.value(id, &mut v).is_ok().then_some(v)
        })
    }

    #[test]
    #[ignore = "changes the user's touchpad swipe setting for a moment, and tells Explorer"]
    fn live_swipe_setting() {
        unsafe {
            assert!(FindWindowW(wide("topbar").as_ptr(), null()).is_null(), "close the bar first: it would take the test's values for yours");
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            let _keep = Keep(read_windows(), std::fs::read_to_string(backup_file()).ok());
            let cache = settings_cache().expect("Explorer's settings cache");
            // Windows' default set, written out: Explorer's cache must then hold exactly these values
            let user = Raw([Some(1), Some(1), Some(2), Some(1), Some(3)]);
            assert!(write_windows(user));
            let _ = std::fs::remove_file(backup_file());
            let w = swipes::plan(user).windows.unwrap();
            let half = |from: Raw, to: Raw| Raw([to.0[0], to.0[1], from.0[2], from.0[3], from.0[4]]); // killed after two writes

            if !take_over(user, w) {
                // a build whose ids are not known: the bar must leave the swipes to Windows, with the user's values in place
                put_back(user);
                assert_eq!(read_windows(), user, "registry");
                assert!(!backup_file().exists(), "backup file left");
                for ids in swipes::IDS {
                    println!("    known ids {ids:x?}: Explorer holds {:?}", cached(&cache, ids));
                }
                println!("ok  this Windows build's ids are not known: Explorer did not confirm, so the bar leaves the swipes to Windows");
                return;
            }
            let ids = swipes::IDS.into_iter().find(|&ids| holds(&cache, ids, w)).unwrap();
            let given_back = |user: Raw, what: &str| {
                assert_eq!(read_windows(), user, "{what}: registry");
                assert!(!backup_file().exists(), "{what}: backup file left");
                assert!(holds(&cache, ids, user), "{what}: Explorer's cache holds {:?}", cached(&cache, ids));
                println!("ok  {what}");
            };

            // the bar takes over: Explorer's cache has the directions on "Nothing" at once
            assert_eq!(read_windows(), w);
            assert_eq!(saved_backup(), Some(Backup { user, settled: true }));
            println!("ok  take over: ids {ids:x?}, Explorer's cache {:?}", cached(&cache, ids));

            // stops cleanly (WM_DESTROY)
            give_back();
            given_back(user, "bar closed");

            // killed while running, then started again: the next start finds the user's setting
            assert!(take_over(user, w));
            assert_eq!(swipes::recover(saved_backup(), read_windows()), user);
            println!("ok  killed, next start knows the user's setting");
            // ... or `--restore` (watchdog, uninstall, update, end of trial)
            give_back();
            given_back(user, "killed, then --restore");

            // killed half-way through taking over
            assert!(save_backup(user, false));
            assert!(write_windows(half(user, w)));
            give_back();
            given_back(user, "killed half-way taking over, then --restore");

            // killed half-way through giving back, then started again: takes over cleanly from the mix
            assert!(take_over(user, w));
            assert!(save_backup(user, false));
            assert!(write_windows(half(w, user)));
            let found = swipes::recover(saved_backup(), read_windows());
            assert_eq!(found, user);
            assert!(take_over(found, w));
            assert_eq!(read_windows(), w);
            give_back();
            given_back(user, "killed half-way giving back, next start, then closed");

            // killed, and the user picked another set in Settings before the bar ran again: their choice stays
            assert!(take_over(user, w));
            let chosen = Raw([Some(2), w.0[1], w.0[2], w.0[3], w.0[4]]); // Settings writes the set only
            assert!(write_windows(chosen));
            reread(&cache, ids); // what Settings does
            give_back();
            given_back(chosen, "killed, user changed Settings, then --restore");

            // a leftover temporary file from a kill during the backup's write changes nothing
            assert!(write_windows(user));
            std::fs::write(backup_file().with_extension("tmp"), "Three").unwrap();
            assert!(take_over(user, w));
            assert_eq!(saved_backup(), Some(Backup { user, settled: true }));
            give_back();
            given_back(user, "stale temporary file");
        }
    }
}
