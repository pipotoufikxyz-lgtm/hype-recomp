//! Interface elements on a picture wider than 4:3.
//!
//! The game places everything on a 640x480 screen. `render` keeps that shape and centres it, so x = 0 and x = 640 are
//! the borders of a 4:3 picture in the middle. This file moves images further out while the game submits them.
use crate::config::cfg;
use crate::glide::g;
use crate::guest::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Centre,
    /// Elements of the left half stick to the left edge, those of the right half to the right edge.
    Corners,
    /// Stretched over the whole width (fades, cinema bars).
    Wide,
    /// Stretched when it covers the whole 4:3 screen, otherwise centred.
    WideIfFull,
    /// Keeps its shape but follows a point of the 3D picture.
    Point,
    /// Moved by `SHIFT` as a whole.
    Moved,
}
static mut PLACE: Place = Place::Centre;
/// Moves 3D elements of the interface (text, item models) along with the image drawn before them; in 640-wide units.
pub static mut SHIFT: f32 = 0.0;
static mut ORIG: [Option<Fun>; 10] = [None; 10];

pub fn install() {
    unsafe {
        for (i, (a, f)) in [(0x40c1f0, panels as Fun), (0x421c90, fade), (0x421e60, bars), (0x421fc0, picture), (0x44ea80, crosshair), (0x47abb0, image), (0x47a9c0, small_image), (0x494790, borders), (0x446890, group), (0x47af10, letter)].into_iter().enumerate() {
            ORIG[i] = Some(hook(a, f));
        }
    }
}
unsafe fn inside(p: Place, i: usize, c: *mut Cpu) {
    let old = PLACE;
    PLACE = p;
    ORIG[i].unwrap()(c);
    PLACE = old;
    SHIFT = 0.0;
}
unsafe extern "C" fn panels(c: *mut Cpu) { inside(if cfg().hud_corners { Place::Corners } else { Place::Centre }, 0, c) }
unsafe extern "C" fn fade(c: *mut Cpu) { inside(Place::Wide, 1, c) }
unsafe extern "C" fn bars(c: *mut Cpu) { inside(Place::Wide, 2, c) }
unsafe extern "C" fn picture(c: *mut Cpu) { inside(Place::WideIfFull, 3, c) }
unsafe extern "C" fn crosshair(c: *mut Cpu) { inside(Place::Point, 4, c) }

unsafe fn arrange(x0: &mut f32, x1: &mut f32) {
    let q = g().squeeze;
    if q > 0.999 || PLACE == Place::Centre { return }
    let mid = (*x0 + *x1) / 2.0;
    let full = x0.min(*x1) < 8.0 && x0.max(*x1) > 632.0;
    let stretch = |x: f32| 320.0 + (x - 320.0) / q;
    match PLACE {
        Place::Corners => {
            let d = if full || (mid - 320.0).abs() < 16.0 { 0.0 } else { 320.0 * (1.0 / q - 1.0) * (mid - 320.0).signum() };
            *x0 += d; *x1 += d; SHIFT = d;
        }
        Place::Point => { let d = stretch(mid) - mid; *x0 += d; *x1 += d }
        Place::Wide => { *x0 = stretch(*x0); *x1 = stretch(*x1) }
        Place::WideIfFull => if full { *x0 = stretch(*x0); *x1 = stretch(*x1) },
        Place::Moved => { *x0 += SHIFT; *x1 += SHIFT }
        Place::Centre => {}
    }
}
unsafe fn place_args(c: *mut Cpu) {
    let e = (*c).esp;
    let (mut a, mut b) = (rf(e + 8), rf(e + 12));
    arrange(&mut a, &mut b);
    wf(e + 8, a);
    wf(e + 12, b);
}
unsafe extern "C" fn image(c: *mut Cpu) { place_args(c); ORIG[5].unwrap()(c) }
unsafe extern "C" fn small_image(c: *mut Cpu) { place_args(c); ORIG[6].unwrap()(c) }
/// Text belongs to the image drawn before it.
unsafe extern "C" fn letter(c: *mut Cpu) {
    if matches!(PLACE, Place::Corners | Place::Moved) {
        let e = (*c).esp;
        wf(e + 8, rf(e + 8) + SHIFT);
        wf(e + 12, rf(e + 12) + SHIFT);
    }
    ORIG[9].unwrap()(c)
}
/// Images moved out of the 4:3 area must not be cut off at its borders.
unsafe extern "C" fn borders(c: *mut Cpu) {
    // the game stops one pixel short of 640x480, which would leave a black line at the right and the bottom
    let e = (*c).esp;
    if std::env::var("HYPE_DEBUGHUD").is_ok() { crate::note!("borders {} {} {} {}", rf(e + 4), rf(e + 8), rf(e + 12), rf(e + 16)) }
    // (centred pictures keep it: their last column holds bits of other pictures)
    if rf(e + 8) == 639.0 && (crate::engine::playing() || PLACE != Place::Centre) { wf(e + 8, 640.0) }
    if rf(e + 16) == 479.0 { wf(e + 16, 480.0) }
    let q = g().squeeze;
    if PLACE != Place::Centre && q < 0.999 {
        let e = (*c).esp;
        wf(e + 4, 320.0 - 320.0 / q);
        wf(e + 8, 320.0 + 320.0 / q);
    }
    ORIG[7].unwrap()(c)
}
/// Counters and the like that level scripts put on the screen: a group belongs to a corner when all of it is on one side.
unsafe extern "C" fn group(c: *mut Cpu) {
    let q = g().squeeze;
    let o = arg(c, 0);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let mut e = r32(o + 0xd0);
    while e != 0 {
        let i = r32(e + 0xcc);
        if i != 0 && r8(e + 200) != 0 { for k in [0xcc, 0xd4] { lo = lo.min(rf(i + k)); hi = hi.max(rf(i + k)) } }
        e = r32(e + 0xdc);
    }
    let mut e = r32(o + 0xdc);
    while e != 0 { lo = lo.min(rf(e + 0x108)); hi = hi.max(rf(e + 0x108)); e = r32(e + 0x110) }
    let side = if lo > 352.0 { 1.0 } else if hi < 288.0 { -1.0 } else { 0.0 };
    if std::env::var_os("HYPE_DEBUGHUD").is_some() { crate::note!("script group {lo}..{hi}") }
    if side == 0.0 || q > 0.999 || !cfg().hud_corners || lo > hi { ORIG[8].unwrap()(c); return }
    SHIFT = 320.0 * (1.0 / q - 1.0) * side;
    inside(Place::Moved, 8, c);
}
