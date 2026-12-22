//! rust-explorer: the thumbnails of the folders seen in this window, kept so that a folder opened again shows them at once.
//! A file that changed since (another write time or size) gets a new one. When there are too many, the least used folder's
//! go first (`folders::score`); a folder never pushes out one that is used more.

use super::*;
use std::collections::HashMap;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;

const MAX_BYTES: usize = 128 << 20;
const MAX_COUNT: usize = 2700; // a process may have 10 000 GDI handles; small pictures would use them up before the memory

struct Pic { time: u64, size: u64, bmp: isize }

#[derive(Default)]
struct Cache { px: i32, count: usize, dirs: HashMap<PathBuf, HashMap<String, Pic>> }

impl Cache {
    fn drop_dir(&mut self, dir: &Path) {
        let Some(pics) = self.dirs.remove(dir) else { return };
        self.count -= pics.len();
        for p in pics.into_values() { unsafe { DeleteObject(p.bmp as _); } }
    }

    /// Pictures of one size only: another one empties the cache.
    fn fit(&mut self, px: i32) {
        if self.px == px { return; }
        for d in self.dirs.keys().cloned().collect::<Vec<_>>() { self.drop_dir(&d); }
        self.px = px;
    }
}

thread_local! { static CACHE: RefCell<Cache> = RefCell::new(Cache::default()); }

fn most(px: i32) -> usize { (MAX_BYTES / (px * px * 4).max(1) as usize).clamp(1, MAX_COUNT) }

/// A folder's size arrives later and is not part of its picture.
fn size_key(r: &Row) -> u64 { if r.dir { 0 } else { r.size } }

/// The folder to clear for one with the score `mine`: the least used of the `others`, unless all are used more.
fn victim(others: impl Iterator<Item = (PathBuf, f32)>, mine: f32) -> Option<PathBuf> {
    others.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|v| v.1 <= mine).map(|v| v.0)
}

/// Adds picture `bmp` to the image list of the view shown; its index, -1 on failure. The caller keeps `bmp`.
pub(super) unsafe fn add(himl: isize, ghiml: isize, grouped: bool, bmp: isize) -> i32 { unsafe {
    if !grouped { return ImageList_Add(himl as _, bmp as _, ptr::null_mut()); }
    // the grouped icon view has its own taller image list, which leaves room above the picture for the heading
    let gb = sh::pad_group(bmp as _);
    if gb.is_null() { return -1; }
    let i = ImageList_Add(ghiml as _, gb as _, ptr::null_mut());
    DeleteObject(gb as _);
    i
}}

/// The kept picture of `r`, still owned by the cache.
pub(super) fn get(dir: &Path, r: &Row) -> Option<isize> {
    CACHE.with_borrow(|c| {
        if c.px != thumb() { return None; }
        c.dirs.get(dir)?.get(&r.name).filter(|p| p.time == r.time && p.size == size_key(r)).map(|p| p.bmp)
    })
}

/// Takes over `bmp`, the picture of `r`.
pub(super) fn keep(dir: &Path, r: &Row, bmp: isize) {
    CACHE.with_borrow_mut(|c| {
        c.fit(thumb());
        // shortcut: pictures of deleted and renamed files stay until their folder is cleared or refreshed
        let known = c.dirs.get(dir).is_some_and(|d| d.contains_key(&r.name));
        while !known && c.count >= most(c.px) {
            let others = c.dirs.keys().filter(|d| *d != dir).map(|d| (d.clone(), folders::score(d)));
            let Some(d) = victim(others, folders::score(dir)) else {
                unsafe { DeleteObject(bmp as _); }
                return;
            };
            c.drop_dir(&d);
        }
        let pic = Pic { time: r.time, size: size_key(r), bmp };
        match c.dirs.entry(dir.to_path_buf()).or_default().insert(r.name.clone(), pic) {
            Some(old) => unsafe { DeleteObject(old.bmp as _); },
            None => c.count += 1,
        }
    });
}

/// Refresh asks for new pictures of `dir`.
pub(super) fn forget(dir: &Path) { CACHE.with_borrow_mut(|c| c.drop_dir(dir)); }

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::CreateBitmap;

    #[test]
    fn the_least_used_folder_goes_first() {
        let of = |mine: f32| victim([("often", 9.0), ("rare", 1.0), ("some", 3.0)].into_iter().map(|(d, s)| (d.into(), s)), mine);
        assert_eq!(of(5.0), Some("rare".into()));
        assert_eq!(of(1.0), Some("rare".into()), "as little used: the folder on screen wins");
        assert_eq!(of(0.5), None, "a rare folder pushes nothing out");
        assert_eq!(victim(std::iter::empty(), 5.0), None);
    }

    #[test]
    fn memory_and_handles_are_limited() {
        assert_eq!(most(48), MAX_COUNT);
        assert_eq!(most(256), 512);
        assert_eq!(most(0), MAX_COUNT);
    }

    #[test]
    fn a_changed_file_needs_a_new_picture() {
        let dir = Path::new(r"C:\pics-test");
        let row = |time, size| Row { name: "a.png".into(), dir: false, size, time, icon: -1, thumb: -1, hdr: false, grp: -1 };
        let bmp = || unsafe { CreateBitmap(1, 1, 1, 32, ptr::null()) as isize };
        let first = bmp();
        keep(dir, &row(1, 10), first);
        assert_eq!(get(dir, &row(1, 10)), Some(first));
        assert_eq!(get(dir, &row(2, 10)), None);
        assert_eq!(get(dir, &row(1, 11)), None);
        assert_eq!(get(Path::new(r"C:\other"), &row(1, 10)), None);
        keep(dir, &row(2, 10), bmp());
        assert_eq!(CACHE.with_borrow(|c| c.count), 1, "the old one was replaced");
        forget(dir);
        assert_eq!(get(dir, &row(2, 10)), None);
        assert_eq!(CACHE.with_borrow(|c| c.count), 0);
    }
}
