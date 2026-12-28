//! The installation: reads the disc, downloads the tools, builds the game program, copies the files and converts the movies.
//! It works in one folder that is laid out like the repository: game, disc, original, and for the time of the build recomp, build and tools.
use crate::disc::Disc;
use crate::game;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HIDDEN: u32 = 0x0800_0000; // CREATE_NO_WINDOW

/// The recompiler and the Rust part. All of it is our own code; the game comes from the user's disc.
const SOURCES: &[(&str, &[u8])] = &[
    ("discover.py", include_bytes!("../../recomp/discover.py")),
    ("lifter.py", include_bytes!("../../recomp/lifter.py")),
    ("translate.py", include_bytes!("../../recomp/translate.py")),
    ("link.py", include_bytes!("../../recomp/link.py")),
    ("paths.py", include_bytes!("../../recomp/paths.py")),
    ("functions.txt", include_bytes!("../../recomp/functions.txt")),
    ("hooks.txt", include_bytes!("../../recomp/hooks.txt")),
    ("runtime\\runtime.c", include_bytes!("../../recomp/runtime/runtime.c")),
    ("runtime\\rt.h", include_bytes!("../../recomp/runtime/rt.h")),
];
pub const MODERN: &[u8] = include_bytes!("../../recomp/modern/target/i686-pc-windows-msvc/release/hype_modern.dll");
const SETTINGS: &[u8] = include_bytes!("../../game/Hype_recomp.ini");

pub struct Download { pub id: &'static str, pub name: &'static str, pub site: &'static str, file: &'static str, pub size: u64, sha: &'static str, urls: &'static [&'static str] }
pub const PATCHED: &str = "ed105a423f6e1bcf0460aa8f7357e2bae3783ca8aadfff8ef8a13b93d967d97d";
const LLVM: &str = "llvm-mingw-20261215-ucrt-x86_64";
pub const DOWNLOADS: &[Download] = &[
    Download { id: "patch", name: "Game patch from January 2000", site: "zeus-software.com", file: "hype_patch.zip", size: 913_902, sha: "eee32b93ac58ee1a43b87bc4094c8d1d9a0607708c6d3751b478427b76a3cc3c",
        urls: &["https://www.zeus-software.com/files/nglide/hype_patch.zip", "https://web.archive.org/web/20191010194906id_/https://www.zeus-software.com/files/nglide/hype_patch.zip"] },
    Download { id: "llvm", name: "C compiler (llvm-mingw)", site: "github.com", file: "llvm-mingw.zip", size: 190_743_735, sha: "3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797",
        urls: &["https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-x86_64.zip"] },
    Download { id: "python", name: "Python", site: "python.org", file: "python.zip", size: 10_926_675, sha: "91d828c2da3a029b41699e918674a0cb379c02cf20dab9c501306885f837402a",
        urls: &["https://www.python.org/ftp/python/3.13.9/python-3.13.9-embed-amd64.zip"] },
    Download { id: "capstone", name: "Capstone, reads machine code", site: "pypi.org", file: "capstone.whl", size: 1_273_459, sha: "732cedbbb56d42e723f14d7af6387f1454194a820b4b96b56d1e53f865ef85d0",
        urls: &["https://files.pythonhosted.org/packages/50/e6/6f06fdb6a9ed32b2f7cd9c036b92d5324112c3ef7080f2c71efc367d40dd/capstone-5.0.9-py3-none-win_amd64.whl"] },
    Download { id: "pefile", name: "pefile, reads program files", site: "pypi.org", file: "pefile.whl", size: 74_766, sha: "76f8b485dcd3b1bb8166f1128d395fa3d87af26360c2358fb75b80019b957c6f",
        urls: &["https://files.pythonhosted.org/packages/54/16/12b82f791c7f50ddec566873d5bdd245baa1491bac11d15ffb98aecc8f8b/pefile-2024.8.26-py3-none-any.whl"] },
    Download { id: "ffmpeg", name: "ffmpeg, converts the movies", site: "github.com", file: "ffmpeg.zip", size: 119_467_219, sha: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
        urls: &["https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip"] },
];

#[derive(Clone, Copy, PartialEq)]
pub enum State { Waiting, Running, Done, Failed }
impl State { pub fn name(self) -> &'static str { match self { State::Waiting => "waiting", State::Running => "running", State::Done => "done", State::Failed => "failed" } } }
#[derive(Clone)]
pub struct Step { pub id: &'static str, pub label: &'static str, pub state: State, pub detail: String, pub part: f32, weight: f32 }
/// What went wrong, what to do about it, and whether the user can supply the missing file.
#[derive(Clone, Default)]
pub struct Failure { pub what: String, pub help: String, pub pick_patch: bool }
impl From<String> for Failure { fn from(what: String) -> Self { Failure { what, ..Default::default() } } }
type Res<T> = Result<T, Failure>;

#[derive(Clone, Default)]
pub struct Plan { pub home: PathBuf, pub disc: Option<PathBuf>, pub patch: Option<PathBuf>, pub build: bool, pub movies: bool, pub shortcut: bool }
#[derive(Default)]
pub struct Progress { pub steps: Vec<Step>, pub failure: Option<Failure>, pub finished: bool, pub languages: Vec<String> }
impl Progress {
    pub fn total(&self) -> f32 { let all: f32 = self.steps.iter().map(|s| s.weight).sum(); if all == 0.0 { 0.0 } else { self.steps.iter().map(|s| s.weight * if s.state == State::Done { 1.0 } else { s.part }).sum::<f32>() / all } }
}

pub struct Job { pub plan: Plan, pub progress: Arc<Mutex<Progress>>, pub stop: Arc<AtomicBool>, changed: Box<dyn Fn() + Send>, last: Mutex<Instant> }

/// Changes whenever the recompiler changes, so that an older game program can be recognised.
pub fn version() -> String {
    let mut h = Sha256::new();
    for (n, b) in SOURCES { h.update(n.as_bytes()); h.update(b.iter().copied().filter(|c| *c != b'\r').collect::<Vec<_>>()); }
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}
pub fn sha256(p: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut b) = (fs::File::open(p)?, Sha256::new(), vec![0u8; 1 << 20]);
    loop { let n = f.read(&mut b)?; if n == 0 { break; } h.update(&b[..n]); }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub fn needed(plan: &Plan) -> Vec<&'static Download> {
    DOWNLOADS.iter().filter(|d| match d.id { "patch" => plan.build && !have_patch(&plan.home), "ffmpeg" => plan.movies, _ => plan.build }).collect()
}
fn have_patch(home: &Path) -> bool { ["original", "game"].iter().any(|d| sha256(&home.join(d).join("MaiDFXvr_bleu.exe")).is_ok_and(|h| h == PATCHED)) }
fn system(tool: &str) -> PathBuf { PathBuf::from(std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join(tool) }
fn mb(n: u64) -> String { format!("{:.0}\u{a0}MB", n as f64 / 1e6) }
/// Deletes a folder this program made; a file that is still in use for a moment gets a second chance.
fn remove(p: &Path) { for _ in 0..5 { if !p.exists() || fs::remove_dir_all(p).is_ok() { return; } std::thread::sleep(Duration::from_millis(300)); } }

impl Job {
    pub fn new(plan: Plan, changed: impl Fn() + Send + 'static) -> Job {
        let mut steps = vec![];
        let mut add = |on: bool, id, label, weight| if on { steps.push(Step { id, label, state: State::Waiting, detail: String::new(), part: 0.0, weight }) };
        add(plan.disc.is_some(), "disc", "Read the disc", 2.0);
        add(!needed(&plan).is_empty(), "tools", "Download the tools", 5.0);
        add(plan.build, "build", "Rebuild the game program", 5.0);
        add(plan.disc.is_some(), "files", "Copy the game files", 2.0);
        add(plan.movies, "movies", "Convert the movies", 6.0);
        add(true, "finish", "Tidy up", 0.3);
        Job { plan, progress: Arc::new(Mutex::new(Progress { steps, ..Default::default() })), stop: Arc::new(AtomicBool::new(false)), changed: Box::new(changed), last: Mutex::new(Instant::now()) }
    }

    pub fn run(self) {
        let ids: Vec<_> = self.progress.lock().unwrap().steps.iter().map(|s| s.id).collect();
        let mut fail = None;
        for id in ids {
            self.set(id, State::Running, "");
            let r = match id { "disc" => self.disc(), "tools" => self.tools(), "build" => self.build(), "files" => self.files(), "movies" => self.movies(), _ => self.finish() };
            match r { Ok(d) => { self.set(id, State::Done, &d); } Err(e) => { self.set(id, State::Failed, ""); fail = Some(e); break; } }
        }
        let mut p = self.progress.lock().unwrap();
        p.failure = fail; p.finished = true;
        drop(p); (self.changed)();
    }

    fn set(&self, id: &str, state: State, detail: &str) {
        if let Some(s) = self.progress.lock().unwrap().steps.iter_mut().find(|s| s.id == id) { s.state = state; s.detail = detail.into(); if state == State::Done { s.part = 1.0 } }
        (self.changed)();
    }
    fn at(&self, id: &str, part: f32, detail: String) -> Result<(), String> {
        if self.stop.load(SeqCst) { return Err("Stopped.".into()); }
        if let Some(s) = self.progress.lock().unwrap().steps.iter_mut().find(|s| s.id == id) { s.part = part.clamp(0.0, 1.0); s.detail = detail; }
        let mut l = self.last.lock().unwrap();
        if l.elapsed() > Duration::from_millis(90) { *l = Instant::now(); (self.changed)(); }
        Ok(())
    }

    /// Runs a program without a window. `line` gets each line of its output; `idle` runs ten times a second.
    fn program(&self, c: &mut Command, mut line: impl FnMut(&str), mut idle: impl FnMut() -> Result<(), String>) -> Res<(bool, String)> {
        let name = Path::new(c.get_program()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut p = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(HIDDEN).spawn()
            .map_err(|e| Failure { what: format!("{name} could not be started: {e}"), help: "A virus scanner may have blocked it. Try again.".into(), ..Default::default() })?;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        for r in [Box::new(p.stdout.take().unwrap()) as Box<dyn Read + Send>, Box::new(p.stderr.take().unwrap())] {
            let tx = tx.clone();
            std::thread::spawn(move || { let mut r = BufReader::new(r); let mut b = vec![]; while r.read_until(b'\n', &mut b).is_ok_and(|n| n > 0) { let _ = tx.send(String::from_utf8_lossy(&b).trim_end().to_string()); b.clear(); } });
        }
        drop(tx);
        let mut log: Vec<String> = vec![];
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(l) => { line(&l); log.push(l); if log.len() > 400 { log.drain(..200); } }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            let r = if self.stop.load(SeqCst) { Err("Stopped.".to_string()) } else { idle() };
            if let Err(e) = r {
                // the build starts further programs, so end the whole family
                let _ = Command::new(system("taskkill.exe")).args(["/T", "/F", "/PID", &p.id().to_string()]).creation_flags(HIDDEN).stdout(Stdio::null()).stderr(Stdio::null()).status();
                let _ = p.kill(); let _ = p.wait();
                return Err(e.into());
            }
        }
        let ok = p.wait().is_ok_and(|s| s.success());
        Ok((ok, log.join("\n")))
    }

    fn iso(&self, language: &str) -> PathBuf { self.plan.home.join("disc").join(format!("{language}.iso")) }

    /// Unpacks an archive if necessary and keeps an image the launcher can mount for playing.
    fn disc(&self) -> Res<String> {
        let mut path = self.plan.disc.clone().unwrap();
        let dir = self.plan.home.join("disc");
        fs::create_dir_all(&dir).map_err(|e| Failure { what: format!("{} cannot be created: {e}", dir.display()), help: "Choose another folder.".into(), ..Default::default() })?;
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
            let to = self.plan.home.join("tools").join("disc");
            remove(&to); fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            let all = fs::metadata(&path).map_err(|e| e.to_string())?.len().max(1);
            let size = || walk(&to).iter().map(|f| f.1).sum::<u64>();
            let (ok, log) = self.program(Command::new(system("tar.exe")).arg("-xf").arg(&path).arg("-C").arg(&to), |_| {}, || { let n = size(); self.at("disc", 0.5 * (n as f32 / all as f32).min(1.0), format!("Unpacking, {}", mb(n))) })?;
            if !ok { return Err(Failure { what: "The archive could not be unpacked.".into(), help: log, ..Default::default() }); }
            let mut images: Vec<_> = walk(&to).into_iter().filter(|f| f.1 > 100_000_000 && f.0.extension().is_some_and(|e| ["iso", "img", "bin"].iter().any(|x| e.eq_ignore_ascii_case(x)))).collect();
            images.sort_by_key(|f| !f.0.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")));
            path = images.into_iter().next().ok_or_else(|| Failure { what: "There is no disc image in this archive.".into(), help: "It should contain an .iso, .img or .bin file.".into(), ..Default::default() })?.0;
        }
        let mut d = Disc::open(&path)?;
        let languages = d.info()?.languages;
        if path.is_file() {
            let (to, part) = (self.iso(&languages[0]), self.iso(&languages[0]).with_extension("part"));
            if fs::canonicalize(&path).ok() != fs::canonicalize(&to).ok() || !to.exists() {
                d.save_iso(&part, &mut |n, all| self.at("disc", 0.5 + 0.5 * n as f32 / all as f32, format!("Keeping an image for playing, {} of {}", mb(n * 2048), mb(all * 2048))))?;
                fs::rename(&part, &to).map_err(|e| e.to_string())?;
            }
        }
        drop(d); remove(&self.plan.home.join("tools").join("disc")); // an unpacked archive is large
        let text = languages.join(", ");
        self.progress.lock().unwrap().languages = languages;
        Ok(text)
    }

    fn tools(&self) -> Res<String> {
        let t = self.plan.home.join("tools"); let got = t.join("downloads");
        fs::create_dir_all(&got).map_err(|e| e.to_string())?;
        let list = needed(&self.plan);
        let all: u64 = list.iter().map(|d| d.size).sum();
        let mut before = 0;
        for d in &list {
            let (file, part) = (got.join(d.file), got.join(format!("{}.part", d.file)));
            if d.id == "patch" { if let Some(p) = &self.plan.patch { self.take_patch(p)?; before += d.size; continue; } }
            if !sha256(&file).is_ok_and(|h| h == d.sha) {
                let mut why = String::new();
                let ok = d.urls.iter().any(|u| {
                    let r = self.program(Command::new(system("curl.exe")).args(["-sSL", "--fail", "--retry", if d.urls.len() > 1 { "0" } else { "2" }, // a second address is the better retry
                         "--connect-timeout", "10", "--speed-time", "30", "--speed-limit", "500", "-C", "-", "-o"]).arg(&part).arg(u), |_| {},
                        || { let n = before + fs::metadata(&part).map_or(0, |m| m.len()); self.at("tools", 0.9 * n as f32 / all as f32, format!("{} of {}, {}", mb(n), mb(all), d.name)) });
                    match r { Ok((true, _)) => {} Ok((false, l)) => { why = l; } Err(e) => { why = e.what; } }
                    // a file that is complete but different can only be thrown away; a shorter one is continued next time
                    let same = sha256(&part).is_ok_and(|h| h == d.sha);
                    if !same && fs::metadata(&part).is_ok_and(|m| m.len() >= d.size || m.len() < 5000) { let _ = fs::remove_file(&part); }
                    same || self.stop.load(SeqCst)
                });
                if self.stop.load(SeqCst) { return Err("Stopped.".to_string().into()); }
                if !ok {
                    let why = why.lines().last().unwrap_or("").to_string();
                    return Err(if d.id == "patch" { Failure { what: "The game patch could not be downloaded.".into(), help: format!("If you have hype_patch.zip or MaiDFXvr_bleu.exe, choose it here. {why}"), pick_patch: true } }
                        else { Failure { what: format!("{} could not be downloaded from {}.", d.name, d.site), help: format!("Check the internet connection and try again. What has arrived so far is kept. {why}"), ..Default::default() } });
                }
                fs::rename(&part, &file).map_err(|e| e.to_string())?;
            }
            if d.id == "patch" { self.take_patch(&file)?; }
            before += d.size;
        }
        if self.plan.build {
            let py = t.join("python"); remove(&py); fs::create_dir_all(&py).map_err(|e| e.to_string())?;
            for f in ["python.zip", "capstone.whl", "pefile.whl"] { self.unpack(&got.join(f), &py, &[], 0.92)?; }
            fs::write(py.join("python313._pth"), "python313.zip\r\n.\r\n..\\..\\recomp\r\n").map_err(|e| e.to_string())?;
            remove(&t.join(LLVM));
            // only what a 32-bit build needs
            let parts: Vec<String> = ["bin/clang-*.exe", "bin/clang.exe", "bin/ld.lld.exe", "bin/*.dll", "bin/*.cfg", "include", "lib/clang", "i686-w64-mingw32"].iter().map(|p| format!("{LLVM}/{p}")).collect();
            self.unpack(&got.join("llvm-mingw.zip"), &t, &parts, 0.94)?;
        }
        if self.plan.movies { self.unpack(&got.join("ffmpeg.zip"), &t, &["ffmpeg-9.1-essentials_build/bin/ffmpeg.exe".to_string()], 0.98)?; }
        Ok(mb(all))
    }
    fn unpack(&self, zip: &Path, to: &Path, parts: &[String], at: f32) -> Res<()> {
        let (ok, log) = self.program(Command::new(system("tar.exe")).arg("-xf").arg(zip).arg("-C").arg(to).args(parts), |_| {}, || self.at("tools", at, "Unpacking".into()))?;
        if ok { Ok(()) } else { Err(Failure { what: format!("{} could not be unpacked.", zip.file_name().unwrap_or_default().to_string_lossy()), help: log.lines().last().unwrap_or("").into(), ..Default::default() }) }
    }
    /// Accepts hype_patch.zip or the program itself, and only the exact version the recompiler knows.
    fn take_patch(&self, from: &Path) -> Res<()> {
        let dir = self.plan.home.join("original"); fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let to = dir.join("MaiDFXvr_bleu.exe");
        if from.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) { self.unpack(from, &dir, &["MaiDFXvr_bleu.exe".into()], 0.9)?; }
        else { fs::copy(from, &to).map_err(|e| e.to_string())?; }
        if sha256(&to).is_ok_and(|h| h == PATCHED) { return Ok(()); }
        let _ = fs::remove_file(&to);
        Err(Failure { what: "This is a different version of MaiDFXvr_bleu.exe.".into(), help: "It has to be the one from the patch of 26 January 2000, 2,299,437 bytes. The program on the disc does not work here.".into(), pick_patch: true })
    }

    fn build(&self) -> Res<String> {
        let h = &self.plan.home;
        let src = h.join("recomp");
        fs::create_dir_all(src.join("runtime")).and_then(|_| fs::create_dir_all(h.join("game"))).map_err(|e| e.to_string())?;
        for (n, b) in SOURCES { fs::write(src.join(n), b).map_err(|e| e.to_string())?; }
        let orig = h.join("original").join("MaiDFXvr_bleu.exe");
        if !orig.exists() { fs::create_dir_all(h.join("original")).and_then(|_| fs::copy(h.join("game").join("MaiDFXvr_bleu.exe"), &orig)).map_err(|e| e.to_string())?; }
        let py = h.join("tools").join("python").join("python.exe");
        let llvm = h.join("tools").join(LLVM);
        for (script, from, to, text) in [("discover.py", 0.0, 0.35, "Finding the code in the original program"), ("translate.py", 0.35, 0.95, "Translating it to C"), ("link.py", 0.95, 1.0, "Putting the program together")] {
            let at = std::cell::RefCell::new((from, text.to_string()));
            let (ok, log) = self.program(Command::new(&py).arg("-u").arg(src.join(script)).env("LLVM_MINGW", &llvm).env("PYTHONDONTWRITEBYTECODE", "1").env("PYTHONIOENCODING", "utf-8"),
                |l| if let Some((n, all)) = l.strip_prefix("compiled ").and_then(|r| r.split_once(" of ")).and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.split(' ').next()?.parse::<f32>().ok()?))) {
                    *at.borrow_mut() = (from + (to - from) * (0.25 + 0.75 * n / all), format!("Compiling, {n} of {all} files"));
                },
                || { let a = at.borrow(); self.at("build", a.0, a.1.clone()) })?;
            if !ok {
                let _ = fs::write(h.join("game").join("build.log"), &log);
                return Err(Failure { what: format!("The game program could not be built ({script})."), help: format!("The details are in {}. {}", h.join("game").join("build.log").display(), log.lines().last().unwrap_or("")), ..Default::default() });
            }
        }
        let g = h.join("game");
        fs::copy(&orig, g.join("MaiDFXvr_bleu.exe")).map_err(|e| e.to_string())?;
        fs::write(g.join("hype_modern.dll"), MODERN).map_err(|e| e.to_string())?;
        if !g.join("Hype_recomp.ini").exists() { fs::write(g.join("Hype_recomp.ini"), SETTINGS).map_err(|e| e.to_string())?; }
        let size = fs::metadata(g.join("Hype_recomp.exe")).map_err(|_| "Hype_recomp.exe has disappeared. A virus scanner may have removed it.".to_string())?.len();
        fs::write(g.join("version.txt"), version()).map_err(|e| e.to_string())?;
        Ok(format!("{:.1}\u{a0}MB program", size as f64 / 1e6))
    }

    fn opened(&self) -> Res<(Disc, Vec<String>)> {
        let l = self.progress.lock().unwrap().languages.clone();
        let p = self.plan.disc.clone().unwrap();
        // for a zip or a raw image, the copy made in the first step is the one to read
        let p = if p.is_dir() { p } else { self.iso(&l[0]) };
        Ok((Disc::open(&p)?, l))
    }
    fn files(&self) -> Res<String> {
        let (mut d, languages) = self.opened()?;
        let mut work = vec![];
        for l in &languages {
            let to = game::folder(&self.plan.home, l);
            let keep = to.join("Gamedata").join("Options").join("Current.cfg").exists(); // settings of an earlier installation stay
            for (from, dest) in [("Gamedata".to_string(), "Gamedata"), (format!("LangData\\{l}"), "Gamedata"), ("DLL".to_string(), "DLL")] {
                for (rel, e) in d.files(&from)? {
                    if from == "Gamedata" && rel.to_ascii_lowercase().starts_with("videos\\") { continue; }
                    if keep && rel.to_ascii_lowercase().ends_with("\\current.cfg") { continue; }
                    work.push((format!("{from}\\{rel}"), to.join(dest).join(&rel), e));
                }
            }
        }
        let all: u64 = work.iter().map(|w| w.2.size).sum::<u64>().max(1);
        let mut n = 0;
        for (from, to, e) in &work {
            d.copy(from, e, to, &mut |k| { n += k; self.at("files", n as f32 / all as f32, format!("{} of {}", mb(n), mb(all))) })?;
        }
        for l in &languages { game::prepare(&self.plan.home, l)?; }
        self.place(); // from here on the game can be played, even if the movies are never converted
        Ok(format!("{} files, {}", work.len(), mb(all)))
    }

    /// The movies on the disc are Indeo 5 video from 1997, which Windows can no longer play.
    fn movies(&self) -> Res<String> {
        let h = &self.plan.home;
        let ff = h.join("tools").join("ffmpeg-9.1-essentials_build").join("bin").join("ffmpeg.exe");
        let mut todo = vec![];
        let sources: Vec<(Disc, Vec<String>)> = if self.plan.disc.is_some() { vec![self.opened()?] } else {
            game::languages(h).into_iter().filter(|l| !game::has_movies(h, l)).filter_map(|l| { let p = self.iso(&l); let p = if p.exists() { p } else { game::disc_drive()? }; let d = Disc::open(&p).ok()?; Some((d, vec![l])) }).collect() };
        if sources.is_empty() { return Err(Failure { what: "The movies are read from the disc, and none was found.".into(), help: "Insert the disc, or add its image under Versions again.".into(), ..Default::default() }); }
        let tmp = h.join("tools").join("movies"); remove(&tmp);
        for (mut d, languages) in sources {
            if self.plan.disc.is_none() && !d.info()?.languages.iter().any(|x| languages.contains(x)) { return Err(Failure { what: format!("The disc in the drive is not the {} version.", languages[0]), help: "Insert that disc and try again.".into(), ..Default::default() }); }
            for (rel, e) in d.files("Gamedata\\Videos")? {
                if !rel.to_ascii_lowercase().ends_with(".avi") { continue; }
                let to = tmp.join(&languages[0]).join(&rel);
                d.copy(&format!("Gamedata\\Videos\\{rel}"), &e, &to, &mut |_| self.at("movies", 0.0, "Reading the disc".into()))?;
                todo.push((to, languages.clone(), length(&tmp.join(&languages[0]).join(&rel))));
            }
        }
        let all: f32 = todo.iter().map(|t| t.2).sum::<f32>().max(1.0);
        let (mut before, count) = (0.0, todo.len());
        for (i, (from, languages, long)) in todo.iter().enumerate() {
            let name = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let out = from.with_extension("mp4");
            let at = std::cell::Cell::new(0.0f32);
            // the colour resolution is only 80x60, so enlarging here looks better than doing it while playing
            let (ok, log) = self.program(Command::new(&ff).args(["-v", "fatal", "-nostats", "-progress", "pipe:1", "-y", "-i"]).arg(from)
                .args(["-vf", "scale=1280:960:flags=lanczos+accurate_rnd+full_chroma_int:out_color_matrix=bt709:out_range=tv,format=yuv420p", "-fps_mode", "cfr", "-r", "24", "-c:v", "libx264", "-preset", "slow", "-crf", "17", "-g", "48",
                    "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv", "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"]).arg(&out),
                |l| if let Some(t) = l.strip_prefix("out_time_us=").and_then(|t| t.parse::<f32>().ok()) { at.set((t / 1e6).clamp(0.0, *long)); },
                || self.at("movies", (before + at.get()) / all, format!("Movie {} of {count}, {name}", i + 1)))?;
            if !ok || fs::metadata(&out).map_or(0, |m| m.len()) < 100_000 { return Err(Failure { what: format!("The movie {name} could not be converted."), help: log.lines().last().unwrap_or("").into(), ..Default::default() }); }
            for l in languages {
                let dir = game::folder(h, l).join("Gamedata").join("Videos");
                fs::create_dir_all(&dir).and_then(|_| fs::copy(&out, dir.join(format!("{name}.mp4")))).map_err(|e| e.to_string())?;
            }
            before += long;
        }
        Ok(format!("{count} movies"))
    }

    /// Puts the launcher next to the game, with a shortcut to it, and remembers the folder.
    fn place(&self) {
        let h = &self.plan.home;
        let Ok(me) = std::env::current_exe() else { return };
        let mine = h.join("Hype Launcher.exe");
        if fs::canonicalize(&me).ok() != fs::canonicalize(&mine).ok() { let _ = fs::copy(&me, &mine); }
        if self.plan.shortcut { let _ = game::shortcut(if mine.exists() { &mine } else { &me }); }
        crate::remember(h);
    }
    fn finish(&self) -> Res<String> {
        self.place();
        tidy(&self.plan.home);
        Ok(String::new())
    }
}

/// Deletes what only the installation needed, about 700 MB. If a version still lacks its movies, the download for them stays.
pub fn tidy(home: &Path) {
    if home.join(".git").exists() { return; }
    let (tools, zip) = (home.join("tools"), kept(home));
    for d in ["build", "recomp"] { remove(&home.join(d)); }
    if game::languages(home).iter().all(|l| game::has_movies(home, l)) || !zip.exists() { return remove(&tools); }
    for e in fs::read_dir(&tools).into_iter().flatten().flatten() { if e.file_name() != "downloads" { remove(&e.path()); } }
    for e in fs::read_dir(tools.join("downloads")).into_iter().flatten().flatten() { if e.path() != zip { let _ = fs::remove_file(e.path()); } }
}
/// The converter of an installation that was stopped before the movies were done.
pub fn kept(home: &Path) -> PathBuf { home.join("tools").join("downloads").join("ffmpeg.zip") }
pub fn walk(dir: &Path) -> Vec<(PathBuf, u64)> {
    let (mut out, mut work) = (vec![], vec![dir.to_path_buf()]);
    while let Some(d) = work.pop() { for e in fs::read_dir(d).into_iter().flatten().flatten() { if let Ok(m) = e.metadata() { if m.is_dir() { work.push(e.path()) } else { out.push((e.path(), m.len())) } } } }
    out
}
/// Seconds an AVI file plays, from its main header.
fn length(p: &Path) -> f32 {
    let mut b = [0u8; 52];
    if fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_err() || &b[24..28] != b"avih" { return 60.0; }
    let n = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as f32;
    n(32) * n(48) / 1e6
}
