//! Liquid Glass for the macOS style, drawn by rust-glass (vendor/rust-glass, MIT or Apache-2.0).
//!
//! rust-glass bends, blurs and lights whatever is drawn below its glass, inside its own frame. A shell's glass sits over
//! the desktop, so each surface (the dock, Start, menus, panels) is made like this:
//!
//! 1. The screen behind the window is copied, once: when the surface appears, and for the dock again only when what is
//!    behind it changed (the wallpaper, a window dragged under it). Never while painting a frame.
//! 2. A worker thread that owns the GPU draws that copy as the backdrop and a glass shape over it, off screen, and
//!    hands back the pixels. The GPU starts in the background: until it is ready, surfaces are a plain fill.
//! 3. The result is kept with its rounded corners cut in (soft edges, no rim, no shadow). A frame then costs one copy
//!    of that picture; the bar paints its icons and text over it with GDI as before.
//! 4. The frame is shown as a layered window with per-pixel alpha. Fills are solid: a highlight is exactly its colour.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rust_glass::headless::Headless;
use rust_glass::prelude::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Which glass a surface is made of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Mat {
    /// The dock: clear enough to see the wallpaper through.
    Bar,
    /// Start, menus and panels: thicker, so text over busy windows stays legible.
    Panel,
    /// Small labels over the dock: a plain fill, no glass (they come and go with the pointer).
    Label,
}


mod capture;
mod fade;
mod gpu;
mod surface;
mod tilt_fill;
#[cfg(test)]
mod liquid_tests;

/// Optional output path for saving the rendered surface frame (`--picture`).
pub(crate) static PICTURE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub(crate) use capture::{aside, forget, home, note, refresh};
pub(crate) use gpu::{ready, warm};
pub(crate) use surface::{base, finish, present};
pub(crate) use tilt_fill::{Span, adopt, fill, frame, release, tilt};
