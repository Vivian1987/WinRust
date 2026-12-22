use super::*;
use super::pill::{windows};

pub(crate) fn running() -> bool {
    RUNNING.load(Relaxed)
}

pub(crate) fn stop() {
    STOP.store(true, Relaxed);
}

/// The bar is closing: end the recording and give the file a moment to be written.
pub(crate) fn finish() {
    stop();
    for _ in 0..80 {
        if !running() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Records `r` (physical screen pixels) until `stop`.
pub(crate) fn start(r: Rt, sound: bool) {
    if RUNNING.swap(true, Relaxed) {
        return;
    }
    STOP.store(false, Relaxed);
    TIME.store(0, Relaxed);
    thread::spawn(move || {
        let result = unsafe { session(r, sound) };
        if let Ok(mut d) = DONE.lock() {
            *d = Some(result);
        }
        RUNNING.store(false, Relaxed);
        unsafe { PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 7, 0) };
    });
}

/// Videos\Screen Recordings, where Windows' own recorder puts them.
fn new_file() -> Result<PathBuf, String> {
    let dir = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r"Videos\Screen Recordings");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut t: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut t) };
    let stem = shotcfg::file_name("Recording %Y-%m-%d %H-%M-%S", [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond], "");
    (1..).map(|n| dir.join(if n == 1 { format!("{stem}.mp4") } else { format!("{stem} ({n}).mp4") })).find(|p| !p.exists()).ok_or_else(String::new)
}

unsafe fn session(r: Rt, sound: bool) -> Result<Film, String> {
    SetThreadDpiAwarenessContext(-4isize as _);
    let path = new_file()?;
    let (ring, pill) = windows(r);
    if pill.is_null() {
        return Err("CreateWindowEx".into()); // nothing to stop it with
    }
    let (file, to) = (path.clone(), pill as isize);
    let worker = thread::spawn(move || {
        let result = capture(r, sound, &file, &STOP, true);
        PostMessageW(to as HWND, OVER, 0, 0);
        result
    });
    let mut m: MSG = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    stop();
    if !ring.is_null() {
        DestroyWindow(ring);
    }
    let why = worker.join().unwrap_or_else(|_| Err(String::new()))?;
    Ok((path.to_string_lossy().into_owned(), why))
}

// ---------- the picture ----------

/// The mouse pointer: no copy of the screen has it, so it is drawn on top.
struct Pointer {
    r: Rt,
    known: (HCURSOR, i32, i32), // the last one and its hot spot
}

impl Pointer {
    fn new(r: Rt) -> Pointer {
        Pointer { r, known: (null_mut(), 0, 0) }
    }

    /// The pointer and where its picture begins in the region. None while it is hidden or elsewhere.
    unsafe fn now(&mut self) -> Option<(windows::Win32::UI::WindowsAndMessaging::HCURSOR, i32, i32)> {
        let mut c: CURSORINFO = zeroed();
        c.cbSize = size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut c) == 0 || c.flags != CURSOR_SHOWING || c.hCursor.is_null() {
            return None;
        }
        if self.known.0 != c.hCursor {
            let mut i: ICONINFO = zeroed();
            if GetIconInfo(c.hCursor, &mut i) == 0 {
                return None;
            }
            DeleteObject(i.hbmMask);
            DeleteObject(i.hbmColor);
            self.known = (c.hCursor, i.xHotspot as i32, i.yHotspot as i32);
        }
        let (x, y) = (c.ptScreenPos.x - self.r.0 - self.known.1, c.ptScreenPos.y - self.r.1 - self.known.2);
        let near = x > -256 && y > -256 && x < self.r.2 - self.r.0 && y < self.r.3 - self.r.1;
        near.then_some((windows::Win32::UI::WindowsAndMessaging::HCURSOR(c.hCursor), x, y))
    }
}

/// The screen copied into memory through GDI. Works everywhere, also across monitors, but slowly on a large one.
pub(super) struct Screen {
    r: Rt,
    size: (i32, i32),
    dc: HDC,
    old: HGDIOBJ,
    bmp: HBITMAP,
    bits: *mut u8,
}

impl Screen {
    unsafe fn new(r: Rt, size: (i32, i32)) -> Option<Screen> {
        let scr = GetDC(null_mut());
        let dc = CreateCompatibleDC(scr);
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.0, biHeight: -size.1, biPlanes: 1, biBitCount: 32, ..zeroed() };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(scr, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), scr);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        SetStretchBltMode(dc, COLORONCOLOR as _); // the smooth one takes far too long for a video
        Some(Screen { r, size, dc, old, bmp, bits: bits.cast() })
    }

    /// The region as it is now. When the screen cannot be copied (locked, an admin prompt) the last picture stays.
    unsafe fn grab(&mut self, pointer: &mut Pointer) -> &[u8] {
        let ((l, t, r, b), (w, h)) = (self.r, self.size);
        let scr = GetDC(null_mut());
        if w == (r - l) & !1 && h == (b - t) & !1 {
            BitBlt(self.dc, 0, 0, w, h, scr, l, t, SRCCOPY);
        } else {
            StretchBlt(self.dc, 0, 0, w, h, scr, l, t, r - l, b - t, SRCCOPY);
        }
        ReleaseDC(null_mut(), scr);
        if let Some((cursor, x, y)) = pointer.now() {
            DrawIconEx(self.dc, x * w / (r - l), y * h / (b - t), cursor.0, 0, 0, 0, null_mut(), DI_NORMAL);
        }
        GdiFlush();
        std::slice::from_raw_parts(self.bits, w as usize * h as usize * 4)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

// ---------- the recording ----------

/// The pictures: from the graphics card where that works, else through GDI.
enum Source {
    Gpu(gpu::Gpu),
    Gdi(Screen),
}

impl Source {
    unsafe fn send(&mut self, out: &mp4::Mp4, pointer: &mut Pointer, n: i64) -> windows::core::Result<()> {
        match self {
            Source::Gpu(g) => out.frame_on_gpu(&g.grab(pointer.now())?, n),
            Source::Gdi(s) => out.frame(s.grab(pointer), n),
        }
    }
}

/// Opens the file and puts the first picture in. The graphics card first; a driver that refuses says so by then.
unsafe fn open<'a>(mf: &'a mp4::Mf, r: Rt, sound: bool, path: &Path, gpu: bool) -> Result<(Source, mp4::Mp4<'a>), String> {
    let (w, h) = plan::video_size(r.2 - r.0, r.3 - r.1);
    let first = |mut s: Source, out: mp4::Mp4<'a>| s.send(&out, &mut Pointer::new(r), 0).map(|()| (s, out));
    if gpu {
        if let Some(g) = gpu::Gpu::open(mf, r, (w, h)) {
            let out = mp4::Mp4::create(mf, path, w, h, sound, Some(&g.manager));
            if let Ok(opened) = out.and_then(|out| first(Source::Gpu(g), out)) {
                return Ok(opened);
            }
        }
    }
    let screen = Screen::new(r, (w, h)).ok_or("CreateDIBSection")?;
    let out = mp4::Mp4::create(mf, path, w, h, sound, None).map_err(|e| e.message())?;
    first(Source::Gdi(screen), out).map_err(|e| e.message())
}

/// Records until `until` is set. Ok: the file plays; with a reason in it when the recording broke off by itself (the disk
/// is full). A file that could not be finished is removed.
pub(super) unsafe fn capture(r: Rt, sound: bool, path: &Path, until: &AtomicBool, gpu: bool) -> Result<Option<String>, String> {
    SetThreadDpiAwarenessContext(-4isize as _);
    let _ = CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED); // ends with the thread
    let Some(mf) = mp4::Mf::load() else {
        return Err(t!("В этой Windows нет Media Foundation: установите Media Feature Pack", "This Windows has no Media Foundation: install the Media Feature Pack", ja: "この Windows には Media Foundation がありません。Media Feature Pack をインストールしてください", pt: "Este Windows não tem o Media Foundation: instale o Media Feature Pack", zh: "此 Windows 缺少 Media Foundation：请安装媒体功能包", tw: "此 Windows 缺少 Media Foundation：請安裝媒體功能套件", uk: "У цій Windows немає Media Foundation: установіть Media Feature Pack").into());
    };
    let result = open(&mf, r, sound, path, gpu).and_then(|(mut source, out)| {
        #[cfg(test)]
        tests::ON_GPU.store(matches!(source, Source::Gpu(_)), Relaxed);
        let recorded = record(&mut source, &out, r, sound, until);
        let closed = out.finish();
        match (recorded, closed) {
            (Err(why), Err(_)) | (Ok(()), Err(why)) => Err(why.message()),
            (recorded, Ok(())) => Ok(recorded.err().map(|e| e.message())),
        }
    });
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

unsafe fn record(source: &mut Source, out: &mp4::Mp4, r: Rt, sound: bool, until: &AtomicBool) -> windows::core::Result<()> {
    let mut pointer = Pointer::new(r);
    let mut device = if sound { sound::Loopback::open() } else { None };
    let mut tried = Instant::now();
    let (begin, mut clock) = (Instant::now(), plan::Clock::default());
    let (mut last, mut written, mut pcm) = (0i64, 0i64, Vec::new());
    while !until.load(Relaxed) {
        let round = Instant::now();
        let now = clock.tick(((round - begin).as_nanos() / 100) as i64);
        TIME.store(now, Relaxed);
        let n = now * plan::FPS / 10_000_000;
        if n > last {
            source.send(out, &mut pointer, n)?;
            last = n;
        }
        if sound {
            if device.as_ref().is_some_and(|d| !d.read(&mut pcm)) {
                device = None; // another output now: open that one
            }
            if device.is_none() && tried.elapsed() > Duration::from_secs(1) {
                tried = Instant::now();
                device = sound::Loopback::open();
            }
            let hole = plan::silence(now, written + pcm.len() as i64 / 4);
            pcm.resize(pcm.len() + hole as usize * 4, 0);
            if !pcm.is_empty() {
                out.sound(&pcm, written)?;
                written += pcm.len() as i64 / 4;
                pcm.clear();
            }
        }
        // +1: just past the next picture's time, not just before it
        let next = (last + 1) * 10_000_000 / plan::FPS + 1 - now;
        thread::sleep(Duration::from_nanos(next.max(0) as u64 * 100).saturating_sub(round.elapsed()));
    }
    Ok(())
}

// ---------- the frame and the small window ----------
