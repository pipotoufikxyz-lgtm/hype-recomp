//! When pictures are shown and what the game's clock says.
use crate::{config::cfg, render};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::*;

/// Length of one step of the game's logic. It misbehaves with shorter ones.
pub const TICK: f64 = 1000.0 / 60.0;

pub fn now() -> f64 {
    static mut K: f64 = 0.0;
    unsafe {
        let mut v = 0i64;
        if K == 0.0 { let _ = QueryPerformanceFrequency(&mut v); K = 1000.0 / v as f64 }
        let _ = QueryPerformanceCounter(&mut v);
        v as f64 * K
    }
}
fn wait_until(t: f64) {
    static mut H: Option<windows::Win32::Foundation::HANDLE> = None;
    unsafe {
        let h = *(*std::ptr::addr_of_mut!(H)).get_or_insert_with(|| CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).or_else(|_| CreateWaitableTimerW(None, false, None)).unwrap_or_default());
        loop {
            let d = t - now();
            if d <= 0.05 { return }
            if d > 0.6 && !h.is_invalid() {
                let q = -((d - 0.5) * 10000.0) as i64;
                if SetWaitableTimer(h, &q, 0, None, None, false).is_ok() { WaitForSingleObject(h, 100); continue }
            }
            std::hint::spin_loop();
        }
    }
}

pub struct Pace {
    /// Time between pictures.
    pub period: f64,
    /// Number of the next picture and the wall-clock time of picture 0.
    next: u64, base: f64,
    /// Game time in ms, advanced by one tick per step of logic.
    pub clock: f64, ticks: u64, clock_real: f64,
    vsync: bool, shown: u32, late: u32, t0: f64, work: f64, mark: f64,
}
static mut P: Option<Pace> = None;
pub fn p() -> &'static mut Pace {
    unsafe {
        let p = &mut *std::ptr::addr_of_mut!(P);
        p.get_or_insert_with(|| {
            let hz = render::refresh();
            let rate = cfg().rate.unwrap_or(hz).clamp(60.0, 1000.0);
            let rate = if (rate - hz).abs() < 1.5 { hz } else { rate };
            let vsync = cfg().vsync;
            note!("showing {rate:.2} pictures per second, logic at 60");
            Pace { period: if cfg().smooth { 1000.0 / rate } else { TICK }, next: 1, base: now(), clock: 0.0, ticks: 0, clock_real: now(), vsync, shown: 0, late: 0, t0: now(), work: 0.0, mark: now() }
        })
    }
}
/// Time that must not count for the game, such as a movie. Before the first picture there is no clock to correct.
pub fn skip(ms: f64) { if let Some(p) = unsafe { (*std::ptr::addr_of_mut!(P)).as_mut() } { p.clock_real += ms; p.base += ms; p.t0 += ms; p.mark = now() } }
impl Pace {
    /// The pictures that fall into the current step of logic, as positions between the previous (0) and the current (1) state.
    pub fn plan(&self) -> Vec<f32> {
        let t0 = (self.ticks as f64 - 1.0) * TICK;
        let mut v = Vec::new(); let mut j = self.next + 1; // the picture `next` is already drawn and waiting
        while j as f64 * self.period <= t0 + TICK + 1e-6 { let a = (j as f64 * self.period - t0) / TICK; if a > 0.0 { v.push(a.min(1.0) as f32) } j += 1; if v.len() > 40 { break } }
        if v.is_empty() { v.push(1.0) }
        v
    }
    pub fn show(&mut self) {
        self.work += now() - self.mark;
        render::execute();
        self.sequence();
        // screen sync does the exact timing; without it, or when nobody sees the window, the clock does
        let due = self.base + self.next as f64 * self.period;
        let slack = if self.vsync { self.period * 0.45 } else { 0.0 };
        wait_until(due - slack);
        render::present(self.vsync);
        let t = now();
        if t > due + self.period * 0.5 { if t > due + self.period * 1.5 { self.late += 1 } self.base += t - due - self.period * 0.25 }
        self.next += 1; self.shown += 1;
        if t - self.t0 > 5000.0 {
            note!("{:.1} pictures per second, {:.2} ms of work each, {} late", self.shown as f64 * 1000.0 / (t - self.t0), self.work / self.shown as f64, self.late);
            self.shown = 0; self.late = 0; self.t0 = t; self.work = 0.0;
        }
        self.mark = now();
    }
    /// Test aid: HYPE_SEQ=game frame,number of pictures,folder saves consecutive pictures.
    fn sequence(&mut self) {
        static mut S: Option<Option<(u32, u32, String)>> = None;
        unsafe {
            let s = (*std::ptr::addr_of_mut!(S)).get_or_insert_with(|| { let v = std::env::var("HYPE_SEQ").ok()?; let mut i = v.splitn(3, ','); Some((i.next()?.parse().ok()?, i.next()?.parse().ok()?, i.next()?.to_string())) });
            if let Some((at, n, dir)) = s { if *n > 0 && *crate::guest::api().game_frames >= *at { *n -= 1; render::capture(&format!("{dir}\\q{:06}.png", self.next)) } }
        }
    }
    /// Start the next step of logic: advance the game's clock.
    pub fn tick(&mut self) {
        self.ticks += 1;
        let want = ((self.ticks as f64 - 1.0) * TICK / self.period + 1e-6).floor() as u64;
        if self.next < want { self.next = want }
        self.advance();
    }
    /// Screens outside the game proper (menus, loading) show one picture per step.
    pub fn tick_ui(&mut self) {
        self.ticks += 1;
        let want = (self.ticks as f64 * TICK / self.period + 1e-6).floor() as u64;
        if self.next < want { self.next = want }
        self.advance();
    }
    fn advance(&mut self) {
        self.clock += TICK;
        let real = now() - self.clock_real;
        if real - self.clock > 60.0 { self.clock = real } else if self.clock - real > 60.0 { self.clock_real -= self.clock - real - 30.0 }
    }
}
/// The game asked for the finished picture to be shown.
pub fn guest_swap() { unsafe { crate::engine::swap() } }