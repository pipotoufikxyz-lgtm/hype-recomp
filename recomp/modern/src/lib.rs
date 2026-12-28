//! Modern features for the recompiled Hype: The Time Quest. runtime.c loads this module and hands it the game.
#![allow(static_mut_refs)]
pub mod camera;
pub mod config;
pub mod engine;
pub mod glide;
#[macro_use]
pub mod guest;
pub mod hud;
pub mod interp;
pub mod movie;
pub mod pace;
pub mod pad;
pub mod render;
use std::ffi::{c_char, CStr};

/// Called once before the game starts.
#[no_mangle]
pub unsafe extern "C" fn modern_start(a: *const guest::Api) -> i32 {
    if (*a).size as usize != std::mem::size_of::<guest::Api>() { return 0 }
    guest::set_api(a);
    std::panic::set_hook(Box::new(|i| note!("STOP: {i}")));
    config::load(&CStr::from_ptr(guest::api().ini).to_string_lossy());
    let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    engine::install();
    note!("hype_modern {} started", env!("CARGO_PKG_VERSION"));
    1
}
/// Replacement for a function of glide3x.dll.
#[no_mangle]
pub unsafe extern "C" fn modern_glide(name: *const c_char) -> u32 { glide::lookup_c(name) }
/// The game read the keyboard: 256 bytes, 0x80 = held.
#[no_mangle]
pub unsafe extern "C" fn modern_keys(state: *mut u8) { movie::see(state); pad::keys(state) }
/// Save the next picture as a PNG file.
#[no_mangle]
pub unsafe extern "C" fn modern_shot(path: *const c_char) { render::capture(&CStr::from_ptr(path).to_string_lossy()) }
