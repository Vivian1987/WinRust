//! Local HTTP/1.1 LAN QR file transfer server (opt-in, staged uploads with PC-side confirmation).
use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_APP},
};
use winrust_common::{t, tf};
use crate::{
    jobs, lan_net, owner_alive, qr_code,
    share_qr::{self, NicEndpoint, PendingSummary, SharePayload, WM_QR_PENDING, WM_QR_SAVE_DONE},
    warn,
};

const MAX_FILES: usize = 500;
const MAX_PENDING: usize = 50;
const MAX_CONNS: usize = 16;
const MAX_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;  // 512 MiB per file
const MAX_STAGED_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB total staged + in-flight
const HEADER_DEADLINE: Duration = Duration::from_secs(10);
const UPLOAD_DEADLINE: Duration = Duration::from_secs(300);
const STREAM_BUF: usize = 256 * 1024;

static UPLOAD_SEQ: AtomicU64 = AtomicU64::new(1);

/// Opt-in marker file: LAN QR is disabled by default until enabled by the user.
pub fn enabled_marker() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust\lan-qr-enabled")
}

pub fn enabled() -> bool { enabled_marker().exists() }

/// Shared localized menu/badge label.
pub fn label() -> &'static str {
    t!("QR-обмен по LAN", "LAN QR", ja: "LAN QR", pt: "QR LAN", zh: "局域网互传", es: "QR LAN", de: "LAN-QR", fr: "QR LAN", tr: "LAN QR", tw: "區域網路互傳", ko: "LAN QR")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UploadState { Pending, Saved, Rejected }

impl UploadState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Saved => "saved",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Clone, Debug)]
struct SharedFile {
    index: usize,
    name: String,
    rel_name: String,
    full_path: PathBuf,
    size: u64,
    size_text: String,
    is_media: bool,
    uploaded: bool,
}

#[derive(Clone, Debug)]
struct PendingUpload {
    id: u64,
    name: String,
    size: u64,
    size_text: String,
    staged_path: PathBuf,
}

#[derive(Clone, Debug)]
struct UploadReceipt {
    id: u64,
    name: String,
    size: String,
    state: UploadState,
}

#[derive(Clone, Debug, Default)]
pub struct AcceptOutcome {
    pub saved: usize,
    pub error: Option<String>,
}

pub struct ShareSession {
    token: String,
    title: String,
    summary: String,
    save_dir: PathBuf,
    stage_dir: PathBuf,
    owner_hwnd: isize,
    qr_hwnd: AtomicIsize,
    port: u16,
    stop: AtomicBool,
    active_conns: AtomicUsize,
    staged_bytes: AtomicU64,
    active_uploads: (Mutex<usize>, Condvar),
    items: Mutex<Vec<SharedFile>>,
    pending: Mutex<Vec<PendingUpload>>,
    receipts: Mutex<Vec<UploadReceipt>>,
    last_save: Mutex<Option<AcceptOutcome>>,
    saving: AtomicBool,
}

struct UploadWorkerGuard<'a>(&'a ShareSession);
impl<'a> UploadWorkerGuard<'a> {
    fn enter(s: &'a ShareSession) -> Self {
        let (lock, _) = &s.active_uploads;
        *lock.lock().unwrap() += 1;
        Self(s)
    }
}
impl Drop for UploadWorkerGuard<'_> {
    fn drop(&mut self) {
        let (lock, cv) = &self.0.active_uploads;
        let mut n = lock.lock().unwrap();
        *n = n.saturating_sub(1);
        if *n == 0 { cv.notify_all(); }
    }
}

impl ShareSession {
    fn post_qr(&self, msg: u32) {
        let qh = self.qr_hwnd.load(Relaxed);
        if qh != 0 && unsafe { IsWindow(qh as HWND) != 0 } {
            unsafe { PostMessageW(qh as HWND, msg, 0, 0) };
        }
    }

    fn set_receipt(&self, id: u64, state: UploadState) {
        let mut r = self.receipts.lock().unwrap();
        if let Some(item) = r.iter_mut().find(|x| x.id == id) { item.state = state; }
    }

    fn try_reserve_staged(&self, bytes: u64) -> bool {
        let mut cur = self.staged_bytes.load(Relaxed);
        loop {
            let Some(next) = cur.checked_add(bytes) else { return false };
            if next > MAX_STAGED_BYTES { return false; }
            match self.staged_bytes.compare_exchange_weak(cur, next, Relaxed, Relaxed) {
                Ok(_) => return true,
                Err(actual) => cur = actual,
            }
        }
    }

    fn release_staged(&self, bytes: u64) {
        let mut cur = self.staged_bytes.load(Relaxed);
        while let Err(actual) = self.staged_bytes.compare_exchange_weak(cur, cur.saturating_sub(bytes), Relaxed, Relaxed) {
            cur = actual;
        }
    }

    pub fn attach_qr_window(&self, hwnd: isize) { self.qr_hwnd.store(hwnd, Relaxed); }

    pub fn pending_summary(&self) -> Option<PendingSummary> {
        let p = self.pending.lock().unwrap();
        if p.is_empty() { return None; }
        let total: u64 = p.iter().map(|x| x.size).sum();
        let headline = if p.len() == 1 { p[0].name.clone() } else { format!("{} (+{})", p[0].name, p.len() - 1) };
        Some(PendingSummary { count: p.len(), headline, total_size: format_bytes(total) })
    }

    pub fn accept_pending(&self) -> AcceptOutcome {
        let batch: Vec<PendingUpload> = {
            let mut p = self.pending.lock().unwrap();
            std::mem::take(&mut *p)
        };
        if batch.is_empty() { return AcceptOutcome::default(); }
        let mut saved = 0usize;
        let mut first_err: Option<String> = None;
        let mut retry_back = Vec::new();
        for up in batch {
            let dest = jobs::free_name(&self.save_dir, &up.name, false);
            match move_across_volumes(&up.staged_path, &dest) {
                Ok(()) => {
                    self.release_staged(up.size);
                    let final_name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(up.name);
                    let mut items = self.items.lock().unwrap();
                    let idx = items.len();
                    items.push(SharedFile {
                        index: idx, is_media: is_media(&final_name), size_text: up.size_text,
                        uploaded: true, rel_name: final_name.clone(), name: final_name,
                        full_path: dest, size: up.size,
                    });
                    self.set_receipt(up.id, UploadState::Saved);
                    saved += 1;
                }
                Err(e) => {
                    if first_err.is_none() { first_err = Some(e.to_string()); }
                    retry_back.push(up);
                }
            }
        }
        if !retry_back.is_empty() {
            let mut p = self.pending.lock().unwrap();
            retry_back.append(&mut *p);
            *p = retry_back;
        }
        if saved > 0 && self.owner_hwnd != 0 && owner_alive() && unsafe { IsWindow(self.owner_hwnd as HWND) != 0 } {
            unsafe { PostMessageW(self.owner_hwnd as HWND, WM_APP, 0, 0) };
        }
        AcceptOutcome { saved, error: first_err }
    }

    /// Offloads potentially large cross-volume saves to a background thread and posts `WM_QR_SAVE_DONE`.
    pub fn start_accept_async(self: &Arc<Self>) -> bool {
        if self.saving.swap(true, Relaxed) { return false; }
        let s = Arc::clone(self);
        let _ = std::thread::Builder::new().name("rx-lan-save".into()).spawn(move || {
            let outcome = s.accept_pending();
            *s.last_save.lock().unwrap() = Some(outcome);
            s.saving.store(false, Relaxed);
            s.post_qr(WM_QR_SAVE_DONE);
        });
        true
    }

    pub fn take_save_outcome(&self) -> Option<AcceptOutcome> {
        self.last_save.lock().unwrap().take()
    }

    pub fn reject_pending(&self) {
        let batch: Vec<PendingUpload> = {
            let mut p = self.pending.lock().unwrap();
            std::mem::take(&mut *p)
        };
        for up in batch {
            self.release_staged(up.size);
            let _ = fs::remove_file(&up.staged_path);
            self.set_receipt(up.id, UploadState::Rejected);
        }
    }

    pub fn shutdown(&self) {
        if self.stop.swap(true, Relaxed) { return; }
        let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], self.port)), Duration::from_millis(200));
        // Wait briefly for any active upload workers to close `.part` file handles before removing stage_dir
        let (lock, cv) = &self.active_uploads;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut guard = lock.lock().unwrap();
        while *guard > 0 {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() { break; }
            let (g, _) = cv.wait_timeout(guard, rem).unwrap();
            guard = g;
        }
        drop(guard);
        self.reject_pending();
        let _ = fs::remove_dir_all(&self.stage_dir);
    }
}

pub struct RunningShare {
    pub payload: SharePayload,
    pub session: Arc<ShareSession>,
}

/// Launches a LAN QR session on a background init thread and opens the QR popup.
pub fn launch(owner: HWND, paths: Vec<PathBuf>, save_dir: PathBuf) {
    let owner_raw = owner as isize;
    let _ = std::thread::Builder::new().name("rx-lan-share-init".into()).spawn(move || {
        match start(&paths, save_dir, owner_raw) {
            Ok(running) => share_qr::open(running.payload, running.session),
            Err(e) => {
                let msg = tf!("Не удалось запустить локальный QR-обмен: {}", "Couldn't start LAN QR: {}", ja: "LAN QR を開始できませんでした: {}", pt: "Não foi possível iniciar o QR LAN: {}", zh: "无法启动局域网互传：{}", es: "No se pudo iniciar QR LAN: {}", de: "LAN-QR konnte nicht gestartet werden: {}", fr: "Impossible de démarrer QR LAN : {}", tr: "LAN QR başlatılamadı: {}", tw: "無法啟動區域網路互傳：{}", ko: "LAN QR을 시작할 수 없습니다: {}", e);
                // Pass null owner from a background thread to avoid cross-thread modal input attachment
                warn(ptr::null_mut(), &msg);
            }
        }
    });
}

/// Starts a bidirectional LAN QR session; uploads stage in `%TEMP%` until confirmed on the PC.
pub fn start(paths: &[PathBuf], save_dir: PathBuf, owner_hwnd: isize) -> Result<RunningShare, String> {
    if !save_dir.is_dir() {
        return Err(t!("Целевая папка не найдена", "Target folder does not exist", ja: "保存先フォルダーが見つかりません", pt: "Pasta de destino não existe", zh: "目标文件夹不存在", es: "La carpeta de destino no existe", de: "Zielordner existiert nicht", fr: "Le dossier de destination n’existe pas", tr: "Hedef klasör bulunamadı", tw: "目標資料夾不存在", ko: "대상 폴더가 존재하지 않습니다").into());
    }
    let items = collect_files(paths);
    let save_dir_name = save_dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| save_dir.to_string_lossy().into_owned());

    let badge = label().to_string();
    let (title, summary) = if items.is_empty() {
        (save_dir_name, save_dir.to_string_lossy().into_owned())
    } else {
        let total: u64 = items.iter().map(|it| it.size).sum();
        let title = if items.len() == 1 { items[0].name.clone() } else { format!("{} (+{})", items[0].name, items.len() - 1) };
        let sz = if items.len() == 1 { format_bytes(total) } else { format!("{} · {}", items.len(), format_bytes(total)) };
        (title, sz)
    };

    let listener = TcpListener::bind(("0.0.0.0", 0)).map_err(|e| {
        tf!("Ошибка открытия порта: {}", "Failed to open port: {}", ja: "ポートを開けませんでした: {}", pt: "Falha ao abrir porta: {}", zh: "无法绑定端口：{}", es: "No se pudo abrir el puerto: {}", de: "Port konnte nicht geöffnet werden: {}", fr: "Impossible d’ouvrir le port : {}", tr: "Bağlantı noktası açılamadı: {}", tw: "無法開啟連接埠：{}", ko: "포트를 열 수 없습니다: {}", e)
    })?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = lan_net::random_token();
    let stage_dir = env::temp_dir().join(format!("winrust-lan-{}-{token}", std::process::id()));
    fs::create_dir_all(&stage_dir).map_err(|e| {
        tf!("Не удалось создать временную папку: {}", "Failed to create staging folder: {}", ja: "一時フォルダーを作成できませんでした: {}", pt: "Falha ao criar pasta temporária: {}", zh: "无法创建临时目录：{}", es: "No se pudo crear la carpeta temporal: {}", de: "Temporärer Ordner konnte nicht erstellt werden: {}", fr: "Impossible de créer le dossier temporaire : {}", tr: "Geçici klasör oluşturulamadı: {}", tw: "無法建立暫存資料夾：{}", ko: "임시 폴더를 만들 수 없습니다: {}", e)
    })?;

    let mut raw_nics = lan_net::discover_lan_nics();
    if raw_nics.is_empty() { raw_nics.push(lan_net::local_fallback_nic()); }
    let mut nics = Vec::with_capacity(raw_nics.len());
    for nic in raw_nics {
        let url = format!("http://{}:{port}/s/{token}", nic.ip);
        let (qr_size, qr_bits) = qr_code::encode(&url).ok_or_else(|| {
            t!("Не удалось создать QR-код", "Failed to generate QR code", ja: "QR コードを生成できませんでした", pt: "Falha ao gerar código QR", zh: "无法生成二维码", es: "No se pudo generar el código QR", de: "QR-Code konnte nicht erstellt werden", fr: "Impossible de générer le code QR", tr: "QR kodu oluşturulamadı", tw: "無法產生 QR 碼", ko: "QR 코드를 생성할 수 없습니다").to_string()
        })?;
        nics.push(NicEndpoint { label: nic.label, url, qr_size, qr_bits });
    }

    let session = Arc::new(ShareSession {
        token, title: title.clone(), summary: summary.clone(), save_dir, stage_dir,
        owner_hwnd, qr_hwnd: AtomicIsize::new(0), port,
        stop: AtomicBool::new(false), active_conns: AtomicUsize::new(0),
        staged_bytes: AtomicU64::new(0),
        active_uploads: (Mutex::new(0), Condvar::new()),
        items: Mutex::new(items), pending: Mutex::new(Vec::new()), receipts: Mutex::new(Vec::new()),
        last_save: Mutex::new(None), saving: AtomicBool::new(false),
    });
    let sess_bg = Arc::clone(&session);
    let _ = std::thread::Builder::new().name("rx-lan-share".into()).spawn(move || {
        for conn in listener.incoming() {
            if sess_bg.stop.load(Relaxed) { break; }
            let Ok(mut stream) = conn else { continue };
            if sess_bg.active_conns.fetch_add(1, Relaxed) >= MAX_CONNS {
                sess_bg.active_conns.fetch_sub(1, Relaxed);
                let _ = write_simple(&mut stream, "503 Service Unavailable", "text/plain", b"Busy", false);
                continue;
            }
            let s = Arc::clone(&sess_bg);
            std::thread::spawn(move || {
                handle_client(stream, &s);
                s.active_conns.fetch_sub(1, Relaxed);
            });
        }
    });

    Ok(RunningShare { payload: SharePayload { badge, title, summary, nics }, session })
}

// ---------- Helpers: Cross-Volume Move, File Collection, Sanitization ----------

fn move_across_volumes(src: &Path, dst: &Path) -> std::io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            if let Err(e) = fs::copy(src, dst) {
                let _ = fs::remove_file(dst);
                return Err(e);
            }
            let _ = fs::remove_file(src);
            Ok(())
        }
    }
}

fn is_media(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    // SVG is intentionally excluded so script-bearing SVGs are never previewed inline on this origin
    [".jpg", ".jpeg", ".png", ".gif", ".webp", ".mp4", ".mov", ".webm", ".mp3", ".wav", ".pdf", ".txt"]
        .iter().any(|ext| low.ends_with(ext))
}

fn format_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if b < 1024 { return format!("{b} B"); }
    let (mut v, mut i) = (b as f64, 0usize);
    while v >= 1024.0 && i + 1 < U.len() { v /= 1024.0; i += 1; }
    format!("{v:.2} {}", U[i])
}

fn collect_files(paths: &[PathBuf]) -> Vec<SharedFile> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<SharedFile>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut ents: Vec<_> = rd.flatten().collect();
        ents.sort_by_key(|e| e.file_name());
        for ent in ents {
            if out.len() >= MAX_FILES { break; }
            let full = ent.path();
            let name = ent.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if let Ok(md) = ent.metadata() {
                if md.is_dir() { walk(&full, &rel, out); }
                else if md.is_file() {
                    let size = md.len();
                    out.push(SharedFile { index: out.len(), is_media: is_media(&name), size_text: format_bytes(size), uploaded: false, name, rel_name: rel, full_path: full, size });
                }
            }
        }
    }
    let mut out = Vec::new();
    for p in paths {
        if out.len() >= MAX_FILES { break; }
        let Ok(md) = fs::metadata(p) else { continue };
        if md.is_file() {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
            let size = md.len();
            out.push(SharedFile { index: out.len(), is_media: is_media(&name), size_text: format_bytes(size), uploaded: false, rel_name: name.clone(), name, full_path: p.clone(), size });
        } else if md.is_dir() {
            let root = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            walk(p, &root, &mut out);
        }
    }
    out
}

pub fn percent_decode_utf8(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hx = |b: u8| match b { b'0'..=b'9' => Some(b - b'0'), b'a'..=b'f' => Some(b - b'a' + 10), b'A'..=b'F' => Some(b - b'A' + 10), _ => None };
            if let (Some(h), Some(l)) = (hx(bytes[i + 1]), hx(bytes[i + 2])) { out.push((h << 4) | l); i += 3; continue; }
        } else if bytes[i] == b'+' {
            out.push(b' '); i += 1; continue;
        }
        out.push(bytes[i]); i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    matches!(stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
        | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
        | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

pub fn sanitize_upload_name(raw: &str) -> Option<String> {
    let decoded = percent_decode_utf8(raw);
    let base = decoded.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = base.chars().filter(|&c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let cleaned = cleaned.trim_start().trim_end_matches(['.', ' ']);
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." { return None; }
    if is_windows_reserved_name(cleaned) { return Some(format!("_{cleaned}")); }
    Some(cleaned.to_string())
}

// ---------- Pure HTTP/1.1 Bidirectional Server ----------

fn read_headers(stream: &mut TcpStream) -> Option<(Vec<u8>, usize)> {
    let deadline = Instant::now() + HEADER_DEADLINE;
    let mut head_buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() { return None; }
        let _ = stream.set_read_timeout(Some(rem));
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => return None,
            Ok(n) => {
                head_buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = head_buf.windows(4).position(|w| w == b"\r\n\r\n") { return Some((head_buf, pos + 4)); }
                if head_buf.len() > 32768 { return None; }
            }
        }
    }
}

fn handle_client(mut stream: TcpStream, sess: &ShareSession) {
    let _ = stream.set_nodelay(true);
    let Some((head_buf, body_start)) = read_headers(&mut stream) else { return };
    let req_txt = String::from_utf8_lossy(&head_buf[..body_start]);
    let mut lines = req_txt.lines();
    let Some(first) = lines.next() else { return };
    let mut parts = first.split_whitespace();
    let (Some(method), Some(raw_target)) = (parts.next(), parts.next()) else { return };

    let (mut range_hdr, mut content_len, mut expect_100) = (None, None, false);
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            if k.eq_ignore_ascii_case("range") { range_hdr = Some(v.to_string()); }
            else if k.eq_ignore_ascii_case("content-length") { content_len = v.parse::<u64>().ok(); }
            else if k.eq_ignore_ascii_case("expect") && v.eq_ignore_ascii_case("100-continue") { expect_100 = true; }
        }
    }

    let (path, query) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let root = format!("/s/{}", sess.token);

    if (method == "PUT" || method == "POST") && path == format!("{root}/upload") {
        let raw_name = query.split('&').find_map(|kv| kv.strip_prefix("name=")).unwrap_or("upload.bin");
        let Some(clean_name) = sanitize_upload_name(raw_name) else {
            let _ = write_simple(&mut stream, "400 Bad Request", "application/json", br#"{"ok":false,"error":"bad name"}"#, false);
            return;
        };
        let Some(total_len) = content_len else {
            let _ = write_simple(&mut stream, "411 Length Required", "application/json", br#"{"ok":false,"error":"no length"}"#, false);
            return;
        };
        if total_len > MAX_UPLOAD_BYTES {
            let _ = write_simple(&mut stream, "413 Payload Too Large", "application/json", br#"{"ok":false,"error":"too large"}"#, false);
            return;
        }
        if sess.pending.lock().unwrap().len() >= MAX_PENDING {
            let _ = write_simple(&mut stream, "429 Too Many Requests", "application/json", br#"{"ok":false,"error":"queue full"}"#, false);
            return;
        }
        if !sess.try_reserve_staged(total_len) {
            let _ = write_simple(&mut stream, "507 Insufficient Storage", "application/json", br#"{"ok":false,"error":"staging quota full"}"#, false);
            return;
        }
        if expect_100 { let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n"); }
        handle_upload(&mut stream, sess, &clean_name, total_len, &head_buf[body_start..]);
        return;
    }

    if method != "GET" && method != "HEAD" {
        let _ = write_simple(&mut stream, "405 Method Not Allowed", "text/plain", b"Method Not Allowed", false);
        return;
    }
    let head_only = method == "HEAD";
    if path == root || path == format!("{root}/") {
        let html = render_page(sess);
        let _ = write_simple(&mut stream, "200 OK", "text/html; charset=utf-8", html.as_bytes(), head_only);
        return;
    }
    if path == format!("{root}/state") {
        let json = render_state_json(sess);
        let _ = write_simple(&mut stream, "200 OK", "application/json; charset=utf-8", json.as_bytes(), head_only);
        return;
    }
    if let Some(rest) = path.strip_prefix(&format!("{root}/file/")) {
        if let Ok(idx) = rest.parse::<usize>() {
            if let Some(item) = sess.items.lock().unwrap().get(idx).cloned() {
                let inline = query.split('&').any(|kv| kv == "inline=1");
                let _ = serve_file_range(&mut stream, &item, range_hdr.as_deref(), inline, head_only, &sess.stop);
                return;
            }
        }
    }
    let _ = write_simple(&mut stream, "404 Not Found", "text/plain", b"Not Found", head_only);
}

fn handle_upload(stream: &mut TcpStream, sess: &ShareSession, clean_name: &str, total_len: u64, initial_body: &[u8]) {
    let _worker = UploadWorkerGuard::enter(sess);
    let id = UPLOAD_SEQ.fetch_add(1, Relaxed);
    let staged_path = sess.stage_dir.join(format!("up-{id}.part"));
    let mut file = match File::create(&staged_path) {
        Ok(f) => f,
        Err(e) => {
            sess.release_staged(total_len);
            let msg = format!(r#"{{"ok":false,"error":"{}"}}"#, escape_json(&e.to_string()));
            let _ = write_simple(stream, "500 Internal Server Error", "application/json", msg.as_bytes(), false);
            return;
        }
    };
    let deadline = Instant::now() + UPLOAD_DEADLINE;
    let (mut written, mut failed) = (0u64, false);
    if !initial_body.is_empty() {
        let take = (initial_body.len() as u64).min(total_len) as usize;
        if file.write_all(&initial_body[..take]).is_err() { failed = true; } else { written += take as u64; }
    }
    let mut buf = vec![0u8; STREAM_BUF];
    while !failed && written < total_len && !sess.stop.load(Relaxed) {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() { failed = true; break; }
        let _ = stream.set_read_timeout(Some(rem.min(Duration::from_secs(30))));
        let want = ((total_len - written) as usize).min(buf.len());
        match stream.read(&mut buf[..want]) {
            Ok(0) | Err(_) => { failed = true; break; }
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() { failed = true; break; }
                written += n as u64;
            }
        }
    }
    let _ = file.flush();
    drop(file);

    if failed || written != total_len || sess.stop.load(Relaxed) {
        sess.release_staged(total_len);
        let _ = fs::remove_file(&staged_path);
        let _ = write_simple(stream, "408 Request Timeout", "application/json", br#"{"ok":false}"#, false);
        return;
    }

    let size_text = format_bytes(total_len);
    {
        let mut pend = sess.pending.lock().unwrap();
        if sess.stop.load(Relaxed) || pend.len() >= MAX_PENDING {
            drop(pend);
            sess.release_staged(total_len);
            let _ = fs::remove_file(&staged_path);
            let _ = write_simple(stream, "429 Too Many Requests", "application/json", br#"{"ok":false}"#, false);
            return;
        }
        pend.push(PendingUpload {
            id, name: clean_name.to_string(), size: total_len, size_text: size_text.clone(), staged_path,
        });
    }
    sess.receipts.lock().unwrap().push(UploadReceipt {
        id, name: clean_name.to_string(), size: size_text, state: UploadState::Pending,
    });
    sess.post_qr(WM_QR_PENDING);

    let resp = format!(r#"{{"ok":true,"id":{id},"state":"pending"}}"#);
    let _ = write_simple(stream, "200 OK", "application/json; charset=utf-8", resp.as_bytes(), false);
}

fn write_simple(stream: &mut TcpStream, status: &str, ct: &str, body: &[u8], head_only: bool) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    if !head_only { stream.write_all(body)?; }
    Ok(())
}

pub fn parse_range(hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 { return None; }
    let (s, e) = hdr.trim().strip_prefix("bytes=")?.split_once('-')?;
    let (s, e) = (s.trim(), e.trim());
    if !s.is_empty() {
        let start = s.parse::<u64>().ok()?;
        let end = if e.is_empty() { total - 1 } else { e.parse::<u64>().ok()?.min(total - 1) };
        (start <= end && start < total).then_some((start, end))
    } else if !e.is_empty() {
        let suf = e.parse::<u64>().ok()?;
        (suf > 0).then_some((total.saturating_sub(suf), total - 1))
    } else { None }
}

fn percent_encode_utf8(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { out.push(b as char); }
        else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}

fn guess_mime(name: &str) -> &'static str {
    match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg", "png" => "image/png", "gif" => "image/gif", "webp" => "image/webp",
        "mp4" => "video/mp4", "mov" => "video/quicktime", "webm" => "video/webm",
        "mp3" => "audio/mpeg", "wav" => "audio/wav", "pdf" => "application/pdf", "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn serve_file_range(stream: &mut TcpStream, item: &SharedFile, range_hdr: Option<&str>, inline: bool, head_only: bool, stop: &AtomicBool) -> std::io::Result<()> {
    let mut f = File::open(&item.full_path)?;
    let total = f.metadata()?.len();
    let (status, start, end) = match range_hdr {
        Some(h) => match parse_range(h, total) {
            Some((s, e)) => ("206 Partial Content", s, e),
            None => return stream.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n").as_bytes()),
        },
        None => ("200 OK", 0, total.saturating_sub(1)),
    };
    let len = if total == 0 { 0 } else { end - start + 1 };
    let allow_inline = inline && is_media(&item.name);
    let disp = if allow_inline { "inline" } else { "attachment" };
    let ct = if allow_inline { guess_mime(&item.name) } else { "application/octet-stream" };
    let mut hdr = format!(
        "HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Type: {ct}\r\nContent-Disposition: {disp}; filename*=UTF-8''{}\r\nContent-Length: {len}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; img-src 'self'; media-src 'self'; sandbox\r\nCache-Control: no-store\r\nConnection: close\r\n",
        percent_encode_utf8(&item.name)
    );
    if status.starts_with("206") { hdr.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n")); }
    hdr.push_str("\r\n");
    stream.write_all(hdr.as_bytes())?;
    if head_only || len == 0 { return Ok(()); }
    f.seek(SeekFrom::Start(start))?;
    let (mut rem, mut buf) = (len, vec![0u8; STREAM_BUF]);
    while rem > 0 && !stop.load(Relaxed) {
        let want = (rem as usize).min(buf.len());
        let n = f.read(&mut buf[..want])?;
        if n == 0 { break; }
        stream.write_all(&buf[..n])?;
        rem -= n as u64;
    }
    Ok(())
}

fn escape_html(s: &str) -> String {
    s.chars().fold(String::with_capacity(s.len()), |mut o, c| {
        match c { '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"), '\'' => o.push_str("&#39;"), _ => o.push(c) }
        o
    })
}

fn escape_json(s: &str) -> String {
    s.chars().fold(String::with_capacity(s.len()), |mut o, c| {
        match c { '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '<' => o.push_str("\\u003c"), '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"), c if c.is_control() => o.push(' '), c => o.push(c) }
        o
    })
}

fn render_state_json(sess: &ShareSession) -> String {
    let items = sess.items.lock().unwrap();
    let recs = sess.receipts.lock().unwrap();
    let mut out = String::from(r#"{"files":["#);
    for (i, it) in items.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!(r#"{{"index":{},"name":"{}","rel":"{}","size":"{}","media":{},"up":{}}}"#, it.index, escape_json(&it.name), escape_json(&it.rel_name), escape_json(&it.size_text), it.is_media, it.uploaded));
    }
    out.push_str(r#"],"receipts":["#);
    for (i, r) in recs.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!(r#"{{"id":{},"name":"{}","size":"{}","state":"{}"}}"#, r.id, escape_json(&r.name), escape_json(&r.size), r.state.as_str()));
    }
    out.push_str("]}");
    out
}

fn render_page(sess: &ShareSession) -> String {
    let t_upload = t!("Отправить", "Upload", ja: "アップロード", pt: "Enviar", zh: "上传", es: "Subir", de: "Hochladen", fr: "Envoyer", tr: "Yükle", tw: "上傳", ko: "업로드");
    let t_drop = t!("Выбрать или перетащить файлы", "Choose or drop files", ja: "ファイルを選択またはドロップ", pt: "Escolher ou arrastar arquivos", zh: "选择或拖拽文件", es: "Elegir o soltar archivos", de: "Dateien wählen oder ablegen", fr: "Choisir ou déposer des fichiers", tr: "Dosya seç veya bırak", tw: "選擇或拖曳檔案", ko: "파일 선택 또는 드래그");
    let t_files = t!("Файлы", "Files", ja: "ファイル", pt: "Arquivos", zh: "文件", es: "Archivos", de: "Dateien", fr: "Fichiers", tr: "Dosyalar", tw: "檔案", ko: "파일");
    let t_dl_all = t!("Скачать все", "Download all", ja: "すべて保存", pt: "Baixar tudo", zh: "全部下载", es: "Descargar todo", de: "Alle laden", fr: "Tout télécharger", tr: "Tümünü indir", tw: "全部下載", ko: "모두 다운로드");
    let t_dl = t!("Скачать", "Download", ja: "保存", pt: "Baixar", zh: "下载", es: "Descargar", de: "Laden", fr: "Télécharger", tr: "İndir", tw: "下載", ko: "다운로드");
    let t_pre = t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "预览", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "預覽", ko: "열기");
    let t_empty = t!("Нет файлов", "No files", ja: "ファイルなし", pt: "Sem arquivos", zh: "暂无文件", es: "Sin archivos", de: "Keine Dateien", fr: "Aucun fichier", tr: "Dosya yok", tw: "尚無檔案", ko: "파일 없음");
    let t_wait = t!("Ожидание", "Pending", ja: "確認待ち", pt: "Pendente", zh: "待确认", es: "Pendiente", de: "Ausstehend", fr: "En attente", tr: "Bekliyor", tw: "待確認", ko: "대기 중");
    let t_saved = t!("Сохранено", "Saved", ja: "保存済み", pt: "Salvo", zh: "已保存", es: "Guardado", de: "Gespeichert", fr: "Enregistré", tr: "Kaydedildi", tw: "已儲存", ko: "저장됨");
    let t_rej = t!("Отклонено", "Rejected", ja: "拒否", pt: "Recusado", zh: "已拒绝", es: "Rechazado", de: "Abgelehnt", fr: "Refusé", tr: "Reddedildi", tw: "已拒絕", ko: "거절됨");
    let t_err = t!("Ошибка", "Error", ja: "エラー", pt: "Erro", zh: "错误", es: "Error", de: "Fehler", fr: "Erreur", tr: "Hata", tw: "錯誤", ko: "오류");

    let (title, summary, init_json) = (escape_html(&sess.title), escape_html(&sess.summary), render_state_json(sess));
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title} - WinRust</title><style>
:root{{color-scheme:dark light;--bg:#0f1115;--card:#181b22;--c2:#1f232d;--ln:#2a2f3a;--fg:#f3f5f8;--mu:#9aa3b2;--ac:#0a84ff;--ok:#28af60;--wn:#e09f24;--er:#e84057}}
@media(prefers-color-scheme:light){{:root{{--bg:#f4f6fa;--card:#fff;--c2:#f7f9fc;--ln:#e3e7ef;--fg:#181c24;--mu:#5e6778}}}}
*{{box-sizing:border-box}}body{{margin:0;min-height:100vh;font-family:system-ui,-apple-system,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;background:var(--bg);color:var(--fg);display:flex;align-items:center;justify-content:center;padding:16px}}
.card{{width:100%;max-width:540px;background:var(--card);border:1px solid var(--ln);border-radius:20px;padding:22px;box-shadow:0 16px 40px rgba(0,0,0,.28)}}
h1{{margin:0 0 4px;font-size:18px;word-break:break-all}}.sub{{color:var(--mu);font-size:13px;margin-bottom:14px;word-break:break-all}}
.sec{{margin-top:16px}}.sh{{display:flex;align-items:center;justify-content:space-between;margin-bottom:10px;font-size:13px;font-weight:600;color:var(--mu)}}
.drop{{border:1.5px dashed var(--ln);background:var(--c2);border-radius:14px;padding:18px 14px;text-align:center;cursor:pointer}}
.drop.over{{border-color:var(--ac);background:rgba(10,132,255,.1)}}.dt{{font-size:14px;font-weight:600}}
.q{{display:flex;flex-direction:column;gap:8px;margin-top:10px}}.qr{{padding:10px 12px;border-radius:12px;background:var(--c2);border:1px solid var(--ln);font-size:13px}}
.qt{{display:flex;justify-content:space-between;gap:8px;margin-bottom:6px}}.qn{{font-weight:600;word-break:break-all}}.qs{{color:var(--mu);white-space:nowrap}}
.bar{{height:6px;background:rgba(128,128,128,.2);border-radius:999px;overflow:hidden}}.fl{{height:100%;width:0%;background:var(--ac);transition:width .12s}}
.fl.ok{{background:var(--ok)}}.fl.wn{{background:var(--wn)}}.fl.er{{background:var(--er)}}
.list{{display:flex;flex-direction:column;gap:9px;max-height:46vh;overflow:auto}}
.row{{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:11px 13px;border:1px solid var(--ln);border-radius:12px}}
.meta{{min-width:0;flex:1}}.name{{font-size:14px;font-weight:600;word-break:break-all}}.size{{font-size:12px;color:var(--mu);margin-top:2px}}
.ops{{display:flex;gap:7px;flex-shrink:0}}.btn{{display:inline-flex;align-items:center;padding:7px 13px;border-radius:10px;font-size:13px;font-weight:600;text-decoration:none;border:1px solid transparent;cursor:pointer}}
.btn.p{{background:var(--ac);color:#fff}}.btn.g{{background:transparent;color:var(--fg);border-color:var(--ln)}}
.em{{text-align:center;color:var(--mu);font-size:13px;padding:12px 0}}</style></head><body><main class="card">
<h1>{title}</h1><div class="sub">{summary}</div>
<section class="sec"><div class="sh"><span>{}</span></div>
<div class="drop" id="drop"><div class="dt">{}</div><input id="pick" type="file" multiple hidden></div><div class="q" id="q"></div></section>
<section class="sec"><div class="sh"><span>{}</span><button class="btn g" id="all" type="button" style="display:none;padding:4px 10px;font-size:12px">{}</button></div><div class="list" id="list"></div></section>
</main><script>
const BASE="/s/{}",L={{dl:"{}",pre:"{}",em:"{}",wait:"{}",ok:"{}",rej:"{}",err:"{}"}};
const drop=document.getElementById('drop'),pick=document.getElementById('pick'),qEl=document.getElementById('q'),listEl=document.getElementById('list'),dlAll=document.getElementById('all');
const esc=s=>String(s).replace(/[&<>"']/g,c=>({{'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}}[c]));
const fmtB=b=>{{if(b<1024)return b+' B';const u=['B','KB','MB','GB'];let i=0;while(b>=1024&&i<3){{b/=1024;i++;}}return b.toFixed(1)+' '+u[i];}};
const jobs=new Map();
function applyState(st){{
  const items=st.files||[];dlAll.style.display=items.length>1?'inline-flex':'none';
  listEl.innerHTML=items.length?items.map(it=>{{const dl=BASE+'/file/'+it.index,pre=it.media?`<a class="btn g" href="${{dl}}?inline=1" target="_blank" rel="noopener">${{L.pre}}</a>`:'';return `<div class="row"><div class="meta"><div class="name">${{esc(it.rel)}}</div><div class="size">${{esc(it.size)}}</div></div><div class="ops">${{pre}}<a class="btn p" href="${{dl}}" download="${{esc(it.name)}}">${{L.dl}}</a></div></div>`;}}).join(''):`<div class="em">${{L.em}}</div>`;
  let hasPend=false;
  for(const r of(st.receipts||[])){{
    if(r.state==='pending')hasPend=true;
    const j=jobs.get(r.id);if(!j)continue;
    if(r.state==='saved'){{j.fl.className='fl ok';j.st.textContent=L.ok;}}
    else if(r.state==='rejected'){{j.fl.className='fl er';j.st.textContent=L.rej;}}
  }}
  return hasPend;
}}
let poll=null;
function ensurePoll(){{if(poll)return;poll=setInterval(async()=>{{try{{const r=await fetch(BASE+'/state',{{cache:'no-store'}});if(r.ok&&!applyState(await r.json())){{clearInterval(poll);poll=null;}}}}catch{{}}}},1200);}}
applyState({init_json});
dlAll.onclick=()=>document.querySelectorAll('#list a[download]').forEach((a,i)=>setTimeout(()=>a.click(),i*350));
const pending=[];let busy=false;
function enqueue(files){{for(const f of files){{const row=document.createElement('div');row.className='qr';row.innerHTML=`<div class="qt"><span class="qn">${{esc(f.name)}}</span><span class="qs">${{fmtB(f.size)}}</span></div><div class="bar"><div class="fl"></div></div>`;qEl.prepend(row);pending.push({{file:f,st:row.querySelector('.qs'),fl:row.querySelector('.fl')}});}}if(!busy)drain();}}
async function drain(){{busy=true;while(pending.length)await upOne(pending.shift());busy=false;}}
function upOne(j){{return new Promise(res=>{{const x=new XMLHttpRequest(),t0=Date.now();x.open('PUT',BASE+'/upload?name='+encodeURIComponent(j.file.name),true);x.upload.onprogress=e=>{{if(e.lengthComputable&&e.total>0){{const p=Math.min(100,Math.round(e.loaded*100/e.total)),sec=Math.max(.1,(Date.now()-t0)/1000);j.fl.style.width=p+'%';j.st.textContent=p+'% · '+fmtB(e.loaded/sec)+'/s';}}}};x.onload=()=>{{try{{const d=JSON.parse(x.responseText);if(x.status===200&&d.ok){{j.fl.style.width='100%';j.fl.className='fl wn';j.st.textContent=L.wait;jobs.set(d.id,j);ensurePoll();return res();}}}}catch{{}}j.fl.className='fl er';j.st.textContent=L.err+' ('+x.status+')';res();}};x.onerror=()=>{{j.fl.className='fl er';j.st.textContent=L.err;res();}};x.send(j.file);}});}}
drop.onclick=()=>pick.click();pick.onchange=()=>{{if(pick.files.length)enqueue(pick.files);pick.value='';}};
drop.ondragover=e=>{{e.preventDefault();drop.classList.add('over');}};drop.ondragleave=()=>drop.classList.remove('over');
drop.ondrop=e=>{{e.preventDefault();drop.classList.remove('over');if(e.dataTransfer.files.length)enqueue(e.dataTransfer.files);}};
</script></body></html>"#,
        escape_html(t_upload), escape_html(t_drop), escape_html(t_files), escape_html(t_dl_all),
        sess.token, escape_json(t_dl), escape_json(t_pre), escape_json(t_empty), escape_json(t_wait), escape_json(t_saved), escape_json(t_rej), escape_json(t_err),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_upload_filenames_trailing_dots_spaces_and_reserved_names() {
        assert_eq!(sanitize_upload_name("../../evil.txt").as_deref(), Some("evil.txt"));
        assert_eq!(sanitize_upload_name("%E6%B5%8B%E8%AF%95%201.pdf").as_deref(), Some("测试 1.pdf"));
        assert_eq!(sanitize_upload_name("foo . ").as_deref(), Some("foo"));
        assert_eq!(sanitize_upload_name(".. ."), None);
        assert_eq!(sanitize_upload_name("CON.txt").as_deref(), Some("_CON.txt"));
        assert_eq!(sanitize_upload_name("nul  .").as_deref(), Some("_nul"));
        assert_eq!(sanitize_upload_name(".."), None);
        assert_eq!(sanitize_upload_name("   "), None);
        assert_eq!(escape_json("</script>\"'"), "\\u003c/script>\\\"'");
    }

    #[test]
    fn parses_http_byte_ranges_and_rejects_invalid() {
        assert_eq!(parse_range("bytes=0-15", 100), Some((0, 15)));
        assert_eq!(parse_range("bytes=50-", 100), Some((50, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=50-200", 100), Some((50, 99)));
        assert_eq!(parse_range("bytes=100-110", 100), None);
        assert_eq!(parse_range("bytes=20-10", 100), None);
    }

    #[test]
    fn upload_stages_until_pc_accepts_or_rejects_and_enforces_svg_and_size_limits() {
        let dir = env::temp_dir().join(format!("rx-lan-confirm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let seed = dir.join("seed.bin");
        let svg = dir.join("xss.svg");
        fs::write(&seed, b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ").unwrap();
        fs::write(&svg, b"<svg><script>alert(1)</script></svg>").unwrap();

        let running = start(&[seed, svg], dir.clone(), 0).unwrap();
        let url = &running.payload.nics[0].url;
        let host_port = url.strip_prefix("http://").unwrap().split('/').next().unwrap();
        let port: u16 = host_port.rsplit(':').next().unwrap().parse().unwrap();
        let path = &url[url.find("/s/").unwrap()..];
        let stage_dir = running.session.stage_dir.clone();

        // 1. Range download + nosniff
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path}/file/0 HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=10-19\r\nConnection: close\r\n\r\n").unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(resp.contains("X-Content-Type-Options: nosniff"));
        assert!(resp.ends_with("ABCDEFGHIJ"));

        // 2. SVG with ?inline=1 must still be forced attachment + sandbox CSP
        let mut s_svg = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s_svg, "GET {path}/file/1?inline=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
        let mut svg_resp = String::new();
        s_svg.read_to_string(&mut svg_resp).unwrap();
        assert!(svg_resp.contains("Content-Disposition: attachment"));
        assert!(svg_resp.contains("Content-Type: application/octet-stream"));
        assert!(svg_resp.contains("Content-Security-Policy:"));

        // 3. Oversized Content-Length rejected with 413
        let mut s_big = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s_big, "PUT {path}/upload?name=huge.bin HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", MAX_UPLOAD_BYTES + 1).unwrap();
        let mut big_resp = String::new();
        s_big.read_to_string(&mut big_resp).unwrap();
        assert!(big_resp.starts_with("HTTP/1.1 413 Payload Too Large"));

        // 4. Upload stages in %TEMP%, NOT in target folder; Reject cleans it up
        let mut u = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(u, "PUT {path}/upload?name=rejected.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 4\r\nConnection: close\r\n\r\nNOPE").unwrap();
        let mut up_resp = String::new();
        u.read_to_string(&mut up_resp).unwrap();
        assert!(up_resp.contains(r#""state":"pending""#));
        assert!(!dir.join("rejected.txt").exists());
        assert_eq!(running.session.pending_summary().unwrap().count, 1);

        running.session.reject_pending();
        assert!(running.session.pending_summary().is_none());
        assert!(!dir.join("rejected.txt").exists());
        assert_eq!(running.session.staged_bytes.load(Relaxed), 0);

        // 5. Second upload moves into target folder only after PC Save
        let body = b"hello from phone";
        let mut u2 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(u2, "PUT {path}/upload?name=%E6%89%8B%E6%9C%BA.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
        u2.write_all(body).unwrap();
        let mut up_resp2 = String::new();
        u2.read_to_string(&mut up_resp2).unwrap();
        assert!(up_resp2.contains(r#""ok":true"#));
        assert!(!dir.join("手机.txt").exists());

        let outcome = running.session.accept_pending();
        assert_eq!(outcome.saved, 1);
        assert!(outcome.error.is_none());
        assert_eq!(fs::read(dir.join("手机.txt")).unwrap(), body);
        assert_eq!(running.session.staged_bytes.load(Relaxed), 0);

        running.session.shutdown();
        assert!(!stage_dir.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
