//! Bar settings: per-section reset logic.

use super::*;

pub(super) unsafe fn reset_section(h: HWND, s: usize) {
    use i18n::style::{self as st, Side, Style};
    if bar_settings_locked() && s != 7 {
        RESET_ARMED.set(false);
        InvalidateRect(h, null(), 0);
        return; // the policy forbids changing bar settings: their reset too, as in `activate`
    }
    macro_rules! off {
        ($($o:expr),*) => {{ $(crate::set_opt($o, 0));* }};
    }
    match s {
        0 => {
            st::Theme { name: String::new(), style: Style::Normal, colors: [u32::MAX; 7], opacity: 100 }.apply();
            off!(Opt::PreviewGlass);
            relook(false);
        }
        1 => {
            st::save_themes(&[]);
            let _ = st::set_windows_looks(&Default::default());
            relook(true);
        }
        2 => {
            st::set_side(Side::Bottom);
            st::set_bar_size(1);
            st::set_icon_size(60);
            st::set_autohide_mode(st::AutoHide::Off);
            st::set_floating(false);
            off!(Opt::HideDelay, Opt::FitContent, Opt::AppIconPx, Opt::NoIconContrast, Opt::IndicatorStyle, Opt::Attention, Opt::FontPct, Opt::FloatDock, Opt::Spacing, Opt::TrayIconPx);
            reload_icons();
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        3 => {
            st::set_align_left(!i18n::win11());
            st::set_start_left(false);
            st::set_tray_all(false);
            off!(Opt::StartFirst, Opt::NeverCombine, Opt::NoSearch, Opt::SearchPill, Opt::NoTaskView, Opt::NoStore, Opt::StartGrid, Opt::StartAll, Opt::NoDiscordCount, Opt::Keyboard, Opt::NoGear, Opt::NoStartPins, Opt::RecycleBin, Opt::PowerOrder, Opt::CpuWidget, Opt::MemWidget, Opt::GpuWidget, Opt::NetWidget, Opt::CompactStats);
            crate::set_power_shown(true);
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        4 => {
            crate::set_stick(false);
            st::set_alttab_per_monitor(false);
            off!(Opt::OwnMonitor, Opt::MenuClick, Opt::GroupClick, Opt::MidNew, Opt::NoDragSnap, Opt::NoKill, Opt::BigAltTab, Opt::NoAltHover, Opt::NoToasts, Opt::SecondNoStart, Opt::SecondNoPins, Opt::SecondNoTray, Opt::SecondNoClock);
            crate::barmon::set_chosen("");
            second::set_enabled(true);
            second::invalidate();
            crate::refresh_windows();
            relook(false);
        }
        5 => {
            off!(Opt::Island, Opt::IslandNotch, Opt::IslandStats, Opt::IslandSpeed, Opt::IslandDelay, Opt::IslandQuiet, Opt::IslandFullscreen);
            island::update();
        }
        6 => off!(Opt::NoSnip, Opt::ShotAlways, Opt::PrtScRegion, Opt::ShotNoClip, Opt::ShotNoFile, Opt::ShotFormat, Opt::ShotQuality, Opt::ShotUpload, Opt::ShotKey, Opt::ShotLens, Opt::ColorRgb, Opt::ShotHint),
        7 => {
            // the default is Windows' own display language: the choice file goes away, the reload follows Windows
            if let Some(f) = std::env::var_os("ProgramData").map(|p| std::path::PathBuf::from(p).join("WinRust").join("lang.txt")) {
                _ = std::fs::remove_file(f);
            }
            i18n::reload_lang();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        // the Bar menu section: its order, lock and hints, nothing else
        9 => {
            _ = std::fs::remove_file(crate::barmenu::file());
            _ = std::fs::remove_file(crate::arrange::lock_file());
            crate::arrange::LOCK.store(0xFF, Relaxed);
            off!(Opt::NoMenuHints);
        }
        // the Reset section: everything at once, the way its own row does
        _ => {
            i18n::style::reset_all();
            crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, 0));
            crate::barmon::set_chosen("");
            crate::set_power_shown(true);
            crate::set_stick(false);
            second::set_enabled(true);
            second::invalidate();
            reset_shown();
            crate::refresh_windows();
            relook(true);
        }
    }
    RESET_ARMED.set(false);
    InvalidateRect(h, null(), 0);
}


