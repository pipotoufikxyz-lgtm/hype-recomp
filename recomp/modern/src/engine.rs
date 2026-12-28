//! Hooks into the game engine: frame loop, projection, interface pass.
use crate::glide::{g, Space};
use crate::hud;
use crate::guest::*;
use crate::render::{self, Cmd, Vtx};
use crate::{camera, interp, pace, pad};

// engine variables
pub const DEVICE: u32 = 0x754b00; // i16 device handle
pub const VIEW_WORLD: u32 = 0x754b02; // i16 viewport of the 3D world
pub const VIEW_UI: u32 = 0x754b70; // i16 viewport of the interface
pub const WORLD_ATTR: u32 = 0x754b04;
pub const DT: u32 = 0x754ab4; // ms of the current step
pub const DT2: u32 = 0x754af8;
pub const MODE: u32 = 0x754420; // 9 = playing
pub const TIMER: u32 = 0x754aac; // the game's main timer
pub const LIMIT: u32 = 0x5e8938;

static mut ORIG: [Option<Fun>; 16] = [None; 16];
macro_rules! orig { ($i:expr, $c:expr) => { (*std::ptr::addr_of!(ORIG[$i])).unwrap()($c) } }
/// Set while the game shows its picture from inside its main frame function, where extra pictures can be drawn.
static mut IN_FRAME: *mut Cpu = std::ptr::null_mut();
struct Ui { cmds: Vec<Cmd>, verts: Vec<Vtx> }
static mut UI: Ui = Ui { cmds: Vec::new(), verts: Vec::new() };
fn ui() -> &'static mut Ui { unsafe { &mut *std::ptr::addr_of_mut!(UI) } }

pub fn install() {
    unsafe {
        ORIG[0] = Some(hook(0x44a1e0, frame));
        ORIG[1] = Some(hook(0x44a670, frame_end));
        ORIG[2] = Some(hook(0x476180, flip));
        ORIG[3] = Some(hook(0x428200, interface));
        ORIG[4] = Some(hook(0x485400, adjust_camera));
        hook(0x493480, project_list);
        hook(0x4935b0, project_one);
        ORIG[7] = Some(hook(0x501ce0, read_timer));
        ORIG[9] = Some(hook(0x4a5ad0, read_input));
        hud::install();
        crate::movie::install();
        w32(LIMIT, 1000); // the game's own limiter; pace.rs does the timing
    }
}

unsafe extern "C" fn frame(c: *mut Cpu) {
    pace::p().tick();
    orig!(0, c);
}
unsafe extern "C" fn flip(c: *mut Cpu) {
    let r = ret_addr(c);
    if r > 0x44a1e0 && r < 0x44a670 { IN_FRAME = c }
    orig!(2, c);
    IN_FRAME = std::ptr::null_mut();
}
/// The game wants its finished picture shown.
pub unsafe fn swap() {
    let p = pace::p();
    let c = IN_FRAME;
    if c.is_null() {
        p.show();
        p.tick_ui();
        interp::forget();
        g().space = Space::Ui;
        return;
    }
    let plan = p.plan();
    interp::capture();
    let n = plan.len();
    let (dt, dt2) = (r32(DT), r32(DT2));
    for (i, a) in plan.iter().enumerate() {
        p.show();
        interp::apply(*a);
        camera::apply(c, *a);
        g().space = Space::World;
        if i + 1 < n {
            // effects that advance while being drawn must not advance here
            w32(DT, 0);
            w32(DT2, 0);
            draw_world(c);
            w32(DT, dt);
            w32(DT2, dt2);
            replay_ui();
        }
    }
    // the game now draws the last picture of this step itself
}
/// The drawing half of the game's frame function.
unsafe fn draw_world(c: *mut Cpu) {
    let keep = *c;
    let (dev, view, view_ui) = (r16(DEVICE) as u32, r16(VIEW_WORLD) as u32, r16(VIEW_UI) as u32);
    call(c, 0x4e3ba0, &[]); // shadows are counted per picture
    call(c, 0x4751c0, &[dev, view_ui, 3]);
    call(c, 0x480490, &[]);
    with_scratch(c, 32, |t| {
        call(c, 0x475d90, &[dev, view, WORLD_ATTR, t]);
        if r8(0x610d34) != 0 {
            identity(c);
            let cam = call(c, 0x43da90, &[1]);
            let sect = call(c, 0x447f90, &[r32(r32(cam + 4) + 0x28)]);
            call(c, 0x42edb0, &[WORLD_ATTR, sect]);
        }
        let cam = call(c, 0x43da90, &[1]);
        call(c, 0x4bb390, &[r32(cam + 0x24), t + 8]);
        let sect = call(c, 0x447f90, &[r32(r32(cam + 4) + 0x28)]);
        call(c, 0x4e2720, &[t + 8, dev, view, WORLD_ATTR, sect, r32(0x754aa0)]);
        let fx = r32(0x756e88);
        if fx != 0 { call(c, 0x4522c0, &[fx]); }
    });
    call(c, 0x4804f0, &[WORLD_ATTR]);
    call(c, 0x475ea0, &[dev, view]);
    *c = keep;
}
unsafe fn identity(c: *mut Cpu) {
    let m = r32(0x8d5640);
    call(c, 0x4b93b0, &[m]);
    w32(0x71521c, 1);
    w32(0x715218, m);
    w32(0x8d5638, m);
}
unsafe extern "C" fn frame_end(c: *mut Cpu) {
    orig!(1, c);
    interp::restore();
    camera::restore();
}
unsafe extern "C" fn interface(c: *mut Cpu) {
    let g = g();
    g.space = Space::Ui;
    g.cmds.push(Cmd::Clear { color: None, depth: None }); // a boundary, so the recording starts with its own batch
    let (a, b) = (g.cmds.len(), g.verts.len());
    orig!(3, c);
    let u = ui();
    u.cmds.clear();
    u.verts.clear();
    if b > g.verts.len() || a > g.cmds.len() { return }
    u.verts.extend_from_slice(&g.verts[b..]);
    for q in &g.cmds[a..] {
        u.cmds.push(match q { Cmd::Draw(d) => { let mut d = *d; d.first -= b as u32; Cmd::Draw(d) } o => *o });
    }
}
fn replay_ui() {
    let (g, u) = (g(), ui());
    let b = g.verts.len() as u32;
    g.verts.extend_from_slice(&u.verts);
    for q in &u.cmds { g.cmds.push(match q { Cmd::Draw(d) => { let mut d = *d; d.first += b; Cmd::Draw(d) } o => *o }) }
}

/// Keep the vertical view of a 4:3 screen and show more to the left and right.
unsafe extern "C" fn adjust_camera(c: *mut Cpu) {
    let k = render::aspect() / (4.0 / 3.0);
    let cam = arg(c, 2);
    if k < 1.001 || cam == 0 || arg(c, 1) as u16 != r16(VIEW_WORLD) || r32(cam + 8) != 0x67 { orig!(4, c); return }
    let keep = *c;
    let args = [arg(c, 0), arg(c, 1), cam];
    let fov = rf(cam + 0x64);
    let run = |f: f32| {
        wf(cam + 0x64, f);
        *c = keep;
        for (i, a) in args.iter().enumerate() { w32(keep.esp - 12 + 4 * i as u32, *a) }
        w32(keep.esp - 16, 0xDEAD_0004);
        (*c).esp = keep.esp - 16;
        orig!(4, c);
    };
    // the original derives the upper and lower limits from the horizontal angle: take those from the unchanged angle
    run(fov);
    let fov_y = rf(cam + 0x68);
    let vertical: Vec<u32> = (0xb8..0xd8).step_by(4).map(|o| r32(cam + o)).collect();
    run(2.0 * (k * (fov * 0.5).tan()).atan());
    for (i, o) in (0xb8..0xd8).step_by(4).enumerate() { w32(cam + o, vertical[i]) }
    wf(cam + 0x7c, rf(cam + 0x7c) * k);
    wf(cam + 0x64, fov);
    wf(cam + 0x68, fov_y);
    *c = keep;
    leave(c, 0);
}
/// The original divides through a 1024-entry table, which makes geometry wobble at high resolution.
#[inline(always)]
unsafe fn project(cam: u32, p: *const f32, o: *mut f32) {
    let near = rf(cam + 0x6c);
    let (x, y, z) = (*p, *p.add(1), *p.add(2));
    if near > z || z.is_nan() { return }
    if r32(cam + 8) >= 0x66 {
        let i = 1.0 / z;
        let f = rf(cam + 0x74) * i;
        *o = rf(cam + 0x78) * x * f + rf(cam + 0x84) + hud::SHIFT;
        *o.add(1) = rf(cam + 0x7c) * y * f + rf(cam + 0x88);
        *o.add(2) = near * i;
    } else {
        *o = rf(cam + 0x78) * x + rf(cam + 0x84);
        *o.add(1) = rf(cam + 0x7c) * y + rf(cam + 0x88);
        *o.add(2) = 1.0;
    }
}
unsafe extern "C" fn project_list(c: *mut Cpu) {
    let (cam, n, src, dst) = (arg(c, 0), arg(c, 1) as i32, arg(c, 2), arg(c, 3));
    for i in 0..n.max(0) as u32 { project(cam, (src + 16 * i) as *const f32, (dst + 16 * i) as *mut f32) }
    leave(c, 0);
}
unsafe extern "C" fn project_one(c: *mut Cpu) {
    project(arg(c, 0), arg(c, 1) as *const f32, arg(c, 2) as *mut f32);
    leave(c, 0);
}
/// The game's main timer follows the even 60 Hz clock; all other timers stay real.
unsafe extern "C" fn read_timer(c: *mut Cpu) {
    let (t, out) = (arg(c, 0), arg(c, 1));
    orig!(7, c);
    if t as u16 == r16(TIMER) && out != 0 { w32(out, pace::p().clock as u32) }
}
unsafe extern "C" fn read_input(c: *mut Cpu) {
    pad::poll(c);
    orig!(9, c);
}
pub fn playing() -> bool { unsafe { r8(MODE) == 9 } }
