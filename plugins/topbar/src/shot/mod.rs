//! topbar: shot (split out of main.rs; shares its items through `super::*`).
use super::*;
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;


mod capture;
mod upload;
mod notice;
mod editor;

pub(crate) use capture::{screenshot, window_name, cfg_file, cfg, folder, save_bitmap, copy_bitmap, encode};
pub(crate) use upload::{upload_notice, clip_notice, rec_notice, screenshot_notice, say};
pub(crate) use notice::{NoticeBtn, success, notice_on, forget_notice, notice_video, notice_sel_path, notice_data, notice_remaining, notice_tick, notice_click, notice_btn};
pub(crate) use editor::{open_editor, edit, editor_class};
use notice::{notice};
