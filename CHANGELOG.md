# WinRust patch log

WinRust moves in patches, not versions: every fix lands as a patch, and every change of a patch is
written down here while it is made, so the record and the code cannot drift apart. The newest patch
is on top.

## Patch 1 — 2026-12-22 (open as PR #1515)

Focus: the rough edges of daily use — clipboard, task manager numbers, keyboard handling, context
menus, time formats, window sizes and the bar's own menu. One line per change; every change of this
patch is listed.

### topbar (the bar)

- The bar's right-click menu no longer offers **"Remove Windows junk (irreversible)"** — the junk
  remover stays where it belongs, in the installer's own settings (`plugins/purge`, untouched).
  Its `available()` row dimming and the launch helpers for it are gone with it (`launch.rs`).
- The bar's right-click menu no longer offers **"Close the bar"**. Clicking it never actually closed
  the bar (the row only closed the menu), so the whole "close the bar" machinery is removed with the
  row: the menu item, its danger styling (menu and the bar settings' editor), the handoff engine's
  real-system glue (`close_bar`, `RealCloseEnv`, `stop_with_arg`, `wait_exit`, `EXPLORER_WAIT_TICKS`),
  the `CLOSE_HOST` window message and the `CLOSING` guards. The tray host teardown the bar needs on
  exit stays (`release_host` from `WM_DESTROY`), and a saved `topbar-barmenu.txt` that still names
  `purge` or `close` skips those lines as unknown.
- The bar menu's default breaks follow the shorter catalog (two dividers instead of four), and the
  catalog is 13 items. The opacity row stays and is hidden or removed with the same ✕ chip in the
  bar settings' menu editor as every other row.
- **Clipboard panel (Win+V)**: pinned text entries now survive the bar. They are saved to
  `%APPDATA%\topbar-clipboard-pins.txt` (one entry per line, `\n` / `\r` / `\\` escaped) on every pin
  change, unpin, remove and delete, and are read back when the bar starts. Unpinned history and
  images stay in memory only, and copies a password manager marks private never reach the file (they
  never reached the history). Round-trip tests included.
- **Clipboard panel takes Windows' own history in**: the first time the panel opens, the shell's
  clipboard history (WinRT `Clipboard::GetHistoryItemsAsync`, on a worker thread) is merged into the
  panel — its recent texts appear next to WinRust's own, a copy already in the panel keeps its place
  and its pin, and the shell's history being switched off means a silent no-op. The shell's images
  are not imported: they are streams WinRust would have to decode a second time, and the panel
  already keeps its own. Copies the shell excludes (password managers) never reach the panel.
- The **bar settings window maximizes again**: it was created with `WS_MAXIMIZEBOX` stripped, so its
  title bar had no maximize button and double-clicking the title did nothing; it already re-laid
  itself out on every `WM_SIZE`, so only the style was in the way.

### wintools (Event Viewer)

- Event timestamps follow the system's short-time format: a 12-hour locale shows
  `2026-12-14 1:11:12 PM` instead of the hardcoded `13:11:12`. The date stays ISO.

### rtaskmgr-win32 (Task Manager)

- The **App history** page shows its time column in the user's own time format instead of the
  hardcoded 24-hour `13:11`. The stored history file keeps its sortable 24-hour format.
- **Compressed memory** is read now: the store process is looked up by its real name
  (`MemCompression`) as well as the display name, so the memory page's "In use (compressed)" line
  actually appears instead of staying at 0.
- **Slots used** now counts the SMBIOS type 17 structures (one per physical memory position, empty
  or not) instead of summing the type 16 device counts, which some boards overstate — the row
  matched the real slot count again (the type 16 sum stays as the fallback for tables without any
  type 17, as on some VMs).
- The page once called **"Speed" is "Tinkers" now** — the rows on it are not all speed hacks, and
  the old name said nothing. The page title and the memory hint that points at the page were
  renamed with it (the CPU's own "Speed" readout on the Performance page is untouched).
- The Tinkers page no longer lies after a reinstall: groups whose undo files are gone but whose
  artifacts are still on the system show **"already set, not from here"** instead of a blind Off.
  Detection reads the real state per group — the hosts block marker, the known updater services
  sitting disabled, the Defender exclusion paths in the registry (registry groups were covered by
  `tweaks::already_set` before; these three were not). The markers search has a host test.

### rust-explorer (file manager, Recycle Bin, desktop)

- **Sorting remembers each folder** (patch 1): a column click or a "Sort by" pick stores the folder's
  own column and direction in `%APPDATA%\rust-explorer\folder-sorts.txt` (newest 400 folders kept),
  and a folder opens with the sort it was left in, like Explorer's per-folder views. A folder without
  a line opens with the global default (`sort.txt`).
- **"Set as default sort"** stands in the Sort by menu: the current sort becomes what folders without
  their own remember use, and the per-folder remembers give way to it — the explorer-wide place to
  set defaults the patch list asked for.
- **Sorting by date, type or size interleaves folders and files** the way Explorer does: folders
  first is now only the name sort's rule. The "Folders first" switch takes the rule off the name
  sort as well (unchanged meaning: off = everything mixed). The folders-first tests were rewritten
  for the new rule.
- **"This PC" is back on the desktop**: the desktop keeps it next to the Recycle Bin, named by its
  shell address like the bin's row, with its own icon and localized label, and it opens This PC in
  WinRust's own window. View → "Show This PC" on the desktop switches it off, and Settings →
  Personalization has the same switch ("This PC on the desktop") — the file manager's desktop shows
  it unless the marker stands, which is the other way around from before: the shortcut is kept, not
  removed. This PC rows are not picked up by select-all, copy or drag, like the bin's.
- **The view button works on This PC**: This PC opens as a **grid now** (like Windows' This PC) and
  the toolbar View button, the View menu and Ctrl+Shift+1..6 all switch it — between the grid and
  the details table with the free/total columns. The choice is This PC's own (a marker file of its
  own; folder windows keep their one shared view), and navigation between This PC and folders moves
  the window between the two views cleanly.
- **The sidebar groups fold**: the Quick access heading folds its group (Home, pins, OneDrive, Recycle
  Bin) from its own row, and the This PC row folds its group (drives, "Map network drive", WSL, phones)
  from a chevron on its right; both remember the fold across restarts. The heading and the This PC
  chevron answer the pointer.
- **The sidebar can go away entirely**: the folder menu's new "Navigation pane" switch hides the left
  pane (the saved width comes back with it), and a second switch ("'Map network drive' row") removes
  that row from the pane without touching the rest.
- **The selection highlight spans the whole file bar**: the details row highlight used to be a card
  inset by margins on all sides, so it visibly ended short of the row's own line; it now covers the
  full row band edge to edge, and the hover hit area matches what is drawn.
- **"Show more options" is "System menu" now**, in every language.
- **The system menu no longer fails on machines with slow shell extensions**: it waited at most 4
  seconds for the shell to build it and silently cancelled the whole menu when NVIDIA Control Panel,
  Lock Hunter or an antivirus overlay took longer — exactly the machines whose entries never showed.
  It waits up to 30 seconds now, and Esc still closes the wait at once.
- **The explorer window stays alive while the system menu is up**: the wait pumps mouse-move, cursor
  and key-release messages as well, so the window keeps painting its hovers and keeps the right
  pointer instead of sitting under the menu with a stalled look and a loading cursor.

### rust-settings (Settings)

- **The arrow keys scroll now**: up and down roll the page's rows (two rows per press), the way the
  wheel does. Before, up and down switched pages.
- **Left and right switch tabs** — with or without Tab held (patch 1: they did nothing on a page).
- **A visible scrollbar** stands on the right edge of a page whose rows do not fit. Patch 1 first
  drew its own thin track and thumb with grab-to-drag and click-to-page; upstream shipped the native
  scrollbar (#1470) while this patch was in flight, so the merge withdraws patch 1's copy and keeps
  the native one — one bar per page, driven by the same `scroll` the wheel and the arrows move.
- **The tile hover is one motion now**: the press effect used to snap to 0 the frame the button came
  up — an instant jump tacked onto the end of the smooth hover — and the tile's hit area did not
  match its drawn (lifted and grown) rectangle, so the hover flickered on and off at the tile's edge.
  The press tweens back out now and the hit area follows the drawn tile.
- **The volume slider's knob stays on its track**: its centre travels a radius inside the bar, so at
  0 and 100 % it no longer hangs half off the end, and the drag mapping uses the same inset (test
  updated).
- **The right-click menu page lists what the system really has**: a handler whose COM server (DLL or
  exe under its CLSID) is not on disk any more — registration left behind by an uninstalled program —
  is left out, instead of showing "every possible thing" the registry ever saw.
- **Personalization has a "This PC on the desktop" switch**: it flips the same marker the file
  manager's View menu writes. The desktop picks it up at its next reload.

### topbar (the bar), continued

- **Airplane mode has its own tray icon now**: while airplane mode is on, the network spot in the
  bar draws the same airplane glyph the quick-settings tile uses, instead of reading the turned-off
  radio as "no network".

### common (winrust-common)

- New `times` module: `time_text` (a SYSTEMTIME in the user's short-time format, with or without
  seconds) and `stamp_display` (a stored history stamp shown in the user's time format, date left
  ISO, junk passes through unchanged). Used by the Event Viewer and the App history page.

### Merging upstream (2026-12-23)

- **Upstream main is merged into the patch**: the repo moved about 90 commits while patch 1 was
  being built (the v0.8.8 line, the explorer message refactor, the native settings scrollbar, the
  Ukrainian language, the Windows 7 style). The patch keeps its full feature set on top of it.
- Upstream's Ukrainian translations now stand on every string this patch touches, and the renamed
  strings carry their own: "Tinkers" → «Твікери», "System menu" → «Системне меню», and the memory
  hint's Ukrainian text points at the Tinkers page.
- The two duplicate features the merge would have shipped twice are resolved: the settings page's
  scrollbar stays upstream's native one (patch 1's copy withdrawn), and the bar menu keeps its
  patch-1 shape (no junk row, no close row) against upstream's additions.
- Merge fixes the build surfaced: the settings' `Op::DeskPc` arm had lost its closing braces to the
  merge (upstream's `Op::WinRustNotifyOnly` arm follows it), upstream's new Argus monitor file
  referenced the `CLOSING` static that patch 1 removed with the close-bar machinery (the guard
  loses that term), and the memory hint's Ukrainian text carried a doubled comma.

### Build and release

- Build-gate fixes: the right-click menu page's server-path parser uses `strip_prefix` now (clippy's
  `manual_strip` rule), and the clipboard-history import drops its redundant `unsafe` wrappers and
  builds pins with `then_some` (clippy's `unused_unsafe` and `unnecessary_lazy_evaluations` rules).
  No behavior change.
- Ship-step fix: the workflow's release step catches the "no release yet" 404 with try/catch now —
  pwsh turns that 404 into a terminating error, so the first ever ship failed right after a green
  build.
- The zh-TW label checker's rule that guarded the bar menu's purge row is gone with the row (patch 1
  removed it; the remover stays in the installer, which has its own QA).
- New **patch build workflow** (`.github/workflows/patch-build.yml`): every push to a `patch-*`
  branch runs the full clippy-and-tests gate, builds everything (plugins, payload, installer), and
  ships `plugin-launcher.exe` as a release named after the branch (the tag moves with the branch
  head, so the download link stays) plus a run artifact. Upstream `build.yml` keeps covering main
  and pull requests.
- **Win+I opens main settings** (verified, no change needed): the shortcut chain opens bare
  `ms-settings:`, which maps to the home grid both in WinRust's own settings and in the Windows
  fallback; a Display page can only come from the desktop menu's explicit "Display settings" row.
  The installed build the report came from predates this.

### Still open in this patch (deliberately)

- The This PC drives' context menu stays the two rows it has (open, properties) — the report calls
  it good for now.
- Images from the shell's clipboard history are not imported (streams we would decode twice); texts
  and pins are.
- This PC's grid view is the plain icon grid of the list (name and icon); the per-drive free-space
  text of the details table stays a details-view feature.
- A handler switched off on the right-click menu page stays hidden until menus are built again; the
  page's own "takes effect" row says so.

Cross-check status: the full gate — clippy, the explorer tests and the whole build — runs green on
GitHub's Windows runners on every push (the patch build workflow), and the built
`plugin-launcher.exe` ships as the `patch-1` release for testing. This sandbox cannot run the
`windows` crate (it needs more memory than the machine has), so the Windows build is the checker.
