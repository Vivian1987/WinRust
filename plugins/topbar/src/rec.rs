//! Screen recording: a region of the screen into an MP4 file. `start` opens a frame around the region and a small window
//! with the time and Stop, both left out of the picture; a second thread copies the screen and hands it to `mp4`.
//! Nothing here touches the bar's thread: it only gets SNIP 7 when the file is there (`rec_notice`).
use super::*;
use std::{path::Path, sync::atomic::AtomicI64, time::{Duration, Instant}};
use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext};

mod gpu;
mod mp4;
pub(crate) mod plan;
mod sound;
use plan::Rt;

/// A finished recording: its file, and why it ended when nobody stopped it.
pub(crate) type Film = (String, Option<String>);

/// How the last recording ended (taken by `rec_notice`).
pub(crate) static DONE: Mutex<Option<Result<Film, String>>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static TIME: AtomicI64 = AtomicI64::new(0); // length so far, 100 ns
const OVER: u32 = WM_APP + 1; // to the small window: the file is written


mod capture;
mod pill;

pub(crate) use capture::{running, stop, finish, start};
pub(crate) use pill::{stop_text};
#[cfg(test)]
use capture::capture;
#[cfg(test)]
use pill::{windows};

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) static ON_GPU: AtomicBool = AtomicBool::new(false); // which way the last recording went

    /// Records a window of its own for `secs` and reads the file back. The window has a red, a green, a blue and a white
    /// quarter and a black bar that moves; the small window with the time lies over it and must not be in the picture.
    /// Needs a desktop and shows something on it, so it is not part of the check:
    /// `cargo test -p topbar --bin topbar recording_ -- --ignored --test-threads 1`
    unsafe fn record_a_window(name: &str, gpu: bool, secs: f32) {
        let path = std::env::temp_dir().join(format!("winrust-{name}.mp4"));
        SetThreadDpiAwarenessContext(-4isize as _);
        let (x, y, w, h) = (80, 80, 643, 361); // odd on purpose
        let hw = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP | WS_VISIBLE, x, y, w, h, null_mut(), null_mut(), null_mut(), null());
        let begin = Instant::now();
        let draw = || {
            let mut m: MSG = zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            let dc = GetDC(hw);
            let at = (begin.elapsed().as_millis() as i32 / 10) % w;
            for (i, c) in [rgb(255, 0, 0), rgb(0, 255, 0), rgb(0, 0, 255), rgb(255, 255, 255)].into_iter().enumerate() {
                let (l, t) = (i as i32 % 2 * w / 2, i as i32 / 2 * h / 2);
                let br = CreateSolidBrush(c);
                FillRect(dc, &RECT { left: l, top: t, right: l + w / 2 + 1, bottom: t + h / 2 + 1 }, br);
                DeleteObject(br);
            }
            FillRect(dc, &RECT { left: at, top: 0, right: at + 8, bottom: h }, GetStockObject(BLACK_BRUSH));
            ReleaseDC(hw, dc);
            thread::sleep(Duration::from_millis(15));
        };
        for _ in 0..10 {
            draw();
        }
        let (ring, pill) = windows((x, y, x + w, y + h));
        SetWindowPos(pill, HWND_TOPMOST, x + 350, y + 200, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        TIME.store(0, Relaxed);
        let until: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
        let file = path.clone();
        let asked = Instant::now();
        let worker = thread::spawn(move || capture((x, y, x + w, y + h), true, &file, until, gpu));
        while TIME.load(Relaxed) == 0 && asked.elapsed() < Duration::from_secs(20) && !worker.is_finished() {
            draw();
        }
        let opened = asked.elapsed();
        while (TIME.load(Relaxed) as f32) < secs * 1e7 && !worker.is_finished() {
            draw();
        }
        until.store(true, Relaxed);
        let result = worker.join().unwrap();
        for w in [pill, ring, hw] {
            DestroyWindow(w);
        }
        assert_eq!(result, Ok(None));
        assert_eq!(ON_GPU.load(Relaxed), gpu, "the other way was taken (is the computer locked?)");

        let _ = CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        let mf = mp4::Mf::load().unwrap();
        let film = mp4::play(&mf, &path, (secs * 0.5e7) as i64).unwrap();
        println!("{name}: opened in {opened:?}, {} pictures, ends at {} ms, {} sound frames, {} bytes", film.frames, film.end / 10_000, film.sound, std::fs::metadata(&path).unwrap().len());
        assert_eq!(film.size, (642, 360));
        assert!((film.end as f32 / 1e7 - secs).abs() < 0.2, "as long as it was recorded");
        assert!(film.frames as f32 > secs * 27.0, "{} pictures in {secs} s", film.frames);
        assert!((film.sound as f32 / 48_000.0 - secs).abs() < 0.3, "sound as long as the picture");
        // of 9 points in each quarter most have its colour (the moving bar and the real pointer may cover some)
        for (q, want) in QUARTERS.into_iter().enumerate() {
            let good = (0..9).filter(|i| {
                let (px, py) = (q % 2 * 321 + 60 + i % 3 * 90, q / 2 * 180 + 40 + i / 3 * 50);
                let at = (py * 642 + px) * 4;
                (0..3).all(|c| (film.px[at + c] as i32 - want[c]).abs() < 24)
            });
            let good = good.count();
            assert!(good >= 5, "{name}: quarter {q}: {good} of 9 points have the colour {want:?}");
        }
        let _ = std::fs::remove_file(&path);
    }

    const QUARTERS: [[i32; 3]; 4] = [[0, 0, 255], [0, 255, 0], [255, 0, 0], [255, 255, 255]]; // BGR

    /// Pictures made in memory keep their colours and their way up, on both ways into the encoder. Nothing is shown, but
    /// it needs Windows' encoders, which a build server may lack.
    #[test]
    #[ignore]
    fn recording_keeps_the_colours() {
        unsafe {
            SetThreadDpiAwarenessContext(-4isize as _);
            let _ = CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let mf = mp4::Mf::load().unwrap();
            for (w, h, on_gpu) in [(642usize, 360usize, false), (642, 360, true), (1282, 720, false), (1282, 720, true)] {
                let px: Vec<u8> = (0..w * h).flat_map(|i| { let q = QUARTERS[i / w * 2 / h * 2 + i % w * 2 / w]; [q[0] as u8, q[1] as u8, q[2] as u8, 255] }).collect();
                let path = std::env::temp_dir().join(format!("winrust-colours-{h}-{on_gpu}.mp4"));
                let gpu = on_gpu.then(|| gpu::Gpu::prepare(&mf, (0, 0, w as i32, h as i32), (w as i32, h as i32)).expect("Direct3D 11"));
                let out = mp4::Mp4::create(&mf, &path, w as i32, h as i32, false, gpu.as_ref().map(|g| &g.manager)).unwrap();
                for n in 0..30 {
                    match &gpu {
                        Some(g) => out.frame_on_gpu(&g.upload(&px).unwrap(), n).unwrap(),
                        None => out.frame(&px, n).unwrap(),
                    }
                }
                out.finish().unwrap();
                let film = mp4::play(&mf, &path, 5_000_000).unwrap();
                let _ = std::fs::remove_file(&path);
                assert_eq!((film.size, film.frames), ((w, h), 30));
                // everywhere but close to the borders between the colours: rows read at a wrong width would come out slanted
                for (x, y) in (0..h).step_by(7).flat_map(|y| (0..w).step_by(7).map(move |x| (x, y))) {
                    if x.abs_diff(w / 2) < 8 || y.abs_diff(h / 2) < 8 {
                        continue;
                    }
                    let (want, got) = (QUARTERS[y * 2 / h * 2 + x * 2 / w], &film.px[(y * w + x) * 4..][..3]);
                    assert!((0..3).all(|c| (got[c] as i32 - want[c]).abs() < 24), "{w}x{h} gpu={on_gpu} at {x},{y}: {got:?} for {want:?}");
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn recording_on_the_graphics_card() {
        unsafe { record_a_window("gpu", true, 3.0) }
    }

    #[test]
    #[ignore]
    fn recording_through_gdi() {
        unsafe { record_a_window("gdi", false, 3.0) }
    }

    /// The whole main screen: how many pictures a second this computer manages.
    #[test]
    #[ignore]
    fn recording_the_whole_screen_keeps_up() {
        unsafe {
            SetThreadDpiAwarenessContext(-4isize as _);
            let path = std::env::temp_dir().join("winrust-screen.mp4");
            let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            TIME.store(0, Relaxed);
            static UNTIL: AtomicBool = AtomicBool::new(false);
            let (file, asked) = (path.clone(), Instant::now());
            let worker = thread::spawn(move || capture((0, 0, w, h), true, &file, &UNTIL, true));
            while TIME.load(Relaxed) < 40_000_000 && !worker.is_finished() && asked.elapsed() < Duration::from_secs(30) {
                thread::sleep(Duration::from_millis(20));
            }
            UNTIL.store(true, Relaxed);
            let result = worker.join().unwrap();
            let _ = CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let film = mp4::play(&mp4::Mf::load().unwrap(), &path, 0).unwrap();
            println!("screen {w}x{h}: {} pictures in {} ms, on the graphics card: {}, {result:?}", film.frames, film.end / 10_000, ON_GPU.load(Relaxed));
            let _ = std::fs::remove_file(&path);
            assert!(ON_GPU.load(Relaxed), "GDI was used (is the computer locked?)");
            assert!(film.frames >= 108, "{} pictures in 4 s", film.frames);
        }
    }
}
