//! Access to the recompiled game: its memory, its functions, and the switches that let this module take functions over.
use std::ffi::CString;

/// Same layout as `CPU` in recomp/runtime/rt.h.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cpu {
    pub eax: u32, pub ecx: u32, pub edx: u32, pub ebx: u32,
    pub esp: u32, pub ebp: u32, pub esi: u32, pub edi: u32,
    pub hsp: u32, pub tgt: u32, pub hfl: u32, pub pad: u32,
    pub hf: f64,
    pub st: [f64; 8],
    pub top: u32, pub cc: u32, pub cw: u32, pub rsp: u32,
    pub depth: i32, pub fuel: i32,
    pub fs: u32, pub efl: u32,
}
pub type Fun = unsafe extern "C" fn(*mut Cpu);

#[repr(C)]
pub struct Hook { addr: u32, orig: Fun, now: *mut Option<Fun> }

/// Filled in by runtime.c.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Api {
    pub size: u32,
    pub icall: unsafe extern "C" fn(*mut Cpu, u32),
    pub hooks: *const Hook,
    pub n_hooks: i32,
    pub log: unsafe extern "C" fn(*const i8),
    pub ini: *const i8,
    pub testing: i32,
    pub game_frames: *const u32,
    /// Set while something other than the game's frames is shown on purpose.
    pub busy: *mut i32,
}

static mut API: Option<Api> = None;
pub fn api() -> &'static Api { unsafe { (*std::ptr::addr_of!(API)).as_ref().expect("module not started") } }
pub unsafe fn set_api(a: *const Api) { API = Some(*a); }

pub fn log(s: &str) {
    if let Ok(c) = CString::new(s) { unsafe { (api().log)(c.as_ptr()) } }
}
#[macro_export]
macro_rules! note { ($($t:tt)*) => { $crate::guest::log(&format!($($t)*)) } }

#[inline(always)] pub unsafe fn r8(a: u32) -> u8 { *(a as *const u8) }
#[inline(always)] pub unsafe fn r16(a: u32) -> u16 { (a as *const u16).read_unaligned() }
#[inline(always)] pub unsafe fn r32(a: u32) -> u32 { (a as *const u32).read_unaligned() }
#[inline(always)] pub unsafe fn rf(a: u32) -> f32 { (a as *const f32).read_unaligned() }
#[inline(always)] pub unsafe fn w8(a: u32, v: u8) { *(a as *mut u8) = v }
#[inline(always)] pub unsafe fn w32(a: u32, v: u32) { (a as *mut u32).write_unaligned(v) }
#[inline(always)] pub unsafe fn wf(a: u32, v: f32) { (a as *mut f32).write_unaligned(v) }

/// Argument `n` (0-based) of the game function a hook was called for.
#[inline(always)] pub unsafe fn arg(c: *mut Cpu, n: u32) -> u32 { r32((*c).esp + 4 + 4 * n) }
#[inline(always)] pub unsafe fn ret_addr(c: *mut Cpu) -> u32 { r32((*c).esp) }
/// Leave a hooked function; `pop` is the number of arguments the callee removes (0 for cdecl).
#[inline(always)] pub unsafe fn leave(c: *mut Cpu, pop: u32) { (*c).esp += 4 + 4 * pop }

/// Call a game function by address with cdecl or stdcall arguments.
pub unsafe fn call(c: *mut Cpu, addr: u32, args: &[u32]) -> u32 {
    let sp = (*c).esp;
    let mut e = sp;
    for a in args.iter().rev() { e -= 4; w32(e, *a); }
    e -= 4;
    w32(e, 0xDEAD_0003);
    (*c).esp = e;
    (api().icall)(c, addr);
    (*c).esp = sp;
    (*c).eax
}
fn find(addr: u32) -> &'static Hook {
    let a = api();
    unsafe { std::slice::from_raw_parts(a.hooks, a.n_hooks as usize) }.iter().find(|h| h.addr == addr)
        .unwrap_or_else(|| { note!("STOP: {addr:x} is not in hooks.txt"); std::process::abort() })
}
/// The translated original of a hooked function.
pub fn original(addr: u32) -> Fun { find(addr).orig }
pub fn hook(addr: u32, f: Fun) -> Fun {
    let h = find(addr);
    unsafe { *h.now = Some(f) };
    h.orig
}
/// A small piece of scratch memory below the game's current stack, for passing structures to game functions.
pub unsafe fn with_scratch<T>(c: *mut Cpu, bytes: u32, f: impl FnOnce(u32) -> T) -> T {
    let sp = (*c).esp;
    let e = (sp - bytes) & !15;
    (*c).esp = e;
    let r = f(e);
    (*c).esp = sp;
    r
}
