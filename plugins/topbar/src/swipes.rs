//! Windows' own three-finger swipe settings, and the part of them the bar takes over. Pure (host-tested); touchpad.rs reads and
//! writes them and tells Explorer.
//!
//! Explorer (twinui) runs the three-finger swipes. With its taskbar hidden, "Show desktop" does nothing and "Switch apps" opens
//! Explorer's own switcher, not the bar's. Instead of racing Explorer for the gesture, the bar rewrites Windows' setting while
//! it runs: the directions it takes over are set to "Nothing" (a custom set, as Settings writes it), so Explorer never acts on
//! them, and the bar does them itself (gesture.rs). The user's own values are kept in a file and put back when the bar stops.

/// Where Windows keeps the touchpad settings (per user).
pub(crate) const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad";

/// The swipe set, then the custom action of each direction (Left, Up, Right, Down).
pub(crate) const VALUES: [&str; 5] = ["ThreeFingerSlideEnabled", "ThreeFingerLeft", "ThreeFingerUp", "ThreeFingerRight", "ThreeFingerDown"];

/// The ids under which Explorer's settings cache knows `VALUES`, per Windows build that is known: the cache re-reads a value when
/// told its id (what Settings does after writing one). They differ between builds, so the bar takes the swipes only once the
/// cache confirms it holds the bar's values under one of these sets.
pub(crate) const IDS: [[u32; 5]; 2] = [
    [0x0B, 0x0E, 0x10, 0x12, 0x14], // Windows 10 21H2 / 22H2 (twinui 10.0.19041)
    [0x11, 0x14, 0x16, 0x18, 0x1A], // Windows 11 24H2 / 25H2 (twinui 10.0.26100)
];

/// A swipe direction; the index into `Raw::dirs` and the bar's `[Take; 4]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Left = 0,
    Up = 1,
    Right = 2,
    Down = 3,
}

/// `ThreeFingerSlideEnabled`: the swipe sets of Settings' list. Missing = the default, `SWITCH_APPS_SET`.
const NOTHING_SET: u32 = 0;
const SWITCH_APPS_SET: u32 = 1; // "Switch apps and show desktop"
const SWITCH_DESKTOPS_SET: u32 = 2; // "Switch desktops and show desktop"
const CUSTOM_SET: u32 = 0xFFFF; // each direction has its own action (`ThreeFingerLeft` ...)

/// A direction's action in a custom set (the values Settings writes; Explorer's defaults below).
const NOTHING: u32 = 0;
const SWITCH_APPS: u32 = 1;
const TASK_VIEW: u32 = 2;
const SHOW_DESKTOP: u32 = 3;
const SWITCH_DESKTOPS: u32 = 4;
/// What Explorer assumes for a missing direction value in a custom set.
const CUSTOM_DEFAULTS: [u32; 4] = [SWITCH_APPS, TASK_VIEW, SWITCH_APPS, SHOW_DESKTOP];

/// The values as they are in the registry, in `VALUES` order; None = missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Raw(pub [Option<u32>; 5]);

impl Raw {
    fn slide(self) -> Option<u32> {
        self.0[0]
    }
}

/// What the bar does for a swipe in one direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Take {
    /// not the bar's: Windows does what its setting says (or nothing)
    #[default]
    None,
    /// the bar's app switcher (left and right only)
    Switch,
    /// show the desktop
    Desktop,
}

/// What each direction does under the user's setting. None: a set the bar leaves alone entirely (nothing, audio, unknown).
fn actions(user: Raw) -> Option<[u32; 4]> {
    match user.slide() {
        None | Some(SWITCH_APPS_SET) => Some([SWITCH_APPS, TASK_VIEW, SWITCH_APPS, SHOW_DESKTOP]),
        Some(SWITCH_DESKTOPS_SET) => Some([SWITCH_DESKTOPS, TASK_VIEW, SWITCH_DESKTOPS, SHOW_DESKTOP]),
        Some(CUSTOM_SET) => Some(std::array::from_fn(|i| user.0[i + 1].unwrap_or(CUSTOM_DEFAULTS[i]))),
        Some(NOTHING_SET) | Some(_) => None,
    }
}

/// The bar's part of the user's setting: per direction what it does, and the values Windows runs with meanwhile
/// (None: nothing is taken, Windows' values stay as they are).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Plan {
    pub take: [Take; 4],
    pub windows: Option<Raw>,
}

pub(crate) fn plan(user: Raw) -> Plan {
    let Some(act) = actions(user) else { return Plan::default() };
    let take: [Take; 4] = std::array::from_fn(|i| match act[i] {
        // a vertical "switch apps" stays Windows': the bar's switcher steps sideways
        SWITCH_APPS if i == Dir::Left as usize || i == Dir::Right as usize => Take::Switch,
        SHOW_DESKTOP => Take::Desktop,
        _ => Take::None,
    });
    if take.iter().all(|&t| t == Take::None) {
        return Plan { take, windows: None };
    }
    let mut windows = [Some(CUSTOM_SET); 5];
    for i in 0..4 {
        windows[i + 1] = Some(if take[i] == Take::None { act[i] } else { NOTHING });
    }
    Plan { take, windows: Some(Raw(windows)) }
}

/// The backup file: the user's values, and whether Windows is known to hold exactly the bar's (`settled`). It is not settled
/// while a write is under way, either way: a run killed then may have left a mix of the two, which is nobody's setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Backup {
    pub user: Raw,
    pub settled: bool,
}

/// The backup as text: `name=value` per line (`-` for a missing value), then `settled=0|1`.
pub(crate) fn encode(b: Backup) -> String {
    let values: String =
        VALUES.iter().zip(b.user.0).map(|(name, v)| format!("{name}={}\n", v.map_or("-".to_string(), |v| v.to_string()))).collect();
    format!("{values}settled={}\n", u8::from(b.settled))
}

/// Reads `encode`'s text back; None when it is not complete (a broken file is not taken for the user's setting).
pub(crate) fn decode(s: &str) -> Option<Backup> {
    let mut out = [None; 5];
    let mut seen = [false; 5];
    let mut settled = None;
    for line in s.lines() {
        let (name, v) = line.trim().split_once('=')?;
        if name == "settled" {
            settled = Some(match v { "0" => false, "1" => true, _ => return None });
            continue;
        }
        let i = VALUES.iter().position(|n| *n == name)?;
        out[i] = if v == "-" { None } else { Some(v.parse().ok()?) };
        seen[i] = true;
    }
    let settled = settled?;
    seen.iter().all(|&s| s).then_some(Backup { user: Raw(out), settled })
}

/// The user's setting, from the backup a run left behind (if any) and the values Windows holds now. They are the backup's when the
/// run was writing (Windows may hold a mix) or when Windows still holds exactly the bar's values; otherwise the user chose a new
/// setting in Settings since, and Windows holds it.
pub(crate) fn recover(backup: Option<Backup>, now: Raw) -> Raw {
    match backup {
        Some(b) if !b.settled || plan(b.user).windows == Some(now) => b.user,
        _ => now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: Take = Take::Desktop;
    const S: Take = Take::Switch;
    const N: Take = Take::None;

    #[test]
    fn default_setting_hands_switch_and_desktop_to_the_bar_and_keeps_task_view_windows() {
        let p = plan(Raw::default());
        assert_eq!(p.take, [S, N, S, D]);
        assert_eq!(p.windows, Some(Raw([Some(0xFFFF), Some(0), Some(2), Some(0), Some(0)])));
        assert_eq!(plan(Raw([Some(1), None, None, None, None])), p);
    }

    #[test]
    fn switch_desktops_set_keeps_left_right_windows() {
        let p = plan(Raw([Some(2), None, None, None, None]));
        assert_eq!(p.take, [N, N, N, D]);
        assert_eq!(p.windows, Some(Raw([Some(0xFFFF), Some(4), Some(2), Some(4), Some(0)])));
    }

    #[test]
    fn nothing_audio_and_unknown_sets_are_left_alone() {
        for set in [0, 3, 7] {
            assert_eq!(plan(Raw([Some(set), Some(3), Some(3), Some(3), Some(3)])), Plan::default());
        }
    }

    #[test]
    fn custom_set_takes_exactly_switch_apps_sideways_and_show_desktop_anywhere() {
        // up = show desktop, down = volume (a custom choice), left = switch apps, right = a custom shortcut
        let p = plan(Raw([Some(0xFFFF), Some(1), Some(3), Some(19), Some(12)]));
        assert_eq!(p.take, [S, D, N, N]);
        assert_eq!(p.windows, Some(Raw([Some(0xFFFF), Some(0), Some(0), Some(19), Some(12)])));
        // a vertical switch apps stays Windows'
        assert_eq!(plan(Raw([Some(0xFFFF), Some(4), Some(1), Some(4), Some(2)])), Plan::default());
        // missing directions are Explorer's defaults
        assert_eq!(plan(Raw([Some(0xFFFF), None, None, None, None])).take, [S, N, S, D]);
    }

    #[test]
    fn the_windows_values_are_a_fixed_point() {
        // after the bar wrote its values, reading them back as "the user's" takes nothing more
        let p = plan(Raw::default());
        assert_eq!(plan(p.windows.unwrap()), Plan::default());
    }

    #[test]
    fn backup_round_trips_and_rejects_broken_files() {
        for user in [Raw::default(), Raw([Some(1), None, Some(2), None, Some(3)]), Raw([Some(0xFFFF), Some(0), Some(1), Some(2), Some(4)])] {
            for settled in [false, true] {
                let b = Backup { user, settled };
                assert_eq!(decode(&encode(b)), Some(b));
            }
        }
        let text = encode(Backup { user: Raw([Some(1), None, None, None, None]), settled: true });
        assert_eq!(text.lines().next(), Some("ThreeFingerSlideEnabled=1"));
        assert_eq!(text.lines().last(), Some("settled=1"));
        assert_eq!(decode(""), None);
        assert_eq!(decode("ThreeFingerSlideEnabled=1\nsettled=1\n"), None); // values missing
        assert_eq!(decode(&text.replace("settled=1\n", "")), None); // cut off before the state
        assert_eq!(decode(&text.replace("settled=1", "settled=2")), None);
        assert_eq!(decode(&text.replace("Left=-", "Left=x")), None);
        assert_eq!(decode(&text.replace("ThreeFingerLeft", "Other")), None);
    }

    #[test]
    fn recovery_after_a_run_that_did_not_stop_cleanly() {
        let user = Raw([Some(1), None, None, None, None]);
        let ours = plan(user).windows.unwrap();
        let mix = Raw([ours.0[0], ours.0[1], None, None, None]); // killed after two of five writes
        let chosen = Raw([Some(2), None, None, None, None]); // picked in Settings while the bar was down
        // no backup: what Windows holds is the user's
        assert_eq!(recover(None, chosen), chosen);
        // killed while running: Windows holds the bar's values, the backup the user's
        assert_eq!(recover(Some(Backup { user, settled: true }), ours), user);
        // the user changed the setting since: that is their setting, the stale backup is not
        assert_eq!(recover(Some(Backup { user, settled: true }), chosen), chosen);
        // killed half-way through a write (taking over or giving back): the backup is the user's setting, whatever the mix
        assert_eq!(recover(Some(Backup { user, settled: false }), mix), user);
        assert_eq!(recover(Some(Backup { user, settled: false }), ours), user);
        assert_eq!(recover(Some(Backup { user, settled: false }), user), user);
        // recovering twice gives the same answer (a killed --restore is run again)
        assert_eq!(recover(Some(Backup { user, settled: true }), user), user);
    }
}
