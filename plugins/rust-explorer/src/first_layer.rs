use super::*;
use crate::menu;
use std::{fs, path::Path, process::Command};

fn config() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"WinRust\first-layer.txt"))
}

pub(super) fn pinned_labels(raw: Option<&str>) -> Vec<String> {
    let mut labels = Vec::new();
    for value in raw.unwrap_or("7-Zip").lines().take(256) {
        if !value.is_empty()
            && !value.contains(char::is_control)
            && !labels.iter().any(|s| s == value)
        {
            labels.push(value.to_owned());
        }
    }
    labels
}

pub(super) fn menu_key(text: &str) -> String {
    text.split('\t')
        .next()
        .unwrap_or_default()
        .replace('&', "")
        .trim()
        .to_string()
}

fn local_exe(exe: &Path) -> bool {
    matches!(exe.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        && exe.is_absolute()
        && exe
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
        && exe
            .to_str()
            .is_some_and(|s| !s.contains(char::is_control) && !s[2..].contains(':'))
        && exe.is_file()
}

pub(super) fn app_command(exe: &Path, files: &[PathBuf]) -> Option<Command> {
    if files.is_empty() || !local_exe(exe) {
        return None;
    }
    let mut cmd = Command::new(exe);
    cmd.args(files);
    Some(cmd)
}

unsafe fn entries(shell: HMENU) -> Vec<(i32, String)> {
    unsafe {
        let mut items = Vec::new();
        if shell.is_invalid() {
            return items;
        }
        for i in 0..GetMenuItemCount(Some(shell)) {
            let mut buf = [0u16; 512];
            let n = GetMenuStringW(shell, i as u32, Some(&mut buf), MF_BYPOSITION);
            if n <= 0 || n >= 511 || GetMenuState(shell, i as u32, MF_BYPOSITION) & 3 != 0 {
                continue;
            }
            let key = menu_key(&String::from_utf16_lossy(&buf[..n as usize]));
            if key.is_empty()
                || key.contains(char::is_control)
                || items.iter().any(|(_, v)| v == &key)
            {
                continue;
            }
            if !GetSubMenu(shell, i).is_invalid() || (1..=0x7fff).contains(&GetMenuItemID(shell, i))
            {
                items.push((i, key))
            }
        }
        items
    }
}

pub(super) unsafe fn append_pinned(shell: HMENU, short: HMENU, pins: &[String]) {
    unsafe {
        for (i, label) in entries(shell).into_iter().rev() {
            if !pins.contains(&label) {
                continue;
            }
            let sub = GetSubMenu(shell, i);
            if sub.is_invalid() {
                menu::item(
                    short.0,
                    GetMenuItemID(shell, i) as usize,
                    "\u{E8A7}",
                    &label,
                    false,
                );
            } else if RemoveMenu(shell, i as u32, MF_BYPOSITION).is_ok() {
                // Transfer ownership so the two popup guards never destroy the same submenu.
                menu::submenu(short.0, "\u{E8B7}", &label, sub.0);
            }
        }
    }
}

fn rows(raw: Option<&str>, kind: u8) -> Vec<(String, String)> {
    let text = raw.unwrap_or("7-Zip");
    if text.lines().next() != Some("!menu2") {
        if kind == 2 {
            return Vec::new();
        }
        let mut v: Vec<_> = pinned_labels(raw)
            .into_iter()
            .map(|name| (name, String::new()))
            .collect();
        for path in text
            .lines()
            .filter_map(|l| l.strip_prefix("@exe\t"))
            .take(256)
        {
            let name = Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            v.push((name.to_string(), path.into()));
        }
        return v;
    }
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let parts = l.split('\t').collect::<Vec<_>>();
            let [k, "1", label, path] = parts.as_slice() else {
                return None;
            };
            if k.parse::<u8>().ok() != Some(kind)
                || label.trim().is_empty()
                || label.contains(char::is_control)
            {
                return None;
            }
            if !path.is_empty()
                && !(Path::new(path).is_absolute() && path.to_ascii_lowercase().ends_with(".exe"))
            {
                return None;
            }
            Some((label.to_string(), path.to_string()))
        })
        .take(512)
        .collect()
}

#[derive(Default)]
struct Icons(Vec<usize>);
impl Drop for Icons {
    fn drop(&mut self) {
        for handle in self.0.drain(..) {
            unsafe {
                windows_sys::Win32::Graphics::Gdi::DeleteObject(handle as _);
            }
        }
    }
}
#[derive(Default)]
pub(crate) struct QuickState {
    pub shares: Vec<crate::share::ShareEntry>,
    pub built: bool,
    apps: Vec<PathBuf>,
    icons: Icons,
}
impl QuickState {
    pub(crate) unsafe fn build(&mut self, shell: HMENU, root: HMENU, kind: u8) {
        unsafe {
            self.built = true;
            let raw = config().and_then(|p| fs::read_to_string(p).ok());
            for (name, path) in rows(raw.as_deref(), kind) {
                if path.is_empty() {
                    if kind == 2 {
                        let id = match bg(&name) {
                            "@cmd" => 17,
                            "@term" if crate::wt().is_some() => 18,
                            "@code" if crate::code().is_some() => 19,
                            _ => continue,
                        };
                        menu::item(root.0, id, "\u{E756}", label(bg(&name)), false);
                    } else {
                        append_pinned(shell, root, &[name]);
                    }
                    continue;
                }
                let exe = PathBuf::from(&path);
                let id = 0x9600 + self.apps.len();
                if local_exe(&exe) {
                    let icon = crate::openwith::icon_bitmap(&path, 0);
                    if icon.is_null() {
                        menu::item(root.0, id, "\u{E8A7}", &name, false)
                    } else {
                        self.icons.0.push(icon as usize);
                        menu::item_icon(root.0, id, &name, icon)
                    }
                } else {
                    menu::item_off(root.0, id, "\u{E8A7}", &name)
                }
                self.apps.push(exe);
            }
        }
    }
    pub(crate) fn apply(self, h: *mut c_void, id: u32, paths: &[PathBuf]) {
        if self
            .apps
            .get(id.wrapping_sub(0x9600) as usize)
            .and_then(|exe| app_command(exe, paths))
            .and_then(|mut c| c.spawn().ok())
            .is_none()
        {
            crate::actions::warn(h, openerror());
        }
    }
}
pub(crate) fn kind(paths: &[PathBuf]) -> u8 {
    u8::from(!paths.is_empty() && paths.iter().all(|p| p.is_dir()))
}

fn available(path: &Path) -> Vec<String> {
    unsafe {
        let Ok(cm) = ui::<IContextMenu>(HWND::default(), &[path.to_owned()]) else {
            return vec![];
        };
        let Ok(m) = CreatePopupMenu() else {
            return vec![];
        };
        let _guard = menu::Popup::new(m.0);
        if cm.QueryContextMenu(m, 0, 1, 0x7fff, CMF_NORMAL).is_err() {
            return vec![];
        }
        strip_system_zip(m);
        entries(m).into_iter().map(|(_, name)| name).collect()
    }
}
use crate::menu_text::*;
#[path = "menu_panel.rs"]
mod panel;
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    name: String,
    path: String,
    on: bool,
}
type Data = [Vec<Row>; 3];
fn bg(s: &str) -> &str {
    for tag in ["@cmd", "@term", "@code"] {
        if label(tag) == s {
            return tag;
        }
    }
    match s {
        "命令提示字元" | "Command Prompt" => "@cmd",
        "在終端機中開啟" | "Open in Terminal" => "@term",
        "在 VS Code 中開啟" | "Open in VS Code" => "@code",
        _ => s,
    }
}
fn label(s: &str) -> &str {
    match s {
        "@cmd" => cmd(),
        "@term" => terminal(),
        "@code" => code(),
        _ => s,
    }
}
fn decode(raw: Option<&str>) -> Data {
    let mut data: Data = Default::default();
    if raw.and_then(|s| s.lines().next()) == Some("!menu2") {
        for l in raw.unwrap_or_default().lines().skip(1) {
            let v = l.split('\t').collect::<Vec<_>>();
            let [k, on, n, p] = v.as_slice() else { continue };
            let Ok(i) = k.parse::<usize>() else { continue };
            if i < 3 && !n.is_empty() {
                if i == 2 && p.is_empty()
                    && let Some(row) = data[i].iter_mut().find(|r| r.path.is_empty() && r.name == bg(n))
                {
                    row.on |= *on == "1";
                    continue;
                }
                data[i].push(Row {
                    name: if i == 2 && p.is_empty() { bg(n) } else { n }.to_string(),
                    path: p.to_string(),
                    on: *on == "1",
                });
            }
        }
    } else {
        for (i, target) in data.iter_mut().enumerate() {
            *target = rows(raw, i as u8)
                .into_iter()
                .map(|(name, path)| Row {
                    name,
                    path,
                    on: true,
                })
                .collect();
        }
    }
    data
}
fn encode(data: &Data) -> String {
    let mut text = String::from("!menu2\n");
    for (i, page) in data.iter().enumerate() {
        for r in page {
            if r.on || !r.path.is_empty() {
                text.push_str(&format!("{i}\t{}\t{}\t{}\n", r.on as u8, r.name, r.path))
            }
        }
    }
    text
}
fn move_row(page: &mut Vec<Row>, from: usize, to: usize) {
    if from < page.len() && to < page.len() {
        let r = page.remove(from);
        page.insert(to, r);
    }
}
fn matches_search(name: &str, q: &str) -> bool {
    name.to_lowercase().contains(&q.trim().to_lowercase())
}
fn save(original: &Option<String>, data: &Data) -> std::io::Result<()> {
    use std::io::{ErrorKind, Write};
    let path = config().ok_or(ErrorKind::NotFound)?;
    fs::create_dir_all(path.parent().unwrap())?;
    // Exclusive sharing serializes writers across Explorer windows on the supported MSRV.
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = fs::OpenOptions::new()
        .share_mode(0)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lck"))?;

    let current = match fs::read_to_string(&path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if &current != original || data.iter().any(|p| p.iter().filter(|r| r.on).count() > 512) {
        return Err(ErrorKind::InvalidData.into());
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(encode(data).as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub(crate) fn settings(h: *mut c_void) {
    let (_, dir, paths) = crate::selected();
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let file = paths
        .iter()
        .find(|p| p.is_file())
        .unwrap_or(&current)
        .clone();
    let folder = paths.iter().find(|p| p.is_dir()).unwrap_or(&dir).clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        init();
        let _ = tx.send([available(&file), available(&folder)]);
        unsafe {
            windows::Win32::System::Ole::OleUninitialize();
        }
    });
    let original = config().and_then(|p| fs::read_to_string(p).ok());
    let mut data = decode(original.as_deref());
    let mut extra = vec!["@cmd"];
    if crate::wt().is_some() {
        extra.push("@term")
    }
    if crate::code().is_some() {
        extra.push("@code")
    }
    for s in extra {
        if !data[2].iter().any(|r| r.name == s) {
            data[2].push(Row {
                name: s.into(),
                path: String::new(),
                on: false,
            })
        }
    }
    panel::show(h, original, data, rx);
}
#[test]
#[ignore = "isolated WinRust QA helper required"]
fn first_layer_roundtrip() {
    let exe = PathBuf::from(std::env::var_os("WR_QA_EXE").unwrap());
    let report = PathBuf::from(std::env::var_os("WR_QA_REPORT").unwrap());
    let path = config().unwrap();
    assert_eq!(exe.parent(), path.parent().unwrap().parent());
    assert!(!path.exists());
    let paths = [
        exe.with_file_name("檔案 一.txt"),
        exe.with_file_name("檔案 &二.txt"),
    ];
    for f in &paths {
        fs::write(f, "test").unwrap()
    }

    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("!menu2\n0\t1\t測試\t{}", exe.display())).unwrap();
    let mut q = QuickState::default();
    unsafe {
        let root = CreatePopupMenu().unwrap();
        let _guard = menu::Popup::new(root.0);
        q.build(HMENU::default(), root, 0);
        assert_eq!(GetMenuItemID(root, 0), 0x9600);
        assert_eq!(GetMenuItemCount(Some(root)), 1);
    }
    let _ = fs::remove_file(&report);
    q.apply(std::ptr::null_mut(), 0x9600, &paths);
    for _ in 0..100 {
        if report.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(
        fs::read_to_string(report).unwrap(),
        format!("{}\n{}", paths[0].display(), paths[1].display())
    );
    fs::remove_file(path).unwrap();
}
#[test]
fn first_layer_context_order() {
    let old = "7-Zip\n@exe\tC:\\工具.exe";
    assert_eq!(rows(Some(old), 0), rows(Some(old), 1));
    assert!(rows(Some(old), 2).is_empty());
    assert_eq!(rows(None, 0)[0].0, "7-Zip");
    let data = "!menu2\n0\t1\t測試\tC:\\工具.exe\n0\t0\t隱藏\t\n0\t1\t7-Zip\t\n1\t1\t開啟\t\n2\t1\t命令提示字元\t\n2\t1\t壞\tbad.cmd";
    assert_eq!(
        rows(Some(data), 0)
            .iter()
            .map(|v| v.0.as_str())
            .collect::<Vec<_>>(),
        ["測試", "7-Zip"]
    );
    assert_eq!(rows(Some(data), 1)[0].0, "開啟");
    assert_eq!(rows(Some(data), 2).len(), 1);
    assert!(rows(Some("!menu2\n"), 1).is_empty());
}
#[test]
fn first_layer_editor_model() {
    let raw = "!menu2\n0\t1\t7-Zip\t\n0\t0\tCopy\t\n1\t1\t7-Zip\t\n2\t1\t命令提示字元\t";
    let mut data = decode(Some(raw));
    assert_eq!(data[2][0].name, "@cmd");
    assert_eq!(data[1].len(), 1);
    data[0][1].on = true;
    move_row(&mut data[0], 1, 0);
    assert_eq!(rows(Some(&encode(&data)), 0)[0].0, "Copy");
    assert_eq!(decode(Some(&encode(&data))), data);
    assert!(!matches_search("7-Zip", "copy"));
    assert!(matches_search("7-Zip", "zip"));
    assert_eq!(decode(None)[1][0].name, "7-Zip");
}

#[test]
fn background_language_independent() {
    let raw = "!menu2\n2\t0\t@term\t\n2\t1\tOpen in Terminal\t\n2\t1\tOpen in VS Code\t\n2\t1\tCommand Prompt\t\n2\t1\tOpen in Terminal\tC:\\custom.exe";
    let data = decode(Some(raw));
    assert_eq!(data[2].len(), 4);
    assert_eq!(data[2][0].name, "@term");
    assert!(data[2][0].on);
    assert_eq!(data[2][1].name, "@code");
    assert_eq!(data[2][2].name, "@cmd");
    assert_eq!(data[2][3].name, "Open in Terminal");
    assert_eq!(bg(terminal()), "@term");
}
