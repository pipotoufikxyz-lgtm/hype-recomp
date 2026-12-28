//! Camera of the drawn picture: smooth between steps of logic, and turned around the hero with the right stick.
use crate::engine::*;
use crate::guest::*;
use crate::interp::{blend3, f, lerp, M};
use crate::{config::cfg, note, pad};

struct Cam { gli: u32, cur: M, prev: Option<M>, so_m: u32, so_v: M, active: bool,
    free: Orbit, free_prev: Orbit }
/// Free camera: angles added to the game's camera and how far it stands (1 = as the game wants).
#[derive(Clone, Copy, Default)]
struct Orbit { yaw: f32, pitch: f32, near: f32, on: bool, idle: u32 }
static mut C: Option<Cam> = None;
fn st() -> &'static mut Cam { unsafe { (*std::ptr::addr_of_mut!(C)).get_or_insert_with(|| Cam { gli: 0, cur: [0; 22], prev: None, so_m: 0, so_v: [0; 22], active: false, free: Orbit { near: 1.0, ..Default::default() }, free_prev: Orbit { near: 1.0, ..Default::default() } }) } }

/// Position of the eye for a view matrix (world to eye).
fn eye(v: &M) -> [f32; 3] {
    let t = [f(v[1]), f(v[2]), f(v[3])];
    std::array::from_fn(|r| -(0..3).map(|k| f(v[13 + r * 3 + k]) * t[k]).sum::<f32>())
}
fn with_eye(mut v: M, p: [f32; 3]) -> M {
    for k in 0..3 { v[1 + k] = (-(0..3).map(|r| f(v[13 + r * 3 + k]) * p[r]).sum::<f32>()).to_bits() }
    v
}
/// Put the camera where it belongs at `t` between the previous (0) and the current (1) step.
pub unsafe fn apply(c: *mut Cpu, t: f32) {
    let s = st();
    if !s.active {
        // first picture of this step: read the camera the game just set
        let keep = *c;
        let gli = with_scratch(c, 16, |p| { w32(p, 0); call(c, 0x4853c0, &[r16(DEVICE) as u32, r16(VIEW_WORLD) as u32, p]); r32(p) });
        let so = call(c, 0x43da90, &[1]);
        *c = keep;
        if gli == 0 { return }
        let v = *((gli + 0xc) as *const M);
        s.prev = if s.gli == gli { Some(s.cur) } else { None };
        s.gli = gli;
        s.cur = v;
        s.active = true;
        s.so_m = if so != 0 { r32(so + 0x24) } else { 0 };
        if s.so_m != 0 { s.so_v = *(s.so_m as *const M) }
        if let Some(p) = s.prev {
            let (a, b) = (eye(&p), eye(&s.cur));
            let d: f32 = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum();
            let turn = (0..3).map(|r| (0..3).map(|k| f(p[13 + r * 3 + k]) * f(s.cur[13 + r * 3 + k])).sum::<f32>()).fold(1.0f32, f32::min);
            if d > 2.25 || turn < 0.93 { s.prev = None } // a cut, not a movement
        }
        s.step(c);
    }
    let mut v = s.cur;
    if let Some(p) = s.prev {
        if t < 0.9999 {
            blend3(&p[4..13], &s.cur[4..13], t, &mut v[4..13]);
            blend3(&p[13..22], &s.cur[13..22], t, &mut v[13..22]);
            let (a, b) = (eye(&p), eye(&s.cur));
            v = with_eye(v, std::array::from_fn(|k| lerp(a[k], b[k], t)));
        }
    }
    s.orbit(&mut v, t);
    *((s.gli + 0xc) as *mut M) = v;
    if s.so_m != 0 { let e = eye(&v); for k in 0..3 { wf(s.so_m + 4 + 4 * k as u32, e[k]) } }
}
pub unsafe fn restore() {
    let s = st();
    if !s.active { return }
    s.active = false;
    *((s.gli + 0xc) as *mut M) = s.cur;
    if s.so_m != 0 { *(s.so_m as *mut M) = s.so_v }
}

/// Position of the hero's chest in the picture being drawn.
unsafe fn hero() -> Option<[f32; 3]> {
    let so = r32(0x7543d8);
    if so == 0 || r32(so + 0x24) == 0 { return None }
    let m = r32(so + 0x24);
    Some([rf(m + 4), rf(m + 8), rf(m + 12) + HEIGHT])
}
const HEIGHT: f32 = 1.2;
type V3 = [f32; 3];
fn sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn mad(a: V3, b: V3, k: f32) -> V3 { [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k] }
fn len(a: V3) -> f32 { (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt() }
/// Rotation around the vertical axis by `yaw`, then up by `up` as seen from direction `d`.
fn turn(d: V3, yaw: f32, up: f32) -> [V3; 3] {
    let (s, c) = yaw.sin_cos();
    let h = [c * d[0] - s * d[1], s * d[0] + c * d[1]];
    let l = (h[0] * h[0] + h[1] * h[1]).sqrt().max(1e-6);
    let a = [h[1] / l, -h[0] / l, 0.0]; // horizontal axis that lifts d
    let (s2, c2) = up.sin_cos();
    let k = 1.0 - c2;
    let q = [[c2 + a[0] * a[0] * k, a[0] * a[1] * k, a[1] * s2], [a[0] * a[1] * k, c2 + a[1] * a[1] * k, -a[0] * s2], [-a[1] * s2, a[0] * s2, c2]];
    let z = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|n| q[i][n] * z[n][j]).sum()))
}
fn mul(r: &[V3; 3], v: V3) -> V3 { std::array::from_fn(|i| (0..3).map(|j| r[i][j] * v[j]).sum()) }
fn limited(el: f32, add: f32) -> f32 { (el + add).clamp((-0.30f32).min(el), 1.25f32.max(el)) - el }

/// The name of the current level starts with these letters.
unsafe fn in_level(s: &[u8]) -> bool { s.iter().enumerate().all(|(i, b)| r8(0x754421 + i as u32).to_ascii_lowercase() == *b) }
impl Cam {
    /// Once per step of logic: move the free camera with the stick and keep it out of walls.
    unsafe fn step(&mut self, c: *mut Cpu) {
        self.free_prev = self.free;
        let p = pad::p();
        let cinema = r8(0x6107fc) != 0;
        // on the dragon the clouds are only a sheet: from other sides their edge would show
        let flying = in_level(b"ciel");
        if std::env::var_os("HYPE_DEBUGCAM").is_some() && p.look.0 != 0.0 { let n = |a: u32| std::ffi::CStr::from_ptr(a as *const i8).to_string_lossy().into_owned(); note!("levels {} | {} | {} | {} flying {flying}", n(0x754421), n(0x754525), n(0x754629), n(0x754935)) }
        let Some(hero) = hero() else { self.free = Orbit { near: 1.0, ..Default::default() }; return };
        let d = sub(eye(&self.cur), hero);
        let l = len(d);
        let f = &mut self.free;
        if !cfg().free_camera || cinema || flying || !playing() || l < 1.0 || l > 25.0 {
            // scenes, first person and distant fixed cameras belong to the game
            *f = Orbit { near: 1.0, ..Default::default() };
            self.free_prev = *f;
            return;
        }
        let (x, y) = p.look;
        if x != 0.0 || y != 0.0 {
            let k = 3.0 / 60.0;
            f.yaw += -x * x.abs() * k * cfg().cam_x * if cfg().cam_invert_x { -1.0 } else { 1.0 };
            f.pitch += -y * y.abs() * k * 0.7 * cfg().cam_y * if cfg().cam_invert_y { -1.0 } else { 1.0 };
            f.on = true; f.idle = 0;
        } else { f.idle += 1 }
        if !f.on { return }
        let el = (d[2] / l).asin();
        f.pitch = limited(el, f.pitch);
        let tau = std::f32::consts::TAU;
        let wrap = (f.yaw / tau).round() * tau;
        f.yaw -= wrap; self.free_prev.yaw -= wrap;
        if p.center { f.idle = 100_000 }
        // walking on brings the camera back behind the hero
        let back = if f.idle >= 100_000 { 0.16 } else if p.moving && f.idle > 40 && cfg().cam_return { 0.03 } else { 0.0 };
        if back > 0.0 {
            f.yaw *= 1.0 - back; f.pitch *= 1.0 - back;
            if f.yaw.abs() < 0.004 && f.pitch.abs() < 0.004 && f.near > 0.995 { *f = Orbit { near: 1.0, ..Default::default() }; return }
        }
        // walls between the hero and the new place
        let r = turn(d, f.yaw, f.pitch);
        let far = mul(&r, d);
        let mut free = 1.0;
        if f.yaw.abs() + f.pitch.abs() > 0.02 {
            let reach = 1.0 + 0.35 / l;
            if blocked(c, hero, mad(hero, far, reach)) {
                let (mut lo, mut hi) = (0.0, reach);
                for _ in 0..6 { let m = (lo + hi) / 2.0; if blocked(c, hero, mad(hero, far, m)) { hi = m } else { lo = m } }
                free = (lo - 0.35 / l).max(0.7 / l).min(1.0);
            }
        }
        // in quickly, out slowly
        self.free.near = if free < self.free.near { free } else { self.free.near + (free - self.free.near) * 0.08 };
        if free < self.free_prev.near { self.free_prev.near = self.free_prev.near.min(free + 0.15) }
        if self.free.idle == 0 && std::env::var_os("HYPE_DEBUGCAM").is_some() { note!("camera: hero {hero:.2?} offset {d:.2?} yaw {:.2} pitch {:.2} distance {:.2}", self.free.yaw, self.free.pitch, self.free.near) }
    }
    /// Turn the camera of the picture being drawn around the hero.
    unsafe fn orbit(&self, v: &mut M, t: f32) {
        let (a, b) = (&self.free_prev, &self.free);
        if !a.on && !b.on { return }
        let (yaw, pitch, near) = (lerp(a.yaw, b.yaw, t), lerp(a.pitch, b.pitch, t), lerp(a.near, b.near, t));
        let Some(hero) = hero() else { return };
        let d = sub(eye(v), hero);
        let el = (d[2] / len(d).max(1e-6)).clamp(-1.0, 1.0).asin();
        let r = turn(d, yaw, limited(el, pitch));
        for base in [4, 13] {
            for k in 0..3 {
                let axis = mul(&r, std::array::from_fn(|i| f(v[base + i * 3 + k])));
                for i in 0..3 { v[base + i * 3 + k] = axis[i].to_bits() }
            }
        }
        *v = with_eye(*v, mad(hero, mul(&r, d), near));
    }
}
/// Is there level geometry between two points? Asks the same function as the game's own camera.
unsafe fn blocked(c: *mut Cpu, a: V3, b: V3) -> bool {
    let keep = *c;
    let hit = with_scratch(c, 64, |m| {
        let line = |m: u32, a: V3, b: V3| for k in 0..3 { let o = 4 * k as u32; wf(m + o, a[k]); wf(m + 12 + o, b[k]); wf(m + 24 + o, b[k] - a[k]) };
        let test = |c: *mut Cpu, sector: u32| { if sector == 0 { return false } line(m, a, b); if call(c, 0x4ff230, &[m, m + 12, m + 24, sector]) & 255 != 0 { return true } line(m, b, a); call(c, 0x4ff230, &[m, m + 12, m + 24, sector]) & 255 != 0 };
        let sector_of = |c: *mut Cpu, so: u32| if so == 0 { 0 } else { call(c, 0x447f90, &[r32(r32(so + 4) + 0x28)]) };
        let home = sector_of(c, r32(0x7543d8));
        let cam_so = call(c, 0x43da90, &[1]);
        let cam = sector_of(c, cam_so);
        if test(c, home) || (cam != home && test(c, cam)) { return true }
        if home == 0 { return false }
        let mut n = call(c, 0x4e0850, &[home]);
        while n != 0 {
            let s = call(c, 0x4e06a0, &[n]);
            if s != cam && s != home && s != 0 && call(c, 0x4dda60, &[r32(s + 4)]) & 2 != 0 && test(c, s) { return true }
            n = call(c, 0x4e0860, &[n]);
        }
        false
    });
    *c = keep;
    hit
}
