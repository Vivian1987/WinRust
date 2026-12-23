// NTFS MFT reader shared by rs-du (console) and wiztree (GUI), with a directory-walk fallback for ReFS and other file systems.
use std::{collections::HashMap, mem::size_of, ptr, sync::{Condvar, Mutex, atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering}}, thread};
use crate::{mft_runs, t, tf};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{IO::DeviceIoControl, Ioctl::*}};

pub const MASK: u64 = 0xFFFF_FFFF_FFFF;
pub const ROOT: u32 = 5;
// Windows extended paths are at most 32767 UTF-16 units; the shortest component plus a separator is two units, so
// 32768 parents cover every representable path and still break parent cycles in damaged metadata.
const MAX_CHAIN: usize = 32768;
const EXT_PATH_MAX: usize = 32768; // 32767 UTF-16 path units plus the terminating NUL

pub struct Rec { pub parent: u32, pub name: String, pub dir: bool, pub alloc: u64, pub logical: u64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IssueKind { Open, List, PathTooLong, InvalidEntry, WorkerStart, DeviceQuery }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanIssue { pub path: String, pub kind: IssueKind, pub code: u32 }

impl ScanIssue {
    pub fn message(&self) -> String {
        match self.kind {
            IssueKind::Open => tf!("не удалось открыть {0} (код {1}); пропущено", "Could not open {0} (error {1}); skipped", ja: "{0} を開けませんでした (エラー {1})。スキップしました", pt: "Não foi possível abrir {0} (erro {1}); ignorado", zh: "无法打开 {0}（错误 {1}）；已跳过", cs: "Nepodařilo se otevřít {0} (chyba {1}); přeskočeno", es: "No se pudo abrir {0} (error {1}); omitido", de: "{0} konnte nicht geöffnet werden (Fehler {1}); übersprungen", fr: "Impossible d’ouvrir {0} (erreur {1}) ; ignoré", tr: "{0} açılamadı (hata {1}); atlandı", tw: "無法開啟 {0}（錯誤 {1}）；已略過", ko: "{0}을(를) 열 수 없습니다(오류 {1}). 건너뜁니다", uk: "не вдалося відкрити {0} (код {1}); пропущено", self.path, self.code),
            IssueKind::List => tf!("не удалось прочитать {0} (код {1}); пропущено", "Could not list {0} (error {1}); skipped", ja: "{0} を列挙できませんでした (エラー {1})。スキップしました", pt: "Não foi possível listar {0} (erro {1}); ignorado", zh: "无法列出 {0}（错误 {1}）；已跳过", cs: "Nepodařilo se vypsat {0} (chyba {1}); přeskočeno", es: "No se pudo listar {0} (error {1}); omitido", de: "{0} konnte nicht aufgelistet werden (Fehler {1}); übersprungen", fr: "Impossible de lister {0} (erreur {1}) ; ignoré", tr: "{0} listelenemedi (hata {1}); atlandı", tw: "無法列出 {0}（錯誤 {1}）；已略過", ko: "{0}의 내용을 나열할 수 없습니다(오류 {1}). 건너뜁니다", uk: "не вдалося прочитати {0} (код {1}); пропущено", self.path, self.code),
            IssueKind::PathTooLong => tf!("слишком длинный путь для обхода: {0} (код {1})", "Path too long to scan: {0} (error {1})", ja: "パスが長すぎるため走査できません: {0} (エラー {1})", pt: "Caminho muito longo para examinar: {0} (erro {1})", zh: "路径过长，无法扫描：{0}（错误 {1}）", cs: "Cesta je pro prohledávání příliš dlouhá: {0} (chyba {1})", es: "Ruta demasiado larga para analizar: {0} (error {1})", de: "Pfad zu lang zum Durchsuchen: {0} (Fehler {1})", fr: "Chemin trop long pour l’analyse : {0} (erreur {1})", tr: "Taranamayacak kadar uzun yol: {0} (hata {1})", tw: "路徑過長，無法掃描：{0}（錯誤 {1}）", ko: "스캔하기에 경로가 너무 깁니다: {0} (오류 {1})", uk: "занадто довгий шлях для обходу: {0} (код {1})", self.path, self.code),
            IssueKind::InvalidEntry => tf!("некорректная запись каталога в {0} (код {1}); остальные записи пропущены", "Invalid directory entry in {0} (error {1}); remaining entries skipped", ja: "{0} に不正なディレクトリ項目があります (エラー {1})。残りをスキップしました", pt: "Entrada de diretório inválida em {0} (erro {1}); restantes ignoradas", zh: "{0} 中存在无效的目录项（错误 {1}）；其余条目已跳过", cs: "Neplatná položka adresáře v {0} (chyba {1}); zbývající položky přeskočeny", es: "Entrada de directorio no válida en {0} (error {1}); se omitieron las restantes", de: "Ungültiger Verzeichniseintrag in {0} (Fehler {1}); restliche Einträge übersprungen", fr: "Entrée de répertoire non valide dans {0} (erreur {1}) ; les suivantes sont ignorées", tr: "{0} içinde geçersiz dizin girdisi (hata {1}); kalanlar atlandı", tw: "{0} 中有無效的目錄項目（錯誤 {1}）；其餘項目已略過", ko: "{0}에 잘못된 디렉터리 항목이 있습니다(오류 {1}). 나머지 항목은 건너뜁니다", uk: "некоректний запис каталогу в {0} (код {1}); решту записів пропущено", self.path, self.code),
            IssueKind::WorkerStart => tf!("не удалось запустить поток сканирования (код {0}); продолжаем с меньшим числом потоков", "Could not start scan worker (error {0}); continuing with fewer workers", ja: "スキャン ワーカーを開始できませんでした (エラー {0})。少ないワーカーで続行します", pt: "Não foi possível iniciar um worker de verificação (erro {0}); continuando com menos workers", zh: "无法启动扫描工作线程（错误 {0}）；将继续使用更少的工作线程", cs: "Nepodařilo se spustit pracovní vlákno skenování (chyba {0}); pokračuje se s menším počtem", es: "No se pudo iniciar un trabajador de análisis (error {0}); se continúa con menos trabajadores", de: "Scan-Worker konnte nicht gestartet werden (Fehler {0}); es geht mit weniger Workern weiter", fr: "Impossible de démarrer un worker d’analyse (erreur {0}) ; poursuite avec moins de workers", tr: "Tarama işçisi başlatılamadı (hata {0}); daha az işçiyle devam ediliyor", tw: "無法啟動掃描工作執行緒（錯誤 {0}）；將以較少執行緒繼續", ko: "스캔 작업 스레드를 시작할 수 없습니다(오류 {0}). 더 적은 작업 스레드로 계속합니다", uk: "не вдалося запустити потік сканування (код {0}); продовжуємо з меншою кількістю потоків", self.code),
            IssueKind::DeviceQuery => tf!("не удалось определить характеристики носителя {0} (код {1}); используется число потоков по умолчанию", "Could not query the drive properties for {0} (error {1}); using the default worker count", ja: "{0} のドライブ特性を取得できませんでした (エラー {1})。既定のワーカー数を使用します", pt: "Não foi possível consultar as propriedades da unidade {0} (erro {1}); usando a contagem de workers padrão", zh: "无法查询驱动器 {0} 的属性（错误 {1}）；将使用默认工作线程数", cs: "Nepodařilo se zjistit vlastnosti zařízení {0} (chyba {1}); použije se výchozí počet pracovních vláken", es: "No se pudieron consultar las propiedades de la unidad {0} (error {1}); se usará el número de trabajadores predeterminado", de: "Die Laufwerkseigenschaften für {0} konnten nicht abgefragt werden (Fehler {1}); es wird die Standard-Workeranzahl verwendet", fr: "Impossible d’interroger les propriétés du lecteur {0} (erreur {1}) ; le nombre de workers par défaut est utilisé", tr: "{0} sürücüsünün özellikleri sorgulanamadı (hata {1}); varsayılan işçi sayısı kullanılıyor", tw: "無法查詢磁碟機 {0} 的屬性（錯誤 {1}）；將使用預設工作執行緒數", ko: "{0} 드라이브 속성을 조회할 수 없습니다(오류 {1}). 기본 작업 스레드 수를 사용합니다", uk: "не вдалося визначити характеристики носія {0} (код {1}); використовується кількість потоків за замовчуванням", self.path, self.code),
        }
    }
}

pub struct ScanResult { pub recs: HashMap<u32, Rec>, pub issues: Vec<ScanIssue> }

fn fits_extended_path(path: &[u16]) -> bool {
    path.len() <= EXT_PATH_MAX
}

fn path_string(path: &[u16]) -> String {
    let full = String::from_utf16_lossy(path.strip_suffix(&[0]).unwrap_or(path));
    let s = full.strip_prefix("\\\\?\\").unwrap_or(&full).to_string();
    if s.chars().count() > 1024 {
        let cut: String = s.chars().take(1024).collect();
        format!("{cut}...")
    } else {
        s
    }
}

pub fn rd(b: &[u8], o: usize, n: usize) -> Option<u64> {
    let s = b.get(o..o.checked_add(n)?)?;
    Some(s.iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64))
}

/// Checks the "FILE" magic and undoes the update-sequence fixups. None for garbage or torn records.
pub fn fixup(b: &mut [u8]) -> Option<()> {
    if b.get(..4)? != b"FILE" { return None; }
    let (uo, uc) = (rd(b, 4, 2)? as usize, rd(b, 6, 2)? as usize);
    let seq = [*b.get(uo)?, *b.get(uo + 1)?];
    for i in 1..uc {
        let end = i * 512 - 2;
        if end + 2 > b.len() { break; }
        if b[end..end + 2] != seq { return None; } // torn record
        let (x, y) = (*b.get(uo + 2 * i)?, *b.get(uo + 2 * i + 1)?);
        b[end] = x;
        b[end + 1] = y;
    }
    Some(())
}

/// Data runs (lcn, clusters) of the first unnamed non-resident $DATA of a fixed-up record. Sparse runs have lcn 0.
pub fn data_runs(b: &[u8]) -> Option<Vec<(u64, u64)>> {
    let mut o = rd(b, 0x14, 2)? as usize;
    let attr_end = loop {
        let ty = rd(b, o, 4)?;
        if ty == 0xFFFF_FFFF { return None; }
        let len = rd(b, o.checked_add(4)?, 4)? as usize;
        let end = o.checked_add(len)?;
        if len == 0 || end > b.len() { return None; }
        if ty == 0x80 && end >= o.checked_add(10)? && rd(b, o.checked_add(8)?, 1)? != 0 && rd(b, o.checked_add(9)?, 1)? == 0 { break end; }
        o = end;
    };
    if o.checked_add(0x22)? > attr_end { return None; }
    let p = o.checked_add(rd(b, o.checked_add(0x20)?, 2)? as usize)?;
    if p >= attr_end { return None; }
    mft_runs::decode(b.get(p..attr_end)?)
}

/// Parses one raw MFT record into (base record ref, what it holds). Extension records (base != 0) carry attributes
/// that did not fit in their base record (often $FILE_NAME or more $DATA); `merge` joins them. None for unused/garbage.
pub fn parse(b: &mut [u8]) -> Option<(u64, Rec)> {
    fixup(b)?;
    let flags = rd(b, 0x16, 2)?;
    let base = rd(b, 0x20, 8)? & MASK;
    if flags & 1 == 0 { return None; }
    let used = (rd(b, 0x18, 4)? as usize).min(b.len());
    let mut o = rd(b, 0x14, 2)? as usize;
    let (mut name, mut parent, mut ns) = (None::<String>, 0u32, 2u64);
    let (mut alloc, mut logical) = (0u64, 0u64);
    while o + 8 <= used {
        let ty = rd(b, o, 4)?;
        let len = rd(b, o + 4, 4)? as usize;
        let attr_end = o.checked_add(len)?;
        if ty == 0xFFFF_FFFF || len == 0 || attr_end > used { break; }
        let nonres = rd(b, o + 8, 1)? != 0;
        if ty == 0x30 && !nonres {
            if let (Some(co), Some(cl)) = (rd(b, o + 0x14, 2), rd(b, o + 0x10, 4)) {
                if let (Some(c), Some(val_end)) = (o.checked_add(co as usize), o.checked_add(co as usize).and_then(|c| c.checked_add(cl as usize))) {
                    let bound = val_end.min(attr_end);
                    if c.checked_add(0x42).is_some_and(|hdr_end| hdr_end <= bound) {
                        let n = rd(b, c + 0x41, 1)?;
                        let nl = rd(b, c + 0x40, 1)? as usize;
                        if (name.is_none() || (ns == 2 && n != 2)) && c.checked_add(0x42 + 2 * nl).is_some_and(|end| end <= bound) { // prefer a non-DOS name
                            let u16s: Vec<u16> = (0..nl).map(|i| rd(b, c + 0x42 + 2 * i, 2).unwrap_or(0) as u16).collect();
                            name = Some(String::from_utf16_lossy(&u16s));
                            parent = (rd(b, c, 8)? & MASK) as u32;
                            ns = n;
                        }
                    }
                }
            }
        } else if ty == 0x80 {
            if !nonres { logical += rd(b, o + 0x10, 4)?; }
            else if rd(b, o + 0x10, 8)? == 0 { alloc += rd(b, o + 0x28, 8)?; logical += rd(b, o + 0x30, 8)?; }
        }
        o += len;
    }
    Some((base, Rec { parent, name: name.unwrap_or_default(), dir: flags & 2 != 0, alloc, logical }))
}

pub fn merge(recs: &mut HashMap<u32, Rec>, id: u32, r: Rec) {
    match recs.entry(id) {
        std::collections::hash_map::Entry::Vacant(v) => { v.insert(r); }
        std::collections::hash_map::Entry::Occupied(o) => {
            let e = o.into_mut();
            if e.name.is_empty() { e.name = r.name; e.parent = r.parent; }
            e.dir |= r.dir;
            e.alloc = e.alloc.saturating_add(r.alloc);
            e.logical = e.logical.saturating_add(r.logical);
        }
    }
}

/// Closes the volume handle however `scan` returns: every error path must release it.
struct Volume(HANDLE);

impl Drop for Volume {
    fn drop(&mut self) { unsafe { CloseHandle(self.0) }; }
}

fn is_ntfs(drive: char) -> Option<bool> {
    let root: Vec<u16> = format!("{drive}:\\").encode_utf16().chain([0]).collect();
    let mut fs = [0u16; 32];
    let ok = unsafe { GetVolumeInformationW(root.as_ptr(), ptr::null_mut(), 0, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), fs.as_mut_ptr(), fs.len() as u32) };
    if ok == 0 { return None; }
    let len = fs.iter().position(|&c| c == 0).unwrap_or(fs.len());
    Some(String::from_utf16_lossy(&fs[..len]).eq_ignore_ascii_case("NTFS"))
}

// 64 KiB is 16 pages: enough for ordinary directories to come back in one call, yet small enough to stay in L2 with the
// parsed records (256 KiB+ loses time in copies and cache pressure). Every worker owns one buffer, so memory is N * 64 KiB.
// Measurements (4 TB ReFS NVMe, ~390k entries, release) confirmed 64 KiB was fastest at 8 threads.
const WALK_BUF: usize = 64 << 10;
const WALK_ID_BLOCK: u32 = 4096;

/// Asks Windows whether the volume's device reports a seek penalty (spinning disk).
fn drive_seeks(drive: char) -> Result<bool, u32> {
    let path: Vec<u16> = format!("\\\\.\\{drive}:").encode_utf16().chain([0]).collect();
    let h = unsafe { CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut()) };
    if h == INVALID_HANDLE_VALUE { return Err(unsafe { GetLastError() }); }
    let h = Volume(h);
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
    let mut out: DEVICE_SEEK_PENALTY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let ok = unsafe { DeviceIoControl(h.0, IOCTL_STORAGE_QUERY_PROPERTY, &query as *const _ as _, size_of::<STORAGE_PROPERTY_QUERY>() as u32, &mut out as *mut _ as _, size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 { return Err(unsafe { GetLastError() }); }
    if (n as usize) < size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() { return Err(ERROR_INVALID_DATA); }
    Ok(out.IncursSeekPenalty)
}

// Directory enumeration is synchronous kernel I/O plus light user-mode parsing: one worker per logical CPU overlaps
// the waits, while the cap leaves cores for the window and flattens out on larger machines. A seek-penalty disk has
// one physical head; concurrent directory walks interleave reads and add seeks, so keep a single worker there.
// Unsupported property queries (ERROR_INVALID_FUNCTION / ERROR_NOT_SUPPORTED) use a conservative two-worker default
// without a warning; other query failures (for example ERROR_GEN_FAILURE on some virtual disks) are reported.
fn walk_threads(available: usize, seeks: Option<bool>) -> usize {
    match seeks {
        Some(true) => 1,
        Some(false) => available.clamp(1, 8),
        None => available.clamp(1, 2),
    }
}

fn device_query_warning(drive: char, code: u32) -> Option<ScanIssue> {
    if code == ERROR_INVALID_FUNCTION || code == ERROR_NOT_SUPPORTED { return None; }
    Some(ScanIssue { path: format!("{drive}:\\"), kind: IssueKind::DeviceQuery, code })
}

fn scan_threads(drive: char) -> (usize, Option<ScanIssue>) {
    let available = thread::available_parallelism().map_or(4, |n| n.get());
    match drive_seeks(drive) {
        Ok(seeks) => (walk_threads(available, Some(seeks)), None),
        Err(code) => (walk_threads(available, None), device_query_warning(drive, code)),
    }
}

struct Jobs {
    queue: Mutex<Vec<(u32, Vec<u16>)>>,
    ready: Condvar,
    active: AtomicUsize,
    next_id: AtomicU32,
    error: Mutex<Option<String>>,
    stop: AtomicBool,
}

fn stop_with(jobs: &Jobs, message: String) {
    {
        let mut e = jobs.error.lock().unwrap_or_else(|e| e.into_inner());
        if e.is_none() { *e = Some(message); }
    }
    jobs.stop.store(true, Ordering::Relaxed);
    jobs.ready.notify_all();
}

enum ReadError { Os(u32), TooMany, Stopped }

/// Reads one directory into `recs` and queues its subdirectories. Root read failures are fatal; other directories are
/// recorded as issues and skipped.
fn next_walk_id(next: &mut u32, end: &mut u32, counter: &AtomicU32) -> Option<u32> {
    if *next == *end {
        let start = loop {
            let c = counter.load(Ordering::Relaxed);
            let n = c.checked_add(WALK_ID_BLOCK)?;
            if counter.compare_exchange_weak(c, n, Ordering::Relaxed, Ordering::Relaxed).is_ok() { break c; }
        };
        *next = start;
        *end = start + WALK_ID_BLOCK;
    }
    let id = *next;
    *next += 1;
    Some(id)
}

fn read_entries(jobs: &Jobs, h: HANDLE, buf: &mut [u64], dir: u32, path: &[u16], recs: &mut Vec<(u32, Rec)>, children: &mut Vec<(u32, Vec<u16>)>, issues: &mut Vec<ScanIssue>, next: &mut u32, end: &mut u32) -> Result<(), ReadError> {
    let field = std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
    // Vec<u64> keeps the buffer 8-byte aligned for FILE_ID_BOTH_DIR_INFO; a Vec<u8> is only 1-byte aligned.
    let buf_len = buf.len() * 8;
    let buf_ptr = buf.as_mut_ptr() as *mut u8;
    loop {
        if jobs.stop.load(Ordering::Relaxed) { return Err(ReadError::Stopped); }
        let ok = unsafe { GetFileInformationByHandleEx(h, FileIdBothDirectoryInfo, buf_ptr as _, buf_len as u32) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_NO_MORE_FILES { return Ok(()); }
            if dir == ROOT { return Err(ReadError::Os(err)); }
            issues.push(ScanIssue { path: path_string(path), kind: IssueKind::List, code: err });
            return Ok(());
        }
        let base = buf.as_ptr() as *const u8;
        let mut off = 0usize;
        let mut invalid = false;
        while let Some(entry_end) = off.checked_add(field) {
            if entry_end > buf_len || entry_end % 2 != 0 { invalid = true; break; }
            let p = unsafe { base.add(off) };
            let next_off = unsafe { ptr::read_unaligned(p.add(std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, NextEntryOffset)) as *const u32) } as usize;
            let attrs = unsafe { ptr::read_unaligned(p.add(std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileAttributes)) as *const u32) };
            let name_bytes = unsafe { ptr::read_unaligned(p.add(std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength)) as *const u32) };
            if name_bytes == 0 || name_bytes % 2 != 0 { invalid = true; break; }
            let name_len = name_bytes as usize / 2;
            let Some(name_end) = entry_end.checked_add(name_len * 2) else { invalid = true; break };
            if name_end > buf_len { invalid = true; break; }
            let units = unsafe { std::slice::from_raw_parts(base.add(entry_end) as *const u16, name_len) };
            if next_off != 0 && (next_off > buf_len - off || next_off < field + name_bytes as usize) { invalid = true; break; }
            let dot = units == [b'.' as u16];
            let dotdot = units == [b'.' as u16, b'.' as u16];
            if !dot && !dotdot {
                let is_dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
                let reparse = attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0;
                // Folders carry no data of their own (same as the MFT reader); links are listed but not followed.
                let (alloc, logical) = if is_dir || reparse { (0, 0) } else {
                    let alloc = unsafe { ptr::read_unaligned(p.add(std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, AllocationSize)) as *const i64) };
                    let logical = unsafe { ptr::read_unaligned(p.add(std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, EndOfFile)) as *const i64) };
                    (alloc.max(0) as u64, logical.max(0) as u64)
                };
                let Some(id) = next_walk_id(next, end, &jobs.next_id) else { return Err(ReadError::TooMany); };
                recs.push((id, Rec { parent: dir, name: String::from_utf16_lossy(units), dir: is_dir, alloc, logical }));
                if is_dir && !reparse {
                    let mut child = Vec::with_capacity(path.len() + 1 + name_len + 1);
                    child.extend_from_slice(&path[..path.len() - 1]); // drop the path's NUL
                    if child.last() != Some(&(b'\\' as u16)) { child.push(b'\\' as u16); }
                    child.extend_from_slice(units);
                    child.push(0);
                    if fits_extended_path(&child) {
                        children.push((id, child));
                    } else {
                        issues.push(ScanIssue { path: path_string(&child), kind: IssueKind::PathTooLong, code: ERROR_FILENAME_EXCED_RANGE });
                    }
                }
            }
            if next_off == 0 { break; }
            off += next_off;
        }
        if invalid {
            issues.push(ScanIssue { path: path_string(path), kind: IssueKind::InvalidEntry, code: ERROR_INVALID_DATA });
            return Ok(());
        }
    }
}

fn walk_worker(jobs: &Jobs, label: &str, buf_size: usize) -> (Vec<(u32, Rec)>, Vec<ScanIssue>) {
    let mut buf = vec![0u64; buf_size.div_ceil(8)];
    let mut recs = vec![];
    let mut children = vec![];
    let mut issues = vec![];
    let (mut next, mut end) = (0u32, 0u32);
    loop {
        let task = {
            let mut q = jobs.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if jobs.stop.load(Ordering::Relaxed) { break None; }
                if let Some(t) = q.pop() {
                    jobs.active.fetch_add(1, Ordering::Relaxed);
                    break Some(t);
                }
                if jobs.active.load(Ordering::Relaxed) == 0 { break None; }
                q = jobs.ready.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let Some((dir, path)) = task else { break };
        children.clear();
        let h = unsafe { CreateFileW(path.as_ptr(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, ptr::null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, ptr::null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            if dir == ROOT {
                stop_with(jobs, tf!("не удалось открыть папку {0} (нужны права администратора), код {1}", "cannot open folder {0} (run as administrator), error {1}", ja: "フォルダー {0} を開けません (管理者として実行してください)、エラー {1}", pt: "não foi possível abrir a pasta {0} (execute como administrador), erro {1}", zh: "无法打开文件夹 {0}（请以管理员身份运行），错误 {1}", cs: "nelze otevřít složku {0} (spusťte jako správce), chyba {1}", es: "no se puede abrir la carpeta {0} (ejecuta como administrador), error {1}", de: "Ordner {0} kann nicht geöffnet werden (als Administrator ausführen), Fehler {1}", fr: "Impossible d’ouvrir le dossier {0} (exécutez en tant qu’administrateur), erreur {1}", tr: "{0} klasörü açılamadı (yönetici olarak aç), hata {1}", tw: "無法開啟資料夾 {0}（請以系統管理員身分執行），錯誤 {1}", ko: "폴더 {0}을(를) 열 수 없습니다(관리자 권한으로 실행하세요). 오류 {1}", uk: "не вдалося відкрити папку {0} (потрібні права адміністратора), код {1}", label, err));
            } else {
                issues.push(ScanIssue { path: path_string(&path), kind: IssueKind::Open, code: err });
            }
        } else {
            let h = Volume(h);
            match read_entries(jobs, h.0, &mut buf, dir, &path, &mut recs, &mut children, &mut issues, &mut next, &mut end) {
                Ok(()) => {}
                Err(ReadError::Os(err)) => {
                    if dir == ROOT {
                        stop_with(jobs, tf!("не удалось прочитать папку {0} (код {1})", "cannot list folder {0} (error {1})", ja: "フォルダー {0} を列挙できません (エラー {1})", pt: "não foi possível listar a pasta {0} (erro {1})", zh: "无法列出文件夹 {0}（错误 {1}）", cs: "nelze vypsat složku {0} (chyba {1})", es: "no se puede listar la carpeta {0} (error {1})", de: "Ordner {0} kann nicht aufgelistet werden (Fehler {1})", fr: "Impossible de lister le dossier {0} (erreur {1})", tr: "{0} klasörü listelenemedi (hata {1})", tw: "無法列出資料夾 {0}（錯誤 {1}）", ko: "폴더 {0}의 내용을 나열할 수 없습니다(오류 {1})", uk: "не вдалося прочитати папку {0} (код {1})", label, err));
                    } else {
                        issues.push(ScanIssue { path: path_string(&path), kind: IssueKind::List, code: err });
                    }
                }
                Err(ReadError::TooMany) => stop_with(jobs, tf!("слишком много файлов или папок для сканирования (предел {0} записей)", "too many files or folders to scan (limit {0} records)", ja: "ファイルまたはフォルダーが多すぎます (上限 {0} レコード)", pt: "Arquivos ou pastas demais para examinar (limite de {0} registros)", zh: "文件和文件夹过多，无法扫描（上限 {0} 条记录）", cs: "příliš mnoho souborů nebo složek ke skenování (limit {0} záznamů)", es: "Demasiados archivos o carpetas para analizar (límite de {0} registros)", de: "Zu viele Dateien oder Ordner zum Durchsuchen (Grenze {0} Einträge)", fr: "Trop de fichiers ou de dossiers à analyser (limite de {0} entrées)", tr: "Taranamayacak kadar çok dosya veya klasör (sınır {0} kayıt)", tw: "檔案或資料夾過多，無法掃描（上限 {0} 筆記錄）", ko: "스캔할 파일이나 폴더가 너무 많습니다(최대 {0}개 레코드)", uk: "занадто багато файлів або папок для сканування (межа {0} записів)", u32::MAX)),
                Err(ReadError::Stopped) => {}
            }
        }
        let stop = jobs.stop.load(Ordering::Relaxed);
        let wake = {
            let mut q = jobs.queue.lock().unwrap_or_else(|e| e.into_inner());
            if stop { children.clear(); }
            let pushed = !children.is_empty();
            if pushed { q.extend(children.drain(..)); }
            jobs.active.fetch_sub(1, Ordering::Relaxed);
            pushed || stop || (q.is_empty() && jobs.active.load(Ordering::Relaxed) == 0)
        };
        if wake { jobs.ready.notify_all(); }
    }
    (recs, issues)
}

fn walk_dir(root_path: Vec<u16>, label: &str, buf_size: usize, threads: usize) -> Result<ScanResult, String> {
    let jobs = Jobs {
        queue: Mutex::new(vec![(ROOT, root_path)]),
        ready: Condvar::new(),
        active: AtomicUsize::new(0),
        next_id: AtomicU32::new(16),
        error: Mutex::new(None),
        stop: AtomicBool::new(false),
    };
    let threads = threads.max(1);
    let max_buf = (u32::MAX as usize) & !7;
    let buf_size = buf_size.clamp(1024, max_buf).div_ceil(8) * 8;
    let (mut all, mut issues, mut spawn_error, mut worker_failed) = (vec![], vec![], None, false);
    thread::scope(|s| {
        let mut handles = vec![];
        for _ in 0..threads {
            match thread::Builder::new().name("winrust-walk".into()).spawn_scoped(s, || walk_worker(&jobs, label, buf_size)) {
                Ok(h) => handles.push(h),
                Err(e) => {
                    if spawn_error.is_none() { spawn_error = Some(e.raw_os_error().unwrap_or(0) as u32); }
                    break;
                }
            }
        }
        if handles.is_empty() {
            let (r, mut i) = walk_worker(&jobs, label, buf_size);
            all.extend(r);
            issues.append(&mut i);
        } else {
            for h in handles {
                match h.join() {
                    Ok((r, mut i)) => { all.extend(r); issues.append(&mut i); }
                    Err(_) => { worker_failed = true; }
                }
            }
        }
    });
    if let Some(e) = jobs.error.lock().unwrap_or_else(|e| e.into_inner()).take() { return Err(e); }
    if let Some(code) = spawn_error { issues.push(ScanIssue { path: String::new(), kind: IssueKind::WorkerStart, code }); }
    if worker_failed { return Err(tf!("поток сканирования неожиданно остановился", "scan worker stopped unexpectedly", ja: "スキャン ワーカーが予期せず停止しました", pt: "um worker de verificação parou inesperadamente", zh: "扫描工作线程意外停止", cs: "pracovní vlákno skenování se neočekávaně zastavilo", es: "un trabajador de análisis se detuvo inesperadamente", de: "Ein Scan-Worker wurde unerwartet beendet", fr: "un worker d’analyse s’est arrêté de façon inattendue", tr: "bir tarama işçisi beklenmedik şekilde durdu", tw: "掃描工作執行緒意外停止", ko: "스캔 작업 스레드가 예기치 않게 중지되었습니다", uk: "потік сканування несподівано зупинився").to_string()); }
    let mut recs = HashMap::with_capacity(all.len() + 1);
    recs.insert(ROOT, Rec { parent: 0, name: String::new(), dir: true, alloc: 0, logical: 0 });
    recs.extend(all);
    issues.sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)).then(a.code.cmp(&b.code)));
    issues.dedup();
    Ok(ScanResult { recs, issues })
}

/// Directory walk for volumes without an MFT (ReFS, FAT, exFAT): names and sizes through the Win32 APIs.
fn scan_tree(drive: char) -> Result<ScanResult, String> {
    // the \\?\ prefix lets paths past MAX_PATH be opened while walking
    let root: Vec<u16> = format!("\\\\?\\{drive}:\\").encode_utf16().chain([0]).collect();
    let (threads, warning) = scan_threads(drive);
    let mut out = walk_dir(root, &format!("{drive}:\\"), WALK_BUF, threads)?;
    if let Some(w) = warning {
        out.issues.push(w);
        out.issues.sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)).then(a.code.cmp(&b.code)));
        out.issues.dedup();
    }
    Ok(out)
}

fn scan_mft(drive: char) -> Result<HashMap<u32, Rec>, String> {
    let path: Vec<u16> = format!("\\\\.\\{drive}:").encode_utf16().chain([0]).collect();
    let h = unsafe { CreateFileW(path.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut()) };
    if h == INVALID_HANDLE_VALUE { return Err(tf!("не удалось открыть том {0}: (нужны права администратора), код {1}", "cannot open volume {0}: (run as administrator), error {1}", ja: "ボリューム {0}: を開けません (管理者として実行してください)、エラー {1}", pt: "não foi possível abrir o volume {0}: (execute como administrador), erro {1}", zh: "无法打开卷 {0}:（请以管理员身份运行），错误 {1}", es: "no se puede abrir el volumen {0}: (ejecuta como administrador), error {1}", de: "Volume {0}: kann nicht geöffnet werden (als Administrator ausführen), Fehler {1}", tr: "{0} birimi açılamadı: (yönetici olarak aç), hata {1}", tw: "無法開啟磁碟區 {0}:（請以系統管理員身分執行），錯誤 {1}", uk: "не вдалося відкрити том {0}: (потрібні права адміністратора), код {1}", drive, unsafe { GetLastError() })); }
    let h = Volume(h);
    let mut vd: NTFS_VOLUME_DATA_BUFFER = unsafe { std::mem::zeroed() };
    let mut n = 0u32;
    let ok = unsafe { DeviceIoControl(h.0, FSCTL_GET_NTFS_VOLUME_DATA, ptr::null(), 0, &mut vd as *mut _ as _, size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 { return Err(tf!("{0}: не NTFS (код {1})", "{0}: is not NTFS (error {1})", ja: "{0}: は NTFS ではありません (エラー {1})", pt: "{0}: não é NTFS (erro {1})", zh: "{0}: 不是 NTFS（错误 {1}）", es: "{0}: no es NTFS (error {1})", de: "{0}: ist nicht NTFS (Fehler {1})", tr: "{0}: NTFS değil (hata {1})", tw: "{0}: 不是 NTFS（錯誤 {1}）", uk: "{0}: не NTFS (код {1})", drive, unsafe { GetLastError() })); }
    let (rs, cl) = (vd.BytesPerFileRecordSegment as usize, vd.BytesPerCluster as u64);
    if rs == 0 { return Err(t!("размер записи MFT равен нулю", "the MFT record size is zero", tw: "MFT 記錄大小為零", zh: "MFT 记录大小为零", uk: "розмір запису MFT дорівнює нулю").to_string()); }
    // Record 0 is $MFT itself: its data runs say where the whole table lives, then we read it in big chunks.
    let mut out = vec![0u8; 12 + rs];
    let inp = NTFS_FILE_RECORD_INPUT_BUFFER { FileReferenceNumber: 0 };
    let ok = unsafe { DeviceIoControl(h.0, FSCTL_GET_NTFS_FILE_RECORD, &inp as *const _ as _, size_of::<NTFS_FILE_RECORD_INPUT_BUFFER>() as u32, out.as_mut_ptr() as _, out.len() as u32, &mut n, ptr::null_mut()) };
    if ok == 0 { return Err(tf!("не удалось прочитать запись $MFT, код {0}", "cannot read the $MFT record, error {0}", ja: "$MFT レコードを読めません、エラー {0}", pt: "não foi possível ler o registro $MFT, erro {0}", zh: "无法读取 $MFT 记录，错误 {0}", es: "no se puede leer el registro de $MFT, error {0}", de: "Der $MFT-Eintrag kann nicht gelesen werden, Fehler {0}", tr: "$MFT kaydı okunamadı, hata {0}", tw: "無法讀取 $MFT 記錄，錯誤 {0}", uk: "не вдалося прочитати запис $MFT, код {0}", unsafe { GetLastError() })); }
    let rec0 = out[12..12 + rs].to_vec();
    // the ioctl already hands back a record with the fixups undone (raw reads below do not)
    let runs = data_runs(&rec0).ok_or_else(|| t!("в записи $MFT нет потоков $DATA", "no $DATA runs in the $MFT record", ja: "$MFT レコードに $DATA のランがありません", pt: "não há runs $DATA no registro $MFT", zh: "$MFT 记录里没有 $DATA 数据运行", es: "el registro de $MFT no tiene tramos de $DATA", de: "keine $DATA-Läufe im $MFT-Eintrag", tr: "$MFT kaydında $DATA akışı yok", tw: "$MFT 記錄中沒有 $DATA 資料區段", uk: "у записі $MFT немає потоків $DATA").to_string())?;
    let mut left = vd.MftValidDataLength as u64; // bytes of the table still to read
    let mut recs = HashMap::with_capacity(left as usize / rs / 2);
    let (mut idx, mut buf) = (0u32, vec![0u8; 4 << 20]);
    let (mut seen, mut magic) = (0u32, 0u32);
    for (lcn, clusters) in runs {
        let mut len = (clusters * cl).min(left);
        left -= len;
        if lcn == 0 { idx += (len / rs as u64) as u32; continue; } // sparse hole
        let mut pos = (lcn * cl) as i64;
        while len > 0 {
            let want = len.min(buf.len() as u64) as usize;
            let mut got = 0u32;
            let ok = unsafe { SetFilePointerEx(h.0, pos, ptr::null_mut(), FILE_BEGIN) != 0 && ReadFile(h.0, buf.as_mut_ptr() as _, want as u32, &mut got, ptr::null_mut()) != 0 };
            if !ok || got as usize != want { return Err(tf!("не удалось прочитать MFT на байте {0}, код {1}", "reading the MFT failed at byte {0}, error {1}", ja: "バイト {0} で MFT を読めません、エラー {1}", pt: "falha ao ler a MFT no byte {0}, erro {1}", zh: "读取 MFT 在字节 {0} 处失败，错误 {1}", es: "falló la lectura de la MFT en el byte {0}, error {1}", de: "Lesen der MFT bei Byte {0} fehlgeschlagen, Fehler {1}", tr: "MFT okuması {0} bayt konumunda başarısız, hata {1}", tw: "讀取 MFT 時在位元組 {0} 處失敗，錯誤 {1}", uk: "не вдалося прочитати MFT на байті {0}, код {1}", pos, unsafe { GetLastError() })); }
            for c in buf[..want].chunks_exact_mut(rs) {
                seen += 1;
                magic += (&c[..4] == b"FILE") as u32;
                if let Some((base, r)) = parse(c) { merge(&mut recs, if base == 0 { idx } else { base as u32 }, r); }
                idx += 1;
            }
            pos += want as i64;
            len -= want as u64;
        }
    }
    recs.retain(|_, r| !r.name.is_empty()); // no $FILE_NAME anywhere (e.g. attribute list in a record we never saw)
    eprintln!("mft: {seen} slots read, {magic} with FILE magic, {} named", recs.len());
    Ok(recs)
}

pub fn scan_detailed(drive: char) -> Result<ScanResult, String> {
    if is_ntfs(drive) == Some(false) { return scan_tree(drive); }
    scan_mft(drive).map(|recs| ScanResult { recs, issues: Vec::new() })
}

pub fn scan(drive: char) -> Result<HashMap<u32, Rec>, String> {
    scan_detailed(drive).map(|r| r.recs)
}

pub fn path_of(recs: &HashMap<u32, Rec>, mut id: u32, drive: char) -> (String, usize) {
    let mut parts = vec![];
    let mut steps = 0;
    while steps < MAX_CHAIN {
        if id == ROOT { break; }
        let Some(r) = recs.get(&id) else { parts.push("?".into()); id = ROOT; break };
        parts.push(r.name.clone());
        id = r.parent;
        steps += 1;
    }
    if id != ROOT { parts.push("?".into()); }
    let d = parts.len();
    parts.reverse();
    (format!("{drive}:\\{}", parts.join("\\")), d)
}

pub fn human(b: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i + 1 < units.len() { v /= 1024.0; i += 1; }
    format!("{v:.1} {}", units[i])
}

/// Bytes under every record (a folder = everything below it), summed up the parent chain. Skips root and $BadClus.
pub fn totals(recs: &HashMap<u32, Rec>, logical: bool) -> HashMap<u32, u64> {
    let mut tot: HashMap<u32, u64> = HashMap::new();
    for (&id, r) in recs {
        let s = if logical { r.logical } else { r.alloc };
        if s == 0 || id == ROOT || id == 8 { continue; } // 8 = $BadClus, a sparse file that claims the whole volume
        let e = tot.entry(id).or_default();
        *e = e.saturating_add(s);
        let mut p = r.parent;
        for _ in 0..MAX_CHAIN { // the cap also breaks parent cycles
            let e = tot.entry(p).or_default();
            *e = e.saturating_add(s);
            if p == ROOT { break; }
            p = match recs.get(&p) { Some(x) => x.parent, None => break };
        }
    }
    tot
}

#[cfg(test)]
mod tests {
    use super::{data_runs, device_query_warning, fits_extended_path, human, next_walk_id, parse, path_of, path_string, totals, walk_dir, walk_threads, IssueKind, Rec, ScanIssue, WALK_BUF, WALK_ID_BLOCK, ROOT};
    use std::sync::atomic::AtomicU32;
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED};
    use std::os::windows::ffi::OsStrExt;

    fn make_record_with_filename(name_len_units: u8, actual_utf16: &str, attr_value_len: u32, extra_after: &[u8]) -> Vec<u8> {
        let mut rec = vec![0u8; 512];
        rec[..4].copy_from_slice(b"FILE");
        rec[4..6].copy_from_slice(&48u16.to_le_bytes()); // update seq offset
        rec[6..8].copy_from_slice(&1u16.to_le_bytes()); // seq count (header only, no sector fixup)
        rec[0x14..0x16].copy_from_slice(&56u16.to_le_bytes()); // first attribute offset
        rec[0x16..0x18].copy_from_slice(&1u16.to_le_bytes()); // in-use flag

        let o = 56usize;
        let c = o + 24;
        let mut payload = vec![0u8; 0x42];
        payload[..8].copy_from_slice(&5u64.to_le_bytes()); // parent = ROOT
        payload[0x40] = name_len_units;
        payload[0x41] = 1; // Win32 namespace
        for u in actual_utf16.encode_utf16() {
            payload.extend_from_slice(&u.to_le_bytes());
        }
        let attr_len = (24 + payload.len() + 7) & !7;
        rec[o..o + 4].copy_from_slice(&0x30u32.to_le_bytes());
        rec[o + 4..o + 8].copy_from_slice(&(attr_len as u32).to_le_bytes());
        rec[o + 8] = 0; // resident
        rec[o + 0x10..o + 0x14].copy_from_slice(&attr_value_len.to_le_bytes());
        rec[o + 0x14..o + 0x16].copy_from_slice(&24u16.to_le_bytes());
        rec[c..c + payload.len()].copy_from_slice(&payload);

        let next = o + attr_len;
        rec[next..next + extra_after.len()].copy_from_slice(extra_after);
        let end = next + extra_after.len();
        rec[end..end + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        let used = (end + 8) as u32;
        rec[0x18..0x1C].copy_from_slice(&used.to_le_bytes());
        rec
    }

    #[test]
    fn parse_reads_valid_filename_and_ignores_truncated_filename_attr() {
        let valid_value_len = (0x42 + 4 * 2) as u32;
        let mut ok = make_record_with_filename(4, "test", valid_value_len, &[]);
        let (_, r) = parse(&mut ok).expect("valid record should parse");
        assert_eq!(r.name, "test");
        assert_eq!(r.parent, 5);

        // Claim 10 UTF-16 code units while only 4 fit in the attribute value; must not read into trailing bytes.
        let mut bad = make_record_with_filename(10, "test", valid_value_len, b"ABCD1234EFGH");
        let (_, r) = parse(&mut bad).expect("record with truncated filename should still parse without garbage");
        assert_eq!(r.name, "");
    }

    #[test]
    fn walk_dir_reads_names_parents_and_logical_sizes() {
        let d = std::env::temp_dir().join(format!("winrust-mft-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/f.bin"), [0u8; 10]).unwrap();
        std::fs::write(d.join("a/b/g.bin"), [0u8; 5000]).unwrap();
        std::fs::write(d.join("a/日本語-é.bin"), [0u8; 3]).unwrap();
        std::fs::write(d.join("a/zero.bin"), []).unwrap();
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(d.as_os_str().encode_wide());
        root.push(b'\\' as u16); // same shape as scan_tree: a trailing backslash before the NUL
        root.push(0);
        let out = walk_dir(root, "test", WALK_BUF, 4).unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        let recs = out.recs;
        let by_name = |n: &str| recs.iter().find(|(_, r)| r.name == n).map(|(&id, r)| (id, r)).unwrap();
        let (a_id, a) = by_name("a");
        let (b_id, b) = by_name("b");
        let (f_id, f) = by_name("f.bin");
        let (g_id, g) = by_name("g.bin");
        let (_, u) = by_name("日本語-é.bin");
        let (_, z) = by_name("zero.bin");
        assert!(a.dir && b.dir && !f.dir && !g.dir && !u.dir && !z.dir);
        assert_eq!((a.parent, b.parent, f.parent, g.parent, z.parent), (ROOT, a_id, a_id, b_id, a_id));
        assert_eq!((a.alloc, a.logical, b.alloc, b.logical), (0, 0, 0, 0));
        assert_eq!((f.logical, g.logical, u.logical, z.logical, z.alloc), (10, 5000, 3, 0, 0));
        assert!(f.alloc >= 10 && g.alloc >= 5000 && u.alloc >= 3);
        assert_eq!(path_of(&recs, g_id, 'X'), (r"X:\a\b\g.bin".to_string(), 3));
        assert_eq!(path_of(&recs, f_id, 'X'), (r"X:\a\f.bin".to_string(), 2));
        let tot = totals(&recs, true);
        assert_eq!((tot[&ROOT], tot[&a_id], tot[&b_id]), (5013, 5013, 5000));
        let missing: Vec<u16> = "\\\\?\\Z:\\no-such-dir-here".encode_utf16().chain([0]).collect();
        let err = walk_dir(missing, "Z:\\", WALK_BUF, 4).err().expect("missing root must fail");
        assert!(err.contains("Z:\\"), "{err}");
        assert!(!err.contains("Z:\\:"), "{err}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn walk_dir_on_an_empty_folder_returns_only_the_root() {
        let d = std::env::temp_dir().join(format!("winrust-mft-tree-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(d.as_os_str().encode_wide());
        root.extend([b'\\' as u16, 0]);
        let recs = walk_dir(root, "test", WALK_BUF, 4).unwrap().recs;
        assert_eq!(recs.len(), 1);
        assert!(recs[&ROOT].dir && totals(&recs, true).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn walk_dir_accepts_a_root_without_trailing_slash_and_a_minimum_buffer() {
        let d = std::env::temp_dir().join(format!("winrust-mft-tree-min-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.bin"), [4u8; 17]).unwrap();
        std::fs::write(d.join("b.bin"), [5u8; 23]).unwrap();
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(d.as_os_str().encode_wide());
        root.push(0);
        let out = walk_dir(root, "test", 1025, 2).unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        let names: Vec<&str> = out.recs.values().filter(|r| r.name.ends_with(".bin")).map(|r| r.name.as_str()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(totals(&out.recs, true).get(&ROOT), Some(&40));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn walk_dir_rejects_a_file_as_root() {
        let f = std::env::temp_dir().join(format!("winrust-mft-tree-file-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        std::fs::write(&f, b"not a directory").unwrap();
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(f.as_os_str().encode_wide());
        root.push(0);
        let err = walk_dir(root, "file-root", 1024, 1).err().expect("a file must not scan as a directory");
        assert!(err.contains("file-root"), "{err}");
        assert!(!err.contains("file-root:"), "{err}");
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn walk_dir_parallel_matches_sequential() {
        let d = std::env::temp_dir().join(format!("winrust-mft-tree-par-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for n in 0..8 {
            std::fs::create_dir_all(d.join(format!("a{n}/b/c"))).unwrap();
            std::fs::write(d.join(format!("a{n}/f{n}.bin")), vec![7u8; n + 1]).unwrap();
            std::fs::write(d.join(format!("a{n}/b/c/g{n}.bin")), vec![3u8; (n + 1) * 100]).unwrap();
        }
        let root = || {
            let mut r: Vec<u16> = "\\\\?\\".encode_utf16().collect();
            r.extend(d.as_os_str().encode_wide());
            r.extend([b'\\' as u16, 0]);
            r
        };
        let snap = |recs: &std::collections::HashMap<u32, super::Rec>| {
            let mut v: Vec<_> = recs.iter().map(|(&id, r)| (path_of(recs, id, 'X').0, r.dir, r.alloc, r.logical)).collect();
            v.sort();
            v
        };
        let seq = walk_dir(root(), "test", WALK_BUF, 1).unwrap();
        let par = walk_dir(root(), "test", WALK_BUF, 4).unwrap();
        assert_eq!(snap(&seq.recs), snap(&par.recs));
        assert_eq!(seq.issues, par.issues);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn walk_threads_caps_ssd_work_and_limits_hdd() {
        assert_eq!(walk_threads(32, Some(false)), 8);
        assert_eq!(walk_threads(4, Some(false)), 4);
        assert_eq!(walk_threads(2, Some(false)), 2);
        assert_eq!(walk_threads(1, Some(false)), 1);
        assert_eq!(walk_threads(32, Some(true)), 1);
        assert_eq!(walk_threads(2, Some(true)), 1);
        assert_eq!(walk_threads(1, Some(true)), 1);
        assert_eq!(walk_threads(32, None), 2);
        assert_eq!(walk_threads(1, None), 1);
    }

    #[test]
    fn extended_path_limit_counts_the_terminating_nul() {
        assert!(fits_extended_path(&vec![0u16; 32768]));
        assert!(!fits_extended_path(&vec![0u16; 32769]));
    }

    #[test]
    fn path_string_strips_extended_prefix_and_bounds_display() {
        let mut p: Vec<u16> = "\\\\?\\X:\\short".encode_utf16().collect();
        p.push(0);
        assert_eq!(path_string(&p), r"X:\short");
        let long = format!("\\\\?\\X:\\{}", "a".repeat(1100));
        let mut p: Vec<u16> = long.encode_utf16().collect();
        p.push(0);
        let shown = path_string(&p);
        assert!(shown.starts_with(r"X:\"), "{shown}");
        assert_eq!(shown.chars().count(), 1027, "{}", shown.chars().count());
        assert!(shown.ends_with("..."));
        let empty: Vec<u16> = vec![0];
        assert_eq!(path_string(&empty), "");
    }

    #[test]
    fn path_of_and_totals_support_deep_parent_chains() {
        let mut recs = std::collections::HashMap::new();
        recs.insert(ROOT, Rec { parent: 0, name: String::new(), dir: true, alloc: 0, logical: 0 });
        let mut parent = ROOT;
        for i in 0..300u32 {
            let id = 100 + i;
            recs.insert(id, Rec { parent, name: format!("d{i}"), dir: true, alloc: 0, logical: 0 });
            parent = id;
        }
        let leaf = 1000u32;
        recs.insert(leaf, Rec { parent, name: "leaf.txt".into(), dir: false, alloc: 123, logical: 456 });
        let (path, depth) = path_of(&recs, leaf, 'X');
        assert_eq!(depth, 301);
        assert!(!path.contains('?'), "{path}");
        assert!(path.starts_with(r"X:\d0\d1\") && path.ends_with(r"\d299\leaf.txt"), "{path}");
        assert_eq!(totals(&recs, false).get(&ROOT), Some(&123));
        assert_eq!(totals(&recs, true).get(&ROOT), Some(&456));
    }

    #[test]
    fn totals_handles_huge_sizes_without_overflow() {
        let mut recs = std::collections::HashMap::new();
        recs.insert(ROOT, Rec { parent: 0, name: String::new(), dir: true, alloc: 0, logical: 0 });
        recs.insert(6, Rec { parent: ROOT, name: "a.bin".into(), dir: false, alloc: 35 << 50, logical: 35 << 50 });
        recs.insert(7, Rec { parent: ROOT, name: "b.bin".into(), dir: false, alloc: 35 << 50, logical: 35 << 50 });
        assert_eq!(totals(&recs, false).get(&ROOT), Some(&(70 << 50)));
        recs.insert(9, Rec { parent: ROOT, name: "c.bin".into(), dir: false, alloc: u64::MAX, logical: u64::MAX });
        assert_eq!(totals(&recs, false).get(&ROOT), Some(&u64::MAX));
        assert_eq!(human(1 << 40), "1.0 TB");
        assert_eq!(human(1 << 50), "1.0 PB");
        assert_eq!(human(u64::MAX), "16.0 EB");
    }

    #[test]
    fn walk_id_allocation_stops_before_u32_overflow() {
        let counter = AtomicU32::new(u32::MAX - WALK_ID_BLOCK);
        let (mut next, mut end) = (0, 0);
        let first = next_walk_id(&mut next, &mut end, &counter).unwrap();
        assert_eq!(first, u32::MAX - WALK_ID_BLOCK);
        for expected in (first + 1)..u32::MAX {
            assert_eq!(next_walk_id(&mut next, &mut end, &counter), Some(expected));
        }
        assert_eq!(next_walk_id(&mut next, &mut end, &counter), None);
    }

    #[test]
    fn expected_unsupported_device_queries_are_not_warnings() {
        assert!(device_query_warning('X', ERROR_INVALID_FUNCTION).is_none());
        assert!(device_query_warning('X', ERROR_NOT_SUPPORTED).is_none());
        let w = device_query_warning('X', ERROR_ACCESS_DENIED).expect("other errors stay visible");
        assert_eq!((w.kind, w.code), (IssueKind::DeviceQuery, ERROR_ACCESS_DENIED));
    }

    #[test]
    fn scan_issue_messages_include_context() {
        for kind in [IssueKind::Open, IssueKind::List, IssueKind::PathTooLong, IssueKind::InvalidEntry, IssueKind::DeviceQuery] {
            let msg = ScanIssue { path: r"X:\locked".into(), kind, code: 5 }.message();
            assert!(msg.contains(r"X:\locked") && msg.contains('5'), "{msg}");
        }
        let worker = ScanIssue { path: String::new(), kind: IssueKind::WorkerStart, code: 8 }.message();
        assert!(worker.contains('8'), "{worker}");
    }

    #[test]
    fn walk_dir_reads_long_paths_and_fills_multiple_buffers() {
        let d = std::env::temp_dir().join(format!("winrust-mft-tree-long-{}", std::process::id()));
        let vroot = std::path::PathBuf::from(format!("\\\\?\\{}", d.display()));
        let _ = std::fs::remove_dir_all(&vroot);
        let mut deep = vroot.join("deep");
        for i in 0..40 {
            deep.push(format!("segment{i:02}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("deep.txt"), [1u8; 7]).unwrap();
        let many = vroot.join("many");
        std::fs::create_dir_all(&many).unwrap();
        let long_name = format!("{}.txt", "n".repeat(236));
        for i in 0..250 {
            std::fs::write(many.join(format!("{i:03}_{long_name}")), []).unwrap();
        }
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(d.as_os_str().encode_wide());
        root.extend([b'\\' as u16, 0]);
        let out = walk_dir(root, "test", WALK_BUF, 4).unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        let deep_file = out.recs.iter().find(|(_, r)| r.name == "deep.txt").map(|(&id, _)| id).expect("deep file found");
        let (deep_path, deep_depth) = path_of(&out.recs, deep_file, 'X');
        assert_eq!(deep_depth, 42);
        assert!(deep_path.starts_with(r"X:\deep\segment00\") && !deep_path.contains('?'), "{deep_path}");
        assert!(deep_path.len() > 260, "{}", deep_path.len());
        let many_dir = out.recs.iter().find(|(_, r)| r.name == "many").map(|(&id, _)| id).unwrap();
        let children = out.recs.values().filter(|r| r.parent == many_dir).count();
        assert_eq!(children, 250);
        assert_eq!(out.recs.len(), 1 + 1 + 40 + 1 + 1 + 250);
        let _ = std::fs::remove_dir_all(&vroot);
    }

    #[test]
    fn walk_dir_does_not_follow_junctions() {
        let d = std::env::temp_dir().join(format!("winrust-mft-tree-junction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let target = d.join("target");
        std::fs::create_dir_all(target.join("sub")).unwrap();
        std::fs::write(target.join("sub/inner.txt"), [2u8; 11]).unwrap();
        let link = d.join("link");
        let ok = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&target).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        assert!(ok, "mklink /J failed");
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(d.as_os_str().encode_wide());
        root.extend([b'\\' as u16, 0]);
        let out = walk_dir(root, "test", WALK_BUF, 4).unwrap();
        let link_rec = out.recs.values().find(|r| r.name == "link").expect("junction entry listed");
        assert!(link_rec.dir && link_rec.alloc == 0 && link_rec.logical == 0);
        assert_eq!(out.recs.values().filter(|r| r.name == "inner.txt").count(), 1);
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "manual ReFS restriction check; set WINRUST_REFS_CHECK_DIR to a folder on ReFS"]
    fn refs_manual_restrictions() {
        use super::*;
        use std::os::windows::io::AsRawHandle;
        let Some(base) = std::env::var_os("WINRUST_REFS_CHECK_DIR") else {
            println!("set WINRUST_REFS_CHECK_DIR to a folder on a ReFS volume");
            return;
        };
        let dir = std::path::PathBuf::from(base).join(format!("winrust-refs-check-{}", std::process::id()));
        let vroot = std::path::PathBuf::from(format!("\\\\?\\{}", dir.display()));
        let _ = std::fs::remove_dir_all(&vroot);
        std::fs::create_dir_all(&vroot).unwrap();
        std::fs::write(vroot.join("hard-src.bin"), vec![1u8; 4 << 20]).unwrap();
        std::fs::hard_link(vroot.join("hard-src.bin"), vroot.join("hard-link.bin")).unwrap();
        let src = vroot.join("clone-src.bin");
        std::fs::write(&src, vec![2u8; 8 << 20]).unwrap();
        let dst = vroot.join("clone-dst.bin");
        let f_dst = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&dst).unwrap();
        f_dst.set_len(8 << 20).unwrap();
        let f_src = std::fs::OpenOptions::new().read(true).write(true).open(&src).unwrap();
        let data = DUPLICATE_EXTENTS_DATA { FileHandle: f_src.as_raw_handle() as _, SourceFileOffset: 0, TargetFileOffset: 0, ByteCount: 8 << 20 };
        let mut got = 0u32;
        let ok = unsafe { windows_sys::Win32::System::IO::DeviceIoControl(f_dst.as_raw_handle() as _, FSCTL_DUPLICATE_EXTENTS_TO_FILE, &data as *const _ as _, size_of::<DUPLICATE_EXTENTS_DATA>() as u32, ptr::null_mut(), 0, &mut got, ptr::null_mut()) };
        let clone_code = if ok != 0 { 0 } else { unsafe { GetLastError() } };
        let sparse = vroot.join("sparse.bin");
        let f_sparse = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&sparse).unwrap();
        let mut got_s = 0u32;
        let sparse_ok = unsafe { windows_sys::Win32::System::IO::DeviceIoControl(f_sparse.as_raw_handle() as _, FSCTL_SET_SPARSE, ptr::null(), 0, ptr::null_mut(), 0, &mut got_s, ptr::null_mut()) };
        let sparse_code = if sparse_ok != 0 { 0 } else { unsafe { GetLastError() } };
        f_sparse.set_len(1 << 20).unwrap();
        drop(f_sparse);
        drop(f_src);
        drop(f_dst);
        let mut root: Vec<u16> = "\\\\?\\".encode_utf16().collect();
        root.extend(dir.as_os_str().encode_wide());
        root.extend([b'\\' as u16, 0]);
        let out = walk_dir(root, "refs-check", WALK_BUF, 4).unwrap();
        println!("ReFS manual: records={} issues={} clone_code={clone_code} sparse_code={sparse_code}", out.recs.len(), out.issues.len());
        for (&id, r) in &out.recs {
            if id != ROOT { println!("  {:<16} alloc={:<10} logical={:<10} dir={}", r.name, r.alloc, r.logical, r.dir); }
        }
        let logical: u64 = out.recs.values().map(|r| r.logical).sum();
        let alloc: u64 = out.recs.values().map(|r| r.alloc).sum();
        println!("  sum: alloc={alloc} logical={logical}");
        let _ = std::fs::remove_dir_all(&vroot);
    }

    #[test]
    #[ignore = "manual benchmark on a real volume"]
    fn bench_walk_dir() {
        use super::*;
        let kind = std::env::var("WINRUST_BENCH_KIND").unwrap_or_else(|_| "all".into());
        let rounds: usize = std::env::var("WINRUST_BENCH_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
        let (root_path, label, drive) = if let Ok(p) = std::env::var("WINRUST_BENCH_PATH") {
            let mut r: Vec<u16> = "\\\\?\\".encode_utf16().collect();
            r.extend(std::ffi::OsStr::new(&p).encode_wide());
            r.push(0);
            (r, p.clone(), p.chars().next().unwrap_or('X'))
        } else if let Ok(d) = std::env::var("WINRUST_BENCH_DRIVE") {
            let mut r: Vec<u16> = format!("\\\\?\\{d}:\\").encode_utf16().collect();
            r.push(0);
            (r, format!("{d}:\\"), d.chars().next().unwrap_or('X'))
        } else {
            println!("set WINRUST_BENCH_DRIVE=X or WINRUST_BENCH_PATH=X:\\folder");
            return;
        };
        println!("root={label} seeks={:?}, cores={:?}", drive_seeks(drive), thread::available_parallelism());
        let run = |buf: usize, threads: usize| -> f64 {
            let mut r = root_path.clone();
            r.shrink_to_fit();
            let t = std::time::Instant::now();
            let recs = walk_dir(r, &label, buf, threads).unwrap().recs;
            let secs = t.elapsed().as_secs_f64();
            let total = super::human(totals(&recs, false).get(&ROOT).copied().unwrap_or(0));
            println!("buf={buf:>7} threads={threads:>2} records={} total={total} time={secs:.3}s", recs.len());
            secs
        };
        let threads_list: Vec<usize> = std::env::var("WINRUST_BENCH_THREADS").map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect()).ok().filter(|v: &Vec<usize>| !v.is_empty()).unwrap_or_else(|| vec![1, 2, 4, 6, 8, 12, 16, 24, 32]);
        if kind == "all" || kind == "buffer" {
            for &b in &[16 << 10, 32 << 10, 48 << 10, 64 << 10, 96 << 10, 128 << 10, 256 << 10] {
                let v: Vec<f64> = (0..rounds).map(|_| run(b, 1)).collect();
                println!("  buffer {b:>7}: avg={:.3}s", v.iter().sum::<f64>() / v.len() as f64);
            }
        }
        if kind == "all" || kind == "threads" {
            for &th in &threads_list {
                let v: Vec<f64> = (0..rounds).map(|_| run(64 << 10, th)).collect();
                println!("  threads {th:>2}: avg={:.3}s", v.iter().sum::<f64>() / v.len() as f64);
            }
        }
        if kind == "all" {
            for &b in &[32 << 10, 64 << 10, 128 << 10, 256 << 10] {
                let v: Vec<f64> = (0..rounds).map(|_| run(b, 8)).collect();
                println!("  threads 8 buffer {b:>7}: avg={:.3}s", v.iter().sum::<f64>() / v.len() as f64);
            }
        }
    }

    #[test]
    fn data_runs_stays_within_attribute_and_record_bounds() {
        let mut rec = vec![0u8; 256];
        rec[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes());
        let o = 0x38usize;
        rec[o..o + 4].copy_from_slice(&0x80u32.to_le_bytes());
        rec[o + 4..o + 8].copy_from_slice(&0x48u32.to_le_bytes());
        rec[o + 8] = 1; // non-resident, unnamed (rec[o + 9] == 0)
        // Valid runlist of 6 bytes (no 0x00 terminator) ending right at attr_end (0x80),
        // followed by a third valid-looking run at 0x80 that must not be read.
        rec[o + 0x20..o + 0x22].copy_from_slice(&0x42u16.to_le_bytes());
        rec[0x7A..0x80].copy_from_slice(&[0x11, 0x05, 0x10, 0x11, 0x02, 0x01]);
        rec[0x80..0x84].copy_from_slice(&[0x11, 0x03, 0x02, 0x00]);
        assert_eq!(data_runs(&rec), Some(vec![(0x10, 5), (0x11, 2)]));

        // run_offset pointing at/past attr_end (0x48 == attr_len) must be rejected.
        rec[o + 0x20..o + 0x22].copy_from_slice(&0x48u16.to_le_bytes());
        assert_eq!(data_runs(&rec), None);

        // Attribute length past record end must be rejected.
        rec[o + 0x20..o + 0x22].copy_from_slice(&0x42u16.to_le_bytes());
        rec[o + 4..o + 8].copy_from_slice(&0x200u32.to_le_bytes());
        assert_eq!(data_runs(&rec), None);

        // Attribute shorter than the non-resident run_offset field (0x22 bytes) must be rejected.
        rec[o + 4..o + 8].copy_from_slice(&0x20u32.to_le_bytes());
        assert_eq!(data_runs(&rec), None);
    }
}
