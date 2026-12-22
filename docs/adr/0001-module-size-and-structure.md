# ADR-0001: Module Size and Structure

Status: Accepted
Date: 2026-12-23

## Context

Several crates in WinRust have accumulated large monolithic files (for example, `plugins/topbar/src/fly.rs` at ~2,900 lines, `plugins/topbar/src/settings.rs` at ~2,500 lines, and `plugins/topbar/src/main.rs` at ~2,400 lines) alongside dozens of flat sibling modules in `plugins/topbar/src/`. Mixing Win32 window procedures, rendering, state management, persistence, and feature logic in single large files makes changes hard to reason about, review, test, and bisect.

## Decision

1. **300-line file ceiling**: New and refactored Rust source files must stay at or below **300 lines** (excluding inline `#[cfg(test)]` test blocks), unless covered by an explicit exception below.
2. **Split at real seams (deep modules)**: Break large files into cohesive modules with small interfaces and local state. Avoid shallow pass-through wrappers or mechanically chopping a single function across files just to hit a line count.
3. **Group features into submodules**: When a feature spans multiple files (for example, `settings/`, `fly/`, `clip/`, `rec/`, `tray/`), place them under a dedicated subdirectory with `mod.rs` (or a thin root module) instead of adding flat files to `src/`. Keep `main.rs` focused on module wiring, shared types/state, and startup/entry point.
4. **Explicit exceptions**: Files may exceed 300 lines only when they are:
   - Static or generated data tables (such as `plugins/topbar/src/emoji_data.rs`, `plugins/topbar/src/emoji_tw.rs`, or `common/src/tables.rs`).
   - Cohesive lookup tables, FFI/Win32 struct definitions, `unsafe` handle/resource-ownership pairs (`HANDLE`/`HWND`/`HDC`/`HGDIOBJ` paired with their cleanup or `Drop`), or single-purpose glue where splitting would obscure control flow or widen `pub(crate)` visibility unnecessarily.
5. **Preserve UI-independent pure modules**: Pure logic that does not require Win32 calls (layout math, hit-testing, matching rules, parsing, serialization) belongs in small submodules with unit tests so it can be verified independently of Windows UI state.

## Consequences

- Existing monoliths will be refactored incrementally into focused submodules, starting with `plugins/topbar`, without requiring unrelated PRs to rewrite untouched legacy files.
- Reviews and `git bisect` become faster because each module owns one responsibility.
- Any new or refactored file over 300 lines must fit one of the explicit exceptions above rather than growing into a general-purpose monolith.
