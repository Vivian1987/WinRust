//! topbar flyouts: loading icons of the Start list in the background.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

const ICON_CACHE_CAP: usize = 1024; // every Start entry is pre-warmed now: the cache must hold the whole list

#[derive(Default)]
struct IconQueue {
    generation: u64,
    fifo: VecDeque<(Vec<u16>, i32, u64)>,
    queued: HashSet<Vec<u16>>,
}

impl IconQueue {
    fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.fifo.clear();
        self.queued.clear();
    }

    fn finish(&mut self, path: &[u16], generation: u64) -> bool {
        generation == self.generation && self.queued.remove(path)
    }
}

static ICON_WORK: OnceLock<(Mutex<IconQueue>, Condvar)> = OnceLock::new();
static ICON_DONE: Mutex<Vec<(Vec<u16>, isize)>> = Mutex::new(Vec::new());

fn icon_worker() -> &'static (Mutex<IconQueue>, Condvar) {
    ICON_WORK.get_or_init(|| {
        let pair = (Mutex::new(IconQueue::default()), Condvar::new());
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let (lock, cvar) = ICON_WORK.get().unwrap();
            loop {
                let item = {
                    let mut q = lock.lock().unwrap();
                    while q.fifo.is_empty() {
                        q = cvar.wait(q).unwrap();
                    }
                    q.fifo.pop_front().unwrap()
                };
                let ic = lnk_icon_at(&item.0, item.1);
                {
                    let mut q = lock.lock().unwrap();
                    if !q.finish(&item.0, item.2) {
                        if !ic.is_null() { DestroyIcon(ic); }
                        continue;
                    }
                    ICON_DONE.lock().unwrap().push((item.0, ic as isize));
                }
                // Post for every finished icon: a single post that lands on a panel being closed (or is handled while
                // the panel is not the current one) must not silence the worker for the rest of the session.
                let hw = START_HW.load(Relaxed);
                if hw != 0 {
                    PostMessageW(hw as HWND, WM_APP_ICON, 0, 0);
                }
            }
        });
        pair
    })
}

pub(super) fn enqueue_icon(path: Vec<u16>, px: i32) {
    let (lock, cvar) = icon_worker();
    let mut q = lock.lock().unwrap();
    if q.queued.insert(path.clone()) {
        let generation = q.generation;
        q.fifo.push_back((path, px, generation));
        cvar.notify_one();
    }
}

/// Queues every app icon that is not cached yet (UI thread only: `ICONS` is thread-local). Opening Start warms the
/// whole list in the background, so scrolling down finds the icons already there instead of iconless rows.
pub(super) fn enqueue_missing_icons() {
    let px = icon_px().max(sc(48));
    let apps = lock_apps();
    let pin_paths: Vec<Vec<u16>> = lock_pins().all_paths().into_iter().map(wide).collect();
    ICONS.with_borrow_mut(|m| {
        for a in apps.iter().filter(|a| !a.is_group) {
            if !m.contains_key(&a.path) {
                enqueue_icon(a.path.clone(), px);
            }
        }
        for path in pin_paths {
            if !m.contains_key(&path) {
                enqueue_icon(path, px);
            }
        }
    });
}

/// Clears cached Start icons (e.g. when the user changes icon size) so they reload at the new size.
pub unsafe fn clear_icons() {
    if let Some((lock, _)) = ICON_WORK.get() {
        lock.lock().unwrap().reset();
    }
    ICONS.with_borrow_mut(|m| {
        for (_, ic) in m.drain() {
            if !ic.is_null() {
                DestroyIcon(ic);
            }
        }
    });
    ICON_RETRY.with_borrow_mut(|r| r.clear());
    for (_, ic) in ICON_DONE.lock().unwrap().drain(..) {
        if ic != 0 {
            DestroyIcon(ic as HICON);
        }
    }
}

pub(super) unsafe fn drain_ready_icons() -> bool {
    let ready: Vec<(Vec<u16>, isize)> = {
        let mut g = ICON_DONE.lock().unwrap();
        if g.is_empty() {
            return false;
        }
        std::mem::take(&mut *g)
    };
    ICONS.with_borrow_mut(|m| {
        if m.len() + ready.len() > ICON_CACHE_CAP {
            for (_, ic) in m.drain() {
                if !ic.is_null() {
                    DestroyIcon(ic);
                }
            }
        }
        for (path, raw) in ready {
            let ic = raw as HICON;
            if !ic.is_null() {
                ICON_RETRY.with_borrow_mut(|r| { r.remove(&path); }); // a retry that worked
            }
            if let Some(old) = m.insert(path, ic) {
                if !old.is_null() && old != ic {
                    DestroyIcon(old);
                }
            }
        }
    });
    true
}

#[test]
fn old_icon_result_cannot_consume_a_new_request_for_the_same_path() {
    let mut q = IconQueue::default();
    let path = vec![65, 0];
    q.queued.insert(path.clone());
    let old = q.generation;
    q.fifo.push_back((path.clone(), 24, old));
    q.reset();
    assert!(q.fifo.is_empty());
    assert!(q.queued.insert(path.clone()));
    assert!(!q.finish(&path, old));
    assert!(q.finish(&path, q.generation));
}
