use super::*;

pub(crate) unsafe fn endpoint() -> Option<IAudioEndpointVolume> {
    let en = AUDIO_EN.with_borrow_mut(|en| {
        if en.is_none() {
            *en = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
        }
        en.clone()
    })?;
    let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else {
        AUDIO_EN.set(None); // audio service restarted: a new enumerator next time
        EP.set(None);
        OUTPUT_NAME.set(String::new());
        return None;
    };
    let id = winrust_common::audio::dev_id(&dev)?;
    if EP_ID.with_borrow(|cur| *cur != id) || EP.with_borrow(Option::is_none) {
        EP.set(dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok());
        OUTPUT_NAME.set(winrust_common::audio::dev_name(&dev));
        EP_ID.set(id);
    }
    EP.with_borrow(Clone::clone)
}

pub(crate) unsafe fn read_volume() {
    let v = endpoint().and_then(|e| Some(((e.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as i32, e.GetMute().ok()?.as_bool())));
    if v.is_none() {
        EP.set(None); // device gone: look the endpoint up again next time
    }
    VOL.set(v.unwrap_or((-1, false)));
}

pub(crate) unsafe fn set_volume(v: i32) {
    let v = v.clamp(0, 100);
    if let Some(e) = endpoint() {
        let (prev_v, prev_muted) = VOL.get();
        let want_mute = v <= 0;
        let vol_ok = e.SetMasterVolumeLevelScalar(v as f32 / 100.0, null()).is_ok();
        let mute_ok = if prev_v < 0 || want_mute != prev_muted {
            e.SetMute(want_mute, null()).is_ok() // some drivers still play at 0 (#340)
        } else {
            true
        };
        if vol_ok && mute_ok {
            VOL.set((v, want_mute));
        } else {
            read_volume();
        }
    }
}

pub(crate) unsafe fn add_volume(delta: i32) {
    if let Some(e) = endpoint() {
        // from the device itself, not the last poll: it may be up to a second old or from the previous device
        let now = e.GetMasterVolumeLevelScalar().map(|f| (f * 100.0).round() as i32).unwrap_or(VOL.get().0);
        let v = (now.max(0) + delta).clamp(0, 100);
        let _ = e.SetMasterVolumeLevelScalar(v as f32 / 100.0, null());
        let _ = e.SetMute(v == 0, null());
        read_volume();
    }
}

pub(crate) unsafe fn toggle_mute() {
    if let Some(e) = endpoint() {
        let muted = e.GetMute().map(|m| m.as_bool()).unwrap_or(VOL.get().1);
        let _ = e.SetMute(!muted, null());
        read_volume();
    }
}

