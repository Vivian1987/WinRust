use super::*;

/// Like `lnk_icon`, but takes an explicit pixel size (safe from background threads) and only resolves `lnk_target`
/// via COM if `item_icon` returns null.
pub(crate) unsafe fn lnk_icon_at(lnk: &[u16], px: i32) -> HICON {
    let raw = wstr_of(lnk);
    let resolved = resolve_cmd(&raw);
    let ic = item_icon(&resolved, px);
    if !ic.is_null() {
        return ic;
    }
    if resolved != raw {
        let ic = item_icon(&raw, px);
        if !ic.is_null() {
            return ic;
        }
    }
    let target = lnk_target(lnk);
    let mut icon: HICON = null_mut();
    if !target.is_empty() {
        let ic = item_icon(&target, px);
        if !ic.is_null() {
            return ic;
        }
        ExtractIconExW(wide(&target).as_ptr(), 0, &mut icon, null_mut(), 1);
    }
    if icon.is_null() {
        let mut sfi: SHFILEINFOW = zeroed();
        SHGetFileInfoW(lnk.as_ptr(), 0, &mut sfi, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        icon = sfi.hIcon;
    }
    icon
}

/// The target's own icon: SHGetFileInfo on the .lnk adds the shortcut arrow, so that is only the fallback.
pub(crate) unsafe fn lnk_icon(lnk: &[u16], target: &str) -> HICON {
    let ic = msix_exe_icon(target);
    if !ic.is_null() {
        return ic;
    }
    let ic = item_icon(&resolve_cmd(&wstr_of(lnk)), icon_px());
    if !ic.is_null() {
        return ic;
    }
    let mut icon: HICON = null_mut();
    if !target.is_empty() {
        let ic = item_icon(target, icon_px());
        if !ic.is_null() {
            return ic;
        }
        ExtractIconExW(wide(target).as_ptr(), 0, &mut icon, null_mut(), 1);
    }
    if icon.is_null() {
        let mut sfi: SHFILEINFOW = zeroed();
        SHGetFileInfoW(lnk.as_ptr(), 0, &mut sfi, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        icon = sfi.hIcon;
    }
    icon
}

/// Icon of a Store (MSIX) app's exe, from its app id: the exe itself (WhatsApp.Root.exe) may embed none and the shell then
/// gives a blank one. Null if `exe` is not inside a package folder or no app id matches.
pub(crate) unsafe fn msix_exe_icon(exe: &str) -> HICON {
    let Some((family, _)) = msix_family(exe) else { return null_mut() };
    let prefix = format!("{family}!");
    let Some(id) = fly::apps_folder().into_iter().map(|a| a.1).find(|id| id.to_lowercase().starts_with(&prefix)) else { return null_mut() };
    item_icon(&format!(r"shell:AppsFolder\{id}"), icon_px())
}

/// Size app icons are drawn at. Icons are loaded at exactly this size:
/// a 32 px icon stretched by DrawIconEx comes out jagged.
pub(crate) fn icon_px() -> i32 {
    if mac_dock() {
        return mac::icon_load_px();
    }
    // Auto follows the bar size the way Explorer's does: 16 / 24 / 32 px (#490). The general "Icons" percentage
    // scales the bar's other symbols, not these.
    sc(app_icon::logical(i18n::style::bar_size(), i18n::style::icon_size(), opt(Opt::AppIconPx)))
}

/// The largest icon a labeled button ("never combine") draws: 20 px unless the user chose an app icon size.
pub(crate) fn labeled_icon_cap() -> i32 {
    if opt(Opt::AppIconPx) == 0 { sc(if crate::win7() { 18 } else { 20 }) } else { icon_px() }
}

/// Whether `path` targets the shell AppsFolder namespace (`shell:AppsFolder\...`).
pub(super) fn is_apps_folder(path: &str) -> bool {
    path.get(..17).is_some_and(|p| p.eq_ignore_ascii_case(r"shell:appsfolder\"))
}

/// Icon of a file, shortcut (its target's icon, no arrow) or shell item ("shell:AppsFolder\<app id>") rendered by the
/// shell at exactly `px` pixels, the way Explorer gets its icons. Null if the shell has none.
pub(crate) unsafe fn item_icon(path: &str, px: i32) -> HICON {
    use windows::Win32::{
        Foundation::SIZE,
        UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT},
    };
    if px <= 0 {
        return null_mut();
    }
    let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(path).as_ptr()), None) else { return null_mut() };
    let Ok(f) = item.cast::<IShellItemImageFactory>() else { return null_mut() };
    let size = SIZE { cx: px, cy: px };
    let img = f.GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).or_else(|e| {
        if is_apps_folder(path) { f.GetImage(size, SIIGBF_RESIZETOFIT) } else { Err(e) }
    });
    let Ok(bmp) = img else { return null_mut() };
    let color = bmp.0 as HBITMAP;
    let mut bm: BITMAP = zeroed();
    let (mw, mh) = if GetObjectW(color as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _) != 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
        (bm.bmWidth, bm.bmHeight)
    } else {
        (px, px)
    };
    // An all-transparent/empty bitmap paired with an all-zero mask renders as a solid black square in
    // GDI+ (`mac::bitmap_of`); return null so callers fall back to the target or system icon (#1033).
    if let Some(byte_len) = (mw as usize).checked_mul(mh as usize).and_then(|n| n.checked_mul(4)) {
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: mw, biHeight: -mh, biPlanes: 1, biBitCount: 32, biCompression: 0, ..zeroed() };
        let mut argb = vec![0u8; byte_len];
        let dc = GetDC(null_mut());
        let got = if !dc.is_null() {
            let n = GetDIBits(dc, color, 0, mh as u32, argb.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
            ReleaseDC(null_mut(), dc);
            n
        } else {
            0
        };
        if got > 0 && argb.iter().all(|&b| b == 0) {
            DeleteObject(color);
            return null_mut();
        }
    }
    let Some(len) = (mw as usize).div_ceil(16).checked_mul(2).and_then(|s| s.checked_mul(mh as usize)) else {
        DeleteObject(color);
        return null_mut();
    };
    let zeros = vec![0u8; len];
    let mask = CreateBitmap(mw, mh, 1, 1, zeros.as_ptr() as *const _); // match the actual colour bitmap dimensions
    if mask.is_null() {
        DeleteObject(color);
        return null_mut();
    }
    let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let ic = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);
    ic
}

/// Recreate cached app icons after the size changes so they remain crisp.
pub(crate) unsafe fn reload_icons() {
    mac::forget_icons();
    PINS.with_borrow_mut(|pins| {
        for pin in pins.iter_mut() {
            let icon = lnk_icon(&pin.lnk, &pin.target);
            if !pin.icon.is_null() { DestroyIcon(pin.icon); }
            pin.icon = icon;
        }
    });
    EXE_ICONS.with_borrow_mut(|icons| {
        for icon in icons.values() {
            if !icon.is_null() { DestroyIcon(*icon); }
        }
        icons.clear();
    });
    AUMID_FAILS.with_borrow_mut(|m| m.clear());
    META.with_borrow_mut(|m| m.clear());
    fly::clear_icons();
    second::clear_icons();
    refresh_buttons();
}
