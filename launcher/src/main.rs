//! Launcher for hype-recomp: sets the game up from the user's own disc, changes its settings and starts it.
//! The window is a web page in ui/. It sends commands as JSON and gets the whole state back after every change.
#![windows_subsystem = "windows"]
mod disc;
mod game;
mod install;

use install::{Failure, Job, Plan, Progress};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowExtWindows};
use tao::window::{Icon, WindowBuilder};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOWNORMAL};
use wry::{http::Response, DragDropEvent, WebContext, WebViewBuilder};

const TITLE: &str = "Hype: The Time Quest";
const FILES: &[(&str, &str, &[u8])] = &[
    ("/", "text/html; charset=utf-8", include_bytes!("../ui/index.html")),
    ("/style.css", "text/css; charset=utf-8", include_bytes!("../ui/style.css")),
    ("/tokens.css", "text/css; charset=utf-8", include_bytes!("../ui/tokens.css")),
    ("/base.css", "text/css; charset=utf-8", include_bytes!("../ui/base.css")),
    ("/app.js", "text/javascript; charset=utf-8", include_bytes!("../ui/app.js")),
    ("/town.jpg", "image/jpeg", include_bytes!("../ui/town.jpg")),
    ("/fonts/gabarito-latin.woff2", "font/woff2", include_bytes!("../ui/fonts/gabarito-latin.woff2")),
    ("/fonts/gabarito-latin-ext.woff2", "font/woff2", include_bytes!("../ui/fonts/gabarito-latin-ext.woff2")),
    ("/fonts/manrope-latin.woff2", "font/woff2", include_bytes!("../ui/fonts/manrope-latin.woff2")),
    ("/fonts/manrope-latin-ext.woff2", "font/woff2", include_bytes!("../ui/fonts/manrope-latin-ext.woff2")),
];

enum Msg { Command(String), Over(bool), Dropped(PathBuf), Picked(bool, Option<PathBuf>), Changed, Probed(PathBuf, Result<Choice, String>), Started, Ended(Result<(), String>), Quit }
#[derive(Clone)]
struct Choice { path: PathBuf, title: String, detail: String, size: u64, drive: bool }

struct App {
    home: PathBuf, choice: Option<Choice>, probing: bool, disc_error: String, movies: bool, shortcut: bool, patch: Option<PathBuf>,
    job: Option<(Plan, Arc<Mutex<Progress>>, Arc<AtomicBool>)>, picking: bool, playing: bool, notice: String, leaving: bool, proxy: EventLoopProxy<Msg>,
}

fn main() {
    let (mut folder, mut start_disc) = (None, None);
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() { if a == "--folder" { folder = args.next().map(PathBuf::from) } else { start_disc = Some(PathBuf::from(a)) } }
    unsafe {
        let _one = windows::Win32::System::Threading::CreateMutexW(None, false, w!("hype-recomp launcher"));
        if windows::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS && folder.is_none() {
            if let Ok(h) = FindWindowW(None, &HSTRING::from(TITLE)) { let _ = ShowWindow(h, SW_RESTORE); let _ = SetForegroundWindow(h); }
            return;
        }
        std::mem::forget(_one);
    }
    let el = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = el.create_proxy();
    let window = WindowBuilder::new().with_title(TITLE).with_inner_size(LogicalSize::new(1080.0, 720.0)).with_min_inner_size(LogicalSize::new(820.0, 560.0))
        .with_window_icon(Icon::from_resource(1, None).ok()).with_visible(false).build(&el).expect("no window");
    let hwnd = HWND(window.hwnd() as *mut _);
    // the title bar takes the colour of the page; Windows 10 ignores this
    for (what, c) in [(DWMWA_CAPTION_COLOR, 0x0030_5907u32), (DWMWA_TEXT_COLOR, 0x00f8_fcfd)] { unsafe { let _ = DwmSetWindowAttribute(hwnd, what, &c as *const _ as *const _, 4); } }

    let data = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("hype-recomp");
    let mut ctx = WebContext::new(Some(data.join("webview")));
    let (p1, p2) = (proxy.clone(), proxy.clone());
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_custom_protocol("app".into(), |_, q| match FILES.iter().find(|f| f.0 == q.uri().path()) {
            Some(f) => Response::builder().header("Content-Type", f.1).body(Cow::Borrowed(f.2)).unwrap(),
            None => Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap(),
        })
        .with_ipc_handler(move |r| { let _ = p1.send_event(Msg::Command(r.body().clone())); })
        .with_drag_drop_handler(move |e| {
            match e {
                DragDropEvent::Enter { .. } => { let _ = p2.send_event(Msg::Over(true)); }
                DragDropEvent::Drop { paths, .. } => { let _ = p2.send_event(Msg::Over(false)); if let Some(p) = paths.into_iter().next() { let _ = p2.send_event(Msg::Dropped(p)); } }
                DragDropEvent::Leave => { let _ = p2.send_event(Msg::Over(false)); }
                _ => {}
            }
            true
        })
        .with_navigation_handler(|u| u.starts_with("http://app.localhost") || u.starts_with("app://"))
        .with_background_color((7, 89, 48, 255)).with_url("app://localhost/").build(&window);
    let view = match view {
        Ok(v) => v,
        Err(e) => {
            rfd::MessageDialog::new().set_title(TITLE).set_description(format!("The launcher needs Microsoft Edge WebView2, which is missing or damaged on this computer. You can get it from microsoft.com/edge/webview2.\n\n{e}")).show();
            return;
        }
    };

    let mut app = App { home: folder.unwrap_or_else(find_home), choice: None, probing: false, disc_error: String::new(), movies: true, shortcut: true, patch: None, job: None, picking: false, playing: false, notice: String::new(), leaving: false, proxy };
    app.tidy(); // after an installation that was cut short
    match start_disc.or_else(|| if game::installed(&app.home) { None } else { game::disc_drive() }) { Some(p) => app.probe(p), None => {} }

    el.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let mut show = true;
        match event {
            Event::UserEvent(m) => match m {
                Msg::Command(c) => {
                    let v: Value = serde_json::from_str(&c).unwrap_or_default();
                    if v["cmd"] == "ready" { window.set_visible(true); }
                    app.command(&v, &window);
                }
                Msg::Over(on) => { let _ = view.evaluate_script(&format!("window.hype && hype.over({on})")); }
                Msg::Dropped(p) => app.dropped(p),
                Msg::Picked(folder, p) => { app.picking = false; if let Some(p) = p { if folder { app.moved(p) } else { app.dropped(p) } } }
                Msg::Changed => app.finished(),
                Msg::Probed(p, r) => app.probed(p, r),
                Msg::Started => { app.playing = true; window.set_minimized(true); }
                Msg::Ended(r) => {
                    app.playing = false; app.notice = r.err().unwrap_or_default();
                    if app.leaving { *flow = ControlFlow::Exit; }
                    window.set_visible(true); window.set_minimized(false); window.set_focus();
                }
                Msg::Quit => *flow = ControlFlow::Exit,
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if app.playing { app.leaving = true; window.set_visible(false); } // the disc has to stay mounted until the game ends
                else if app.busy() {
                    let p = app.proxy.clone(); let stop = app.job.as_ref().unwrap().2.clone();
                    let d = rfd::MessageDialog::new().set_parent(&window).set_title(TITLE).set_description("Stop the installation and close the launcher? What has been downloaded so far is kept.").set_buttons(rfd::MessageButtons::YesNo);
                    std::thread::spawn(move || if d.show() == rfd::MessageDialogResult::Yes { stop.store(true, SeqCst); std::thread::sleep(Duration::from_millis(700)); let _ = p.send_event(Msg::Quit); });
                } else { *flow = ControlFlow::Exit }
            }
            _ => show = false,
        }
        if show { let _ = view.evaluate_script(&format!("window.hype && hype.show({})", app.state())); }
    });
}

pub fn remember(home: &Path) { let f = remembered(); let _ = f.parent().map(std::fs::create_dir_all); let _ = std::fs::write(f, home.display().to_string()); }
fn remembered() -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("hype-recomp").join("folder.txt") }
fn find_home() -> PathBuf {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(h) = here.filter(|h| game::installed(h)) { return h; }
    if let Some(p) = std::fs::read_to_string(remembered()).ok().map(|s| PathBuf::from(s.trim())).filter(|p| game::installed(p)) { return p; }
    PathBuf::from("C:\\Games\\Hype")
}
/// The 1999 program only understands paths in the system's own 8-bit character set.
fn plain(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Globalization::{GetACP, WideCharToMultiByte, CP_ACP, WC_NO_BEST_FIT_CHARS};
    let w: Vec<u16> = p.as_os_str().encode_wide().collect();
    let mut lost = windows::core::BOOL(0);
    unsafe { if GetACP() == 65001 { return true; } WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, None, windows::core::PCSTR::null(), Some(&mut lost)); }
    !lost.as_bool()
}
fn mb(n: u64) -> String { if n >= 1_000_000_000 { format!("{:.1}\u{a0}GB", n as f64 / 1e9) } else { format!("{:.0}\u{a0}MB", n as f64 / 1e6) } }

fn look_at(p: &Path) -> Result<Choice, String> {
    let title = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
    let len = std::fs::metadata(p).map_err(|e| format!("{title} cannot be opened: {e}"))?.len();
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) { return Ok(Choice { path: p.into(), title, detail: format!("Archive, {}. The version is read during the installation.", mb(len)), size: len * 3 / 2, drive: false }); }
    let i = disc::Disc::open(p)?.info()?;
    let drive = p.is_dir();
    Ok(Choice { path: p.into(), title: if drive { format!("Disc in {}", p.display()) } else { title }, detail: format!("{} version, {}", i.languages.join(" and "), mb(i.size)), size: if drive { 0 } else { len }, drive })
}

impl App {
    fn busy(&self) -> bool { self.job.as_ref().is_some_and(|j| !j.1.lock().unwrap().finished) }
    fn plan(&self) -> Plan { Plan { home: self.home.clone(), disc: self.choice.as_ref().map(|c| c.path.clone()), patch: self.patch.clone(), build: !game::installed(&self.home) || game::outdated(&self.home), movies: self.movies, shortcut: self.shortcut } }
    fn probe(&mut self, p: PathBuf) {
        self.probing = true; self.disc_error.clear();
        let x = self.proxy.clone();
        std::thread::spawn(move || { let r = look_at(&p); let _ = x.send_event(Msg::Probed(p, r)); });
    }
    /// Asks for a file or folder on a thread of its own, one at a time. Programs that replace the window of Windows do not always block this one.
    fn pick(&mut self, folder: bool, d: rfd::FileDialog) {
        if self.picking { return; }
        self.picking = true;
        let x = self.proxy.clone();
        std::thread::spawn(move || { let p = if folder { d.pick_folder() } else { d.pick_file() }; let _ = x.send_event(Msg::Picked(folder, p)); });
    }
    /// Another folder for the installation. Next to other files the game gets a folder of its own.
    fn moved(&mut self, p: PathBuf) {
        if self.busy() || self.playing { return; }
        let empty = std::fs::read_dir(&p).map_or(true, |mut d| d.next().is_none());
        let p = if empty || game::installed(&p) { p } else { p.join("Hype") };
        if plain(&p) { self.home = p; self.notice.clear(); } else { self.notice = "The game cannot use this folder: its path has letters that a program from 1999 does not know.".into(); }
    }
    fn dropped(&mut self, p: PathBuf) {
        if self.busy() || self.playing { return; }
        if self.waits_for_patch() { self.patch = Some(p); self.again(); } else { self.job = None; self.probe(p); }
    }
    fn probed(&mut self, _p: PathBuf, r: Result<Choice, String>) {
        self.probing = false;
        match r { Ok(c) => { self.choice = Some(c); if game::installed(&self.home) { self.start(Plan { shortcut: false, movies: true, ..self.plan() }); } } Err(e) => self.disc_error = e }
    }
    fn waits_for_patch(&self) -> bool { self.job.as_ref().is_some_and(|j| j.1.lock().unwrap().failure.as_ref().is_some_and(|f| f.pick_patch)) }
    fn start(&mut self, plan: Plan) {
        if self.busy() { return; }
        self.notice.clear();
        let x = self.proxy.clone();
        let j = Job::new(plan.clone(), move || { let _ = x.send_event(Msg::Changed); });
        self.job = Some((plan, j.progress.clone(), j.stop.clone()));
        std::thread::spawn(move || j.run());
    }
    fn again(&mut self) { if let Some((mut p, ..)) = self.job.take() { p.patch = self.patch.clone(); self.start(p); } }
    /// The tools stay for another try only as long as there is no game to play.
    fn tidy(&self) { if game::installed(&self.home) && !game::outdated(&self.home) { let h = self.home.clone(); std::thread::spawn(move || install::tidy(&h)); } }
    /// After an installation without a problem, go on to the page with the Play button.
    fn finished(&mut self) {
        let Some((plan, p, stop)) = &self.job else { return };
        let g = p.lock().unwrap();
        if !g.finished { return; }
        if g.failure.is_none() {
            if let Some(l) = g.languages.first() { let _ = game::set(&plan.home, "Language", l); }
            drop(g); self.job = None; self.choice = None; self.patch = None;
        } else if stop.load(SeqCst) { drop(g); self.job = None; self.tidy(); }
    }

    fn command(&mut self, v: &Value, window: &tao::window::Window) {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        match v["cmd"].as_str().unwrap_or("") {
            "pickDisc" => {
                self.pick(false, rfd::FileDialog::new().set_parent(window).set_title("Choose the disc image of the game").add_filter("Disc images and archives", &["iso", "img", "bin", "zip"]));
            }
            "useDrive" => match game::disc_drive() { Some(p) => self.probe(p), None => self.disc_error = "No drive with the game's disc was found.".into() },
            "clearDisc" => { self.choice = None; self.disc_error.clear(); }
            "pickFolder" => self.pick(true, rfd::FileDialog::new().set_parent(window).set_title("Where should the game be installed?")),
            "pickPatch" => {
                self.pick(false, rfd::FileDialog::new().set_parent(window).set_title("Choose hype_patch.zip or MaiDFXvr_bleu.exe").add_filter("Game patch", &["zip", "exe"]));
            }
            "option" => { let on = v["on"].as_bool().unwrap_or(true); if text("key") == "movies" { self.movies = on } else { self.shortcut = on } }
            "install" => if self.choice.is_some() { self.start(self.plan()); },
            "update" => { let p = Plan { home: self.home.clone(), build: true, ..Default::default() }; self.start(p); }
            "movies" => { let p = Plan { home: self.home.clone(), movies: true, ..Default::default() }; self.start(p); }
            "cancel" => if let Some(j) = &self.job { j.2.store(true, SeqCst); },
            "again" => self.again(),
            "back" => if !self.busy() { self.job = None; self.tidy(); },
            "language" => { let l = text("name"); if game::languages(&self.home).contains(&l) { if let Err(e) = game::set(&self.home, "Language", &l) { self.notice = e; } } }
            "set" => { let k = text("key"); if game::SETTINGS.iter().any(|s| s.0 == k) { if let Err(e) = game::set(&self.home, &k, &text("value").replace(['\r', '\n', ';'], "")) { self.notice = e; } } }
            "play" => if !self.playing && !self.busy() {
                self.playing = true; self.notice.clear();
                let (h, x, y) = (self.home.clone(), self.proxy.clone(), self.proxy.clone());
                std::thread::spawn(move || { let r = game::play(&h, || { let _ = x.send_event(Msg::Started); }); let _ = y.send_event(Msg::Ended(r)); });
            },
            "folder" => unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(self.home.join("game").as_os_str()), None, None, SW_SHOWNORMAL); },
            _ => {}
        }
    }

    fn state(&self) -> Value {
        let ready = game::installed(&self.home);
        let plan = self.plan();
        let list = install::needed(&plan);
        let down: u64 = list.iter().map(|d| d.size).sum();
        // the image kept for playing, the files, the tools unpacked, and the movies
        let files = self.choice.as_ref().map_or(0, |_| 480_000_000u64);
        let need = self.choice.as_ref().map_or(0, |c| c.size) + files + down + if plan.build { 680_000_000 } else { 0 } + if plan.movies { 520_000_000 } else { 0 };
        let free = game::free(&self.home);
        let job = self.job.as_ref().map(|(plan, p, stop)| {
            let p = p.lock().unwrap();
            let fail = p.failure.clone().filter(|_| !stop.load(SeqCst)).map(|Failure { what, help, pick_patch }| json!({ "what": what, "help": help.trim(), "pickPatch": pick_patch }));
            json!({ "total": p.total(), "fresh": plan.disc.is_some() && plan.build, "stopping": stop.load(SeqCst), "failure": fail,
                "steps": p.steps.iter().map(|s| json!({ "id": s.id, "label": s.label, "state": s.state.name(), "detail": s.detail, "part": s.part })).collect::<Vec<_>>() })
        });
        json!({
            "phase": if self.job.is_some() { "installing" } else if ready { "ready" } else { "setup" },
            "playing": self.playing, "notice": self.notice, "home": self.home.display().to_string(),
            "disc": self.choice.as_ref().map(|c| json!({ "title": c.title, "detail": c.detail, "drive": c.drive })), "probing": self.probing, "discError": self.disc_error,
            "movies": self.movies, "shortcut": self.shortcut, "download": mb(down), "need": mb(need), "free": free.map(mb), "enough": free.is_none_or(|f| f > need),
            "downloads": list.iter().map(|d| json!({ "name": d.name, "site": d.site, "size": if d.size < 950_000 { format!("{:.1}\u{a0}MB", d.size as f64 / 1e6) } else { mb(d.size) } })).collect::<Vec<_>>(),
            "job": job, "outdated": ready && game::outdated(&self.home), "unfinished": ready && install::kept(&self.home).exists(), "language": game::language(&self.home),
            "languages": game::languages(&self.home).iter().map(|l| json!({ "name": l, "movies": game::has_movies(&self.home, l) })).collect::<Vec<_>>(),
            "settings": game::SETTINGS.iter().map(|(k, d)| (k.to_string(), Value::from(game::setting(&self.home, k).filter(|v| !v.is_empty()).unwrap_or(d.to_string())))).collect::<serde_json::Map<_, _>>(),
        })
    }
}
