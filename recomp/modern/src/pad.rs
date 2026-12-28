//! Xbox-style gamepads. Buttons press whatever key the player assigned to an action in the game's own options.
use crate::config::cfg;
use crate::guest::*;
use crate::{engine, render};
use std::collections::HashMap;
use windows::core::{s, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct State { packet: u32, buttons: u16, lt: u8, rt: u8, lx: i16, ly: i16, rx: i16, ry: i16 }
type GetState = unsafe extern "system" fn(u32, *mut State) -> u32;
type SetState = unsafe extern "system" fn(u32, *const [u16; 2]) -> u32;

/// name in the settings file, button bit, action while playing
const BUTTONS: [(&str, u16, &str); 14] = [
    ("up", 0x0001, "map"), ("down", 0x0002, "life_and_magic_potion"), ("left", 0x0004, "life_potion"), ("right", 0x0008, "magic_potion"),
    ("start", 0x0010, "menu"), ("back", 0x0020, "skip_cinema"), ("ls", 0x0040, "look"), ("rs", 0x0080, "center_camera"),
    ("lb", 0x0100, "shield"), ("rb", 0x0200, "next_magic"),
    ("a", 0x1000, "jump"), ("b", 0x2000, "magic"), ("x", 0x4000, "action"), ("y", 0x8000, "inventory"),
];
const TRIGGERS: [(&str, &str); 2] = [("lt", "strafe"), ("rt", "weapon")];
/// action name -> name of the control in the game
fn control(a: &str) -> &'static str {
    match a {
        "up" => "Up_Key", "down" => "Down_Key", "left" => "Left_Key", "right" => "Right_Key", "run" => "SpeedUp_Key", "always_run" => "AlwaysRun_Key",
        "action" => "Action_Key", "jump" => "Jump_Key", "shield" => "Shield_Key", "magic" => "Magic_Key", "next_magic" => "ScrollMagic_Key",
        "crossbow" => "GetCrossbow_Key", "sword" => "GetSword_Key", "step_left" => "SSLeft_Key", "step_right" => "SSRight_Key", "strafe" => "Lateral_Key",
        "look" => "Look_Key", "inventory" => "Inventory_Key", "map" => "Activate_Map_Key", "skip_cinema" => "SkipCinema_Key",
        "life_potion" => "RaccroucisVie_Key", "magic_potion" => "RaccroucisMagie_Key", "life_and_magic_potion" => "RaccroucisVieMagie_Key",
        "quick_save" => "Save_Key", "quick_load" => "Load_Key", _ => "",
    }
}

pub struct Pad {
    get: Option<GetState>, set: Option<SetState>, index: Option<u32>, retry: u32, st: State, steps: u32,
    /// Keys held for the game in this step, as DirectInput codes.
    keys: Vec<u8>,
    table: HashMap<String, u8>, table_at: u32,
    /// Camera stick, -1..1, dead zone removed; `center` is set for one step when the camera button goes down.
    pub look: (f32, f32), pub center: bool, pub moving: bool,
    held: HashMap<String, bool>, crossbow: bool, ok: bool, life: i32, rumble: u32, pub ahead: u32, script: Vec<(u32, String, f32, u32)>,
}
static mut P: Option<Pad> = None;
pub fn p() -> &'static mut Pad {
    unsafe {
        (*std::ptr::addr_of_mut!(P)).get_or_insert_with(|| {
            let (mut get, mut set) = (None, None);
            if cfg().gamepad {
                for n in [s!("xinput1_4.dll"), s!("xinput1_3.dll"), s!("xinput9_1_0.dll")] as [PCSTR; 3] {
                    if let Ok(m) = LoadLibraryA(n) {
                        get = GetProcAddress(m, s!("XInputGetState")).map(|f| std::mem::transmute::<_, GetState>(f));
                        set = GetProcAddress(m, s!("XInputSetState")).map(|f| std::mem::transmute::<_, SetState>(f));
                        break;
                    }
                }
            }
            // test aid: HYPE_PAD=step:control:value:steps,...
            let script = std::env::var("HYPE_PAD").unwrap_or_default().split(',').filter_map(|e| { let v: Vec<&str> = e.split(':').collect(); if v.len() == 4 { Some((v[0].parse().ok()?, v[1].to_string(), v[2].parse().ok()?, v[3].parse().ok()?)) } else { None } }).collect();
            Pad { get, set, index: None, retry: 0, st: State::default(), steps: 0, keys: vec![], table: HashMap::new(), table_at: 0, look: (0.0, 0.0), center: false, moving: false, held: HashMap::new(), crossbow: false, ok: false, life: -1, rumble: 0, ahead: 0, script }
        })
    }
}
fn stick(x: i16, y: i16) -> (f32, f32) {
    let (x, y) = (x as f32 / 32767.0, y as f32 / 32767.0);
    let (l, d) = ((x * x + y * y).sqrt(), cfg().deadzone);
    if l < d { return (0.0, 0.0) }
    let k = ((l - d) / (0.95 - d)).min(1.0) / l;
    (x * k, y * k)
}
impl Pad {
    fn read(&mut self) -> bool {
        if !self.script.is_empty() {
            let mut s = State::default();
            let n = unsafe { *api().game_frames } + self.ahead; // `ahead`: scripted buttons go on during a movie
            for (at, name, v, len) in &self.script {
                if n < *at || n >= at + len { continue }
                let a = (*v * 32767.0) as i16;
                match name.as_str() { "lx" => s.lx = a, "ly" => s.ly = a, "rx" => s.rx = a, "ry" => s.ry = a, "lt" => s.lt = 255, "rt" => s.rt = 255, b => if let Some(q) = BUTTONS.iter().find(|q| q.0 == b) { s.buttons |= q.1 } }
            }
            self.st = s;
            return true;
        }
        let Some(get) = self.get else { return false };
        unsafe {
            if api().testing == 0 { if let Some(w) = render::window() { if GetForegroundWindow() != w { self.st = State::default(); return self.index.is_some() } } }
            if let Some(i) = self.index {
                let mut s = State::default();
                if get(i, &mut s) == 0 { self.st = s; return true }
                note!("gamepad {} disconnected", i + 1);
                self.index = None; self.st = State::default(); self.retry = self.steps + 120;
            }
            if self.steps >= self.retry {
                // asking for absent gamepads is slow, so only every two seconds
                self.retry = self.steps + 120;
                for i in 0..4 { let mut s = State::default(); if get(i, &mut s) == 0 { note!("gamepad {} connected", i + 1); self.index = Some(i); self.st = s; return true } }
            }
        }
        false
    }
    /// Keys of the game's controls, read from its list of input actions (they can be changed in the options).
    unsafe fn load_table(&mut self) {
        if !self.table.is_empty() && self.steps < self.table_at { return }
        self.table_at = self.steps + 60;
        let (n, list) = (r32(0x87f268), r32(0x87f26c));
        if n == 0 || n > 5000 || list == 0 { return }
        self.table.clear();
        for i in 0..n {
            let e = list + i * 0x1c;
            let (conds, name) = (r32(e + 4), r32(e + 8));
            if name < 0x10000 || conds < 0x10000 || r32(e) & 255 != 2 || r32(conds) & 0xffff != 0xf006 { continue }
            let s = std::ffi::CStr::from_ptr(name as *const i8).to_string_lossy();
            if s.ends_with("_Key") { self.table.insert(s.into_owned(), r32(conds + 8) as u8); }
        }
        if self.steps < 100 { note!("{} controls found", self.table.len()); if std::env::var_os("HYPE_DEBUGPAD").is_some() { for (n, k) in &self.table { note!("control {n} = {k:02x}") } } }
    }
    fn press(&mut self, action: &str) { if let Some(k) = self.table.get(control(action)) { self.keys.push(*k) } }
    pub fn poll(&mut self) {
        self.steps += 1;
        self.keys.clear();
        self.center = false; self.look = (0.0, 0.0); self.moving = false;
        if !self.read() { return }
        unsafe { self.load_table() }
        let playing = engine::playing();
        let s = self.st;
        let (x, y) = stick(s.lx, s.ly);
        let l = (x * x + y * y).sqrt();
        if l > 0.0 {
            // eight directions of equal width
            let (x, y) = (x / l, y / l);
            if y > 0.383 { self.press("up") } else if y < -0.383 { self.press("down") }
            if x > 0.383 { self.press("right") } else if x < -0.383 { self.press("left") }
            if playing && l > 0.8 { self.press("run") }
        }
        self.moving = l > 0.0;
        if !playing {
            let (ok, was) = (s.buttons & 0x1000 != 0, self.ok);
            self.ok = ok;
            if unsafe { naming() } {
                // the game wants a typed name for the save; without one, A stores it under the current date
                if ok && !was { unsafe { default_name() } self.keys.push(0x1c) }
                if s.buttons & 0x2000 != 0 { self.keys.push(0x01) }
                return;
            }
            // menus use fixed keys
            for (b, k) in [(0x0001u16, 0xc8u8), (0x0002, 0xd0), (0x0004, 0xcb), (0x0008, 0xcd), (0x1000, 0x39), (0x0010, 0x01), (0x2000, 0x01)] { if s.buttons & b != 0 { self.keys.push(k) } }
            if s.buttons & 0x8000 != 0 { self.press("inventory") }
            if s.buttons & 0x4000 != 0 { self.press("action") }
            if s.buttons & 0x0020 != 0 { self.press("skip_cinema") }
            return;
        }
        self.look = stick(s.rx, s.ry);
        let mut down: Vec<(&str, bool, &str)> = BUTTONS.iter().map(|b| (b.0, s.buttons & b.1 != 0, b.2)).collect();
        down.push((TRIGGERS[0].0, s.lt > 60, TRIGGERS[0].1));
        down.push((TRIGGERS[1].0, s.rt > 60, TRIGGERS[1].1));
        for (name, on, default) in down {
            let was = self.held.insert(name.to_string(), on).unwrap_or(false);
            let action = cfg().buttons.get(name).cloned().unwrap_or_else(|| default.to_string());
            match action.as_str() {
                "center_camera" => self.center |= on && !was,
                "menu" => if on { self.keys.push(0x01) },
                "weapon" => { if on && !was { self.crossbow = !self.crossbow } if on { let w = if self.crossbow { "crossbow" } else { "sword" }; self.press(w) } }
                a => if on { self.press(a) },
            }
        }
    }
    /// A, B, X, Y, Start or Back.
    pub fn any_button(&self) -> bool { self.st.buttons & 0xf030 != 0 }
    /// A short shake when the hero loses life.
    unsafe fn shake(&mut self, c: *mut Cpu) {
        let (Some(set), Some(i)) = (self.set, self.index) else { return };
        if !cfg().rumble { return }
        let mut life = -1;
        if engine::playing() {
            let so = r32(0x7543d8);
            if so != 0 && r32(so + 4) != 0 && r32(r32(so + 4) + 4) != 0 { let keep = *c; life = (call(c, 0x438ec0, &[r32(r32(so + 4) + 4)]) & 255) as i32; *c = keep }
        }
        if life >= 0 && self.life > life { self.rumble = 14; set(i, &[30000, 20000]); }
        self.life = life;
        if self.rumble > 0 { self.rumble -= 1; if self.rumble == 0 { set(i, &[0, 0]); } }
    }
}
/// The save screen is waiting for the name of a new save.
unsafe fn naming() -> bool { r8(0x754420) == 0x26 && r32(0x6104b0) != 0 && r32(0x610470) == r32(0x752418) }
unsafe fn default_name() {
    #[link(name = "kernel32")]
    extern "system" { fn GetLocalTime(t: *mut [u16; 8]); }
    if r8(0x60f9a0) != 0 { return }
    let mut t = [0u16; 8];
    GetLocalTime(&mut t);
    for (i, b) in format!("Hype {:02}.{:02}. {:02}:{:02}\0", t[3], t[1], t[4], t[5]).bytes().enumerate() { w8(0x60f9a0 + i as u32, b) }
}
pub unsafe fn poll(c: *mut Cpu) { let p = p(); p.poll(); p.shake(c) }
/// Add the gamepad's keys to the keyboard state the game just read.
pub unsafe fn keys(state: *mut u8) { for k in &p().keys { *state.add(*k as usize) = 0x80 } }
