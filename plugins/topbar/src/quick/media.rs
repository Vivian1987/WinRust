

#[derive(Clone, Default)]
pub struct Media {
    session: Option<Session>,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub app_id: String,
    /// Where the track is and how long it is, in ms (0 and 0: the player does not say). `pos` was true at `at`
    /// (ms of wall clock, see wall_ms): a playing track has moved on since.
    pub pos: i64,
    pub len: i64,
    pub at: u64,
}

/// Milliseconds since 1970: the clock the track's position is kept against.
pub fn wall_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub static MEDIA: std::sync::Mutex<Option<Media>> = std::sync::Mutex::new(None);

use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager};

pub(super) fn choose<T: PartialEq>(current: Option<T>, previous: Option<T>, sessions: impl IntoIterator<Item = T>, playing: impl Fn(&T) -> bool) -> Option<T> {
    if current.as_ref().is_some_and(&playing) {
        return current;
    }
    let mut paused = None;
    for s in sessions {
        if playing(&s) {
            return Some(s);
        }
        if previous.as_ref() == Some(&s) {
            paused = Some(s);
        }
    }
    // Keep the pause button bound to the same player while its session exists.
    paused.or(current)
}

fn displayed_session() -> Option<Session> {
    MEDIA.lock().ok()?.as_ref()?.session.clone()
}

pub(crate) fn preferred_session(manager: &Manager) -> Option<Session> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let sessions = manager.GetSessions().ok();
    let all = sessions.iter().flat_map(|list| (0..list.Size().unwrap_or(0)).filter_map(|i| list.GetAt(i).ok()));
    choose(manager.GetCurrentSession().ok(), displayed_session(), all, |s| {
        s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|v| v == Status::Playing)
    })
}

/// Windows' media session manager, asked for once and kept: every new one leaves about 5 KB behind, and the Dynamic Island
/// reads the media every 1.5 s. A dead one (the service behind it restarted) is replaced.
pub(super) fn manager() -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as M;
    static KEPT: std::sync::Mutex<Option<M>> = std::sync::Mutex::new(None);
    static MTA: std::sync::Once = std::sync::Once::new();
    // the threads that use it come and go: COM stays up without them
    MTA.call_once(|| unsafe { let _ = windows::Win32::System::Com::CoIncrementMTAUsage(); });
    let mut kept = KEPT.lock().unwrap();
    if kept.as_ref().is_none_or(|m| m.GetSessions().is_err()) {
        *kept = M::RequestAsync().and_then(|a| a.join()).ok();
    }
    kept.clone()
}

fn session() -> Option<Session> {
    preferred_session(&manager()?)
}

pub(crate) fn read_media() {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as S;
    let m = session().and_then(|s| {
        let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == S::Playing);
        let at = wall_ms();
        let (pos, len) = s
            .GetTimelineProperties()
            .ok()
            .and_then(|t| {
                let (start, end) = (t.StartTime().ok()?.Duration, t.EndTime().ok()?.Duration);
                let mut pos = t.Position().ok()?.Duration - start; // 100 ns units
                if playing {
                    // the player said this a while ago (LastUpdatedTime counts from 1601): the track went on meanwhile
                    let age = (at as i64 + 11_644_473_600_000) * 10_000 - t.LastUpdatedTime().ok()?.UniversalTime;
                    if (0..36_000_000_000).contains(&age) {
                        pos += age;
                    }
                }
                Some((pos.clamp(0, (end - start).max(0)) / 10_000, (end - start).max(0) / 10_000))
            })
            .unwrap_or((0, 0));
        let app_id = s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default();
        Some(Media { session: Some(s), title: p.Title().map(|t| t.to_string()).unwrap_or_default(), artist: p.Artist().map(|t| t.to_string()).unwrap_or_default(), playing, app_id, pos, len, at })
    });
    *MEDIA.lock().unwrap() = m;
}

/// True when an SMTC `SourceAppUserModelId` belongs to the window's executable or AppUserModelID.
pub(crate) fn media_matches_app(app_id: &str, exe_path: &str, win_aumid: &str) -> bool {
    let id = app_id.trim().to_ascii_lowercase();
    if id.is_empty() {
        return false;
    }
    if !win_aumid.is_empty() && win_aumid.eq_ignore_ascii_case(&id) {
        return true;
    }
    let file = exe_path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    if file.is_empty() || stem.is_empty() {
        return false;
    }
    if id == file || id == stem || id.strip_suffix(".exe") == Some(stem) {
        return true;
    }
    stem.len() >= 3 && id.rsplit_once('!').is_some_and(|(_, app)| app == stem)
}

/// 0 previous, 1 play / pause, 2 next, 3 stop, 4 play, 5 pause.
pub fn media(cmd: u8) {
    if let Some(m) = MEDIA.lock().unwrap().as_mut() {
        match cmd {
            1 => m.playing = !m.playing, // the button follows the click at once
            3 | 5 => m.playing = false,
            4 => m.playing = true,
            _ => {}
        }
    }
    let selected = displayed_session();
    std::thread::spawn(move || {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        if let Some(s) = selected.or_else(session) {
            let _ = match cmd {
                0 => s.TrySkipPreviousAsync().and_then(|a| a.join()),
                2 => s.TrySkipNextAsync().and_then(|a| a.join()),
                3 => s.TryStopAsync().and_then(|a| a.join()),
                4 => s.TryPlayAsync().and_then(|a| a.join()),
                5 => s.TryPauseAsync().and_then(|a| a.join()),
                _ => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
            };
            std::thread::sleep(std::time::Duration::from_millis(300)); // the player needs a moment to report the new track
        }
        read_media();
    });
}

/// Jumps to this part of the track (0 = its start, 1 = its end), if the player lets us.
pub fn seek(part: f32) {
    let len = {
        let mut m = MEDIA.lock().unwrap();
        let Some(m) = m.as_mut().filter(|m| m.len > 0) else { return };
        (m.pos, m.at) = ((m.len as f32 * part) as i64, wall_ms()); // the line follows the click at once
        m.len
    };
    std::thread::spawn(move || {
        if let Some(s) = session() {
            let start = s.GetTimelineProperties().and_then(|t| t.StartTime()).map_or(0, |t| t.Duration);
            let _ = s.TryChangePlaybackPositionAsync(start + (len as f64 * part as f64) as i64 * 10_000).and_then(|a| a.join());
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        read_media();
    });
}

// ---- VPN (#340) ----
// The tile is shown only where there is a VPN to switch: Mullvad installed, or a VPN connection set up in Windows.
// Mullvad when it is installed (its own command line client), else the VPN connections set up in Windows (rasdial).
// -1: no VPN to switch, 0 off, 1 on, 2 connecting, -2 not read yet
