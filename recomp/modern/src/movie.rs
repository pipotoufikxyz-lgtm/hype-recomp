//! Plays the game's movies (logo, intro, ending) in the game's own window.
//! The originals use a codec Windows no longer has, so convert_movies.ps1 makes MP4 copies; Windows decodes those.
use crate::config::cfg;
use crate::guest::*;
use crate::{pace, pad, render};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use windows::core::{s, Interface, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Media::{MMTIME, TIME_SAMPLES};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

enum Part { Size(u32, u32), Video(f64, Vec<u8>), Audio(Vec<u8>), End, Fail(String) }
const RATE: u32 = 44100;

pub fn install() { hook(0x406980, film); }

/// The game asks for a movie by file name. Its own player is never used.
unsafe extern "C" fn film(c: *mut Cpu) {
    let name = std::ffi::CStr::from_ptr(arg(c, 0) as *const i8).to_string_lossy().into_owned();
    // test aid: HYPE_MOVIENAME replaces the name while playing
    let name = env("HYPE_MOVIENAME").filter(|_| crate::engine::playing()).unwrap_or(name);
    if cfg().movies {
        let keep = *c;
        match find(&name) {
            Some(p) => { let t = pace::now(); play(c, &name, p); pace::skip(pace::now() - t) }
            None => note!("movie {name}: no converted copy found"),
        }
        *c = keep;
    }
    leave(c, 0)
}
/// The movie of the language being played, or else the one next to the program.
fn find(name: &str) -> Option<PathBuf> {
    let f = PathBuf::from(name).with_extension("mp4");
    let f = f.file_name()?;
    let own = std::env::current_dir().ok();
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    [own, exe].into_iter().flatten().map(|d| d.join("Gamedata").join("Videos").join(f)).find(|p| p.is_file())
}

// Loaded by hand: some editions of Windows come without these libraries, and the game must still start there.
struct Mf {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    attributes: unsafe extern "system" fn(*mut *mut core::ffi::c_void, u32) -> HRESULT,
    media_type: unsafe extern "system" fn(*mut *mut core::ffi::c_void) -> HRESULT,
    reader: unsafe extern "system" fn(PCWSTR, *mut core::ffi::c_void, *mut *mut core::ffi::c_void) -> HRESULT,
}
unsafe fn mf() -> Option<Mf> {
    let (a, b) = (LoadLibraryA(s!("mfplat.dll")).ok()?, LoadLibraryA(s!("mfreadwrite.dll")).ok()?);
    let f = |m, n: PCSTR| GetProcAddress(m, n);
    Some(Mf { startup: std::mem::transmute(f(a, s!("MFStartup"))?), attributes: std::mem::transmute(f(a, s!("MFCreateAttributes"))?), media_type: std::mem::transmute(f(a, s!("MFCreateMediaType"))?), reader: std::mem::transmute(f(b, s!("MFCreateSourceReaderFromURL"))?) })
}
/// Runs in its own thread and stays a few pictures ahead.
unsafe fn decode(path: PathBuf, out: &SyncSender<Part>, stop: &AtomicBool) -> Result<(), String> {
    let e = |w: &'static str| move |x: windows::core::Error| format!("{w}: {x}");
    let m = mf().ok_or("Windows has no Media Foundation")?;
    (m.startup)(MF_VERSION, 1).ok().map_err(e("start"))?;
    let make = |f: &dyn Fn(*mut *mut core::ffi::c_void) -> HRESULT| { let mut p = std::ptr::null_mut(); f(&mut p).ok().map(|_| p) };
    let at = IMFAttributes::from_raw(make(&|p| (m.attributes)(p, 2)).map_err(e("attributes"))?);
    at.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(e("attributes"))?;
    let url: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    let rd = IMFSourceReader::from_raw(make(&|p| (m.reader)(PCWSTR(url.as_ptr()), at.as_raw(), p)).map_err(e("open"))?);
    let (vi, ai) = (MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32);
    let ty = |major, sub| -> windows::core::Result<IMFMediaType> { let t = IMFMediaType::from_raw(make(&|p| (m.media_type)(p))?); t.SetGUID(&MF_MT_MAJOR_TYPE, &major)?; t.SetGUID(&MF_MT_SUBTYPE, &sub)?; Ok(t) };
    let v = ty(MFMediaType_Video, MFVideoFormat_RGB32).map_err(e("type"))?;
    rd.SetCurrentMediaType(vi, None, &v).map_err(e("picture format"))?;
    let a = ty(MFMediaType_Audio, MFAudioFormat_PCM).map_err(e("type"))?;
    for (k, x) in [(MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE), (MF_MT_AUDIO_NUM_CHANNELS, 2), (MF_MT_AUDIO_BLOCK_ALIGNMENT, 4), (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4)] { a.SetUINT32(&k, x).map_err(e("type"))? }
    let sound = rd.SetCurrentMediaType(ai, None, &a).is_ok();
    let cur = rd.GetCurrentMediaType(vi).map_err(e("picture format"))?;
    let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(e("picture size"))?;
    let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
    let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
    if out.send(Part::Size(w as u32, h as u32)).is_err() { return Ok(()) }
    let (mut v_done, mut a_done) = (false, !sound);
    let mut turn = 0u32;
    while !(v_done && a_done) && !stop.load(Ordering::Relaxed) {
        // the reader hands out samples in file order, except that one stream may end before the other
        let which = if v_done { ai } else if a_done { vi } else { MF_SOURCE_READER_ANY_STREAM.0 as u32 };
        let (mut idx, mut fl, mut ts, mut sm) = (0u32, 0u32, 0i64, None);
        rd.ReadSample(which, 0, Some(&mut idx), Some(&mut fl), Some(&mut ts), Some(&mut sm)).map_err(e("read"))?;
        turn += 1;
        let Some(sm) = sm else {
            if fl & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { if is_video(&rd, idx) { v_done = true } else { a_done = true } }
            if turn > 10_000_000 { return Err("endless".into()) }
            continue;
        };
        let b = sm.ConvertToContiguousBuffer().map_err(e("sample"))?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
        b.Lock(&mut p, None, Some(&mut n)).map_err(e("sample"))?;
        let d = std::slice::from_raw_parts(p, n as usize);
        let part = if is_video(&rd, idx) {
            let row = stride.unsigned_abs() as usize;
            let mut px = Vec::with_capacity(w * h * 4);
            if d.len() >= row * h { for y in 0..h { let y = if stride < 0 { h - 1 - y } else { y }; px.extend_from_slice(&d[y * row..y * row + w * 4]) } }
            Part::Video(ts as f64 / 1e4, px)
        } else { Part::Audio(d.to_vec()) };
        let _ = b.Unlock();
        if matches!(&part, Part::Video(_, p) if p.is_empty()) { continue }
        if out.send(part).is_err() { break }
    }
    Ok(())
}
unsafe fn is_video(rd: &IMFSourceReader, idx: u32) -> bool {
    rd.GetCurrentMediaType(idx).and_then(|t| t.GetGUID(&MF_MT_MAJOR_TYPE)).map(|g| g == MFMediaType_Video).unwrap_or(false)
}

/// Sound output, which is also the clock the pictures follow.
struct Sound { h: HWAVEOUT, bufs: VecDeque<(Box<WAVEHDR>, Vec<u8>)>, fill: Vec<u8>, silent: bool, queued: u64, seen: u32, seen_at: f64, started: bool, t0: f64, last: f64, peak: i32 }
impl Sound {
    unsafe fn open() -> Sound {
        let f = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
        let mut h = HWAVEOUT::default();
        let r = waveOutOpen(Some(&mut h), WAVE_MAPPER, &f, 0, 0, CALLBACK_NULL);
        if r != 0 { note!("movie: no sound output, error {r}"); h = HWAVEOUT::default() }
        // tests run while somebody uses the computer: same path, but silence
        let silent = api().testing != 0 && std::env::var("HYPE_SOUND").map_or(true, |v| v != "1");
        Sound { h, bufs: VecDeque::new(), fill: vec![], silent, queued: 0, seen: 0, seen_at: 0.0, started: false, t0: pace::now(), last: 0.0, peak: 0 }
    }
    unsafe fn add(&mut self, d: &[u8]) { self.fill.extend_from_slice(d); if self.fill.len() >= RATE as usize * 4 / 20 { self.flush() } }
    unsafe fn flush(&mut self) {
        let mut d = std::mem::take(&mut self.fill);
        if d.is_empty() || self.h.is_invalid() { return }
        self.peak = d.chunks_exact(2).fold(self.peak, |m, b| m.max((i16::from_le_bytes([b[0], b[1]]) as i32).abs()));
        if self.silent { d.fill(0) }
        let mut b = Box::new(WAVEHDR { lpData: windows::core::PSTR(d.as_mut_ptr()), dwBufferLength: d.len() as u32, ..Default::default() });
        let n = std::mem::size_of::<WAVEHDR>() as u32;
        if waveOutPrepareHeader(self.h, &mut *b, n) == 0 && waveOutWrite(self.h, &mut *b, n) == 0 { self.queued += d.len() as u64 / 4; self.bufs.push_back((b, d)) }
        while self.bufs.front().is_some_and(|b| b.0.dwFlags & 1 != 0) { let mut b = self.bufs.pop_front().unwrap(); waveOutUnprepareHeader(self.h, &mut *b.0, n); }
    }
    /// Position in ms. The device reports it in steps, and stops at the end or when it is unplugged; the clock goes on.
    unsafe fn time(&mut self) -> f64 {
        let now = pace::now();
        if !self.h.is_invalid() {
            let mut m = MMTIME { wType: TIME_SAMPLES, ..Default::default() };
            if waveOutGetPosition(self.h, &mut m, std::mem::size_of::<MMTIME>() as u32) == 0 && m.wType == TIME_SAMPLES {
                let s = m.u.sample;
                if s != self.seen { self.seen = s; self.seen_at = now; self.started = true }
            }
        }
        if !self.started {
            if self.h.is_invalid() || now - self.t0 > 1500.0 { self.started = true; self.seen_at = now } else { return 0.0 }
        }
        self.last = self.last.max(self.seen as f64 * 1000.0 / RATE as f64 + now - self.seen_at);
        self.last
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        if self.h.is_invalid() { return }
        unsafe {
            waveOutReset(self.h);
            for b in &mut self.bufs { waveOutUnprepareHeader(self.h, &mut *b.0, std::mem::size_of::<WAVEHDR>() as u32); }
            waveOutClose(self.h);
        }
    }
}

// ---- skipping ----
static mut BOARD: [u8; 256] = [0; 256];
static mut READS: u32 = 0;
/// The keyboard as the game read it, without the gamepad's keys.
pub unsafe fn see(state: *const u8) { std::ptr::copy_nonoverlapping(state, std::ptr::addr_of_mut!(BOARD) as *mut u8, 256); READS += 1; }
/// Escape, Enter, Space or Backspace, or a button of the gamepad.
unsafe fn pressed(c: *mut Cpu, test: bool) -> bool {
    call(c, 0x4a5ad0, &[]);
    let board = &*std::ptr::addr_of!(BOARD);
    let mut k = [0x01, 0x1c, 0x39, 0x0e].iter().any(|k| board[*k] & 0x80 != 0);
    if let Some(w) = render::window() { if GetForegroundWindow() == w { k |= [0x1b, 0x0d, 0x20, 0x08].iter().any(|v| GetAsyncKeyState(*v) as u16 & 0x8000 != 0) } }
    k || test || HIT.swap(false, Ordering::Relaxed) || pad::p().any_button()
}
/// A key message for one of these keys arrived. During the logo the game has not opened the keyboard yet, and the window lives in another thread.
static HIT: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn on_message(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let m = &*(l.0 as *const MSG);
    // bit 30: the key was already down before
    if code >= 0 && m.message == WM_KEYDOWN && m.lParam.0 & 1 << 30 == 0 && [0x1b, 0x0d, 0x20, 0x08].contains(&m.wParam.0) { HIT.store(true, Ordering::Relaxed) }
    CallNextHookEx(None, code, w, l)
}
unsafe fn pump() { let mut m = MSG::default(); while PeekMessageA(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageA(&m); } }
fn env(k: &str) -> Option<String> { std::env::var(k).ok().filter(|v| !v.is_empty()) }

unsafe fn play(c: *mut Cpu, name: &str, path: PathBuf) {
    let Some(wnd) = render::window() else { note!("movie {name}: no window yet"); return };
    let listen = SetWindowsHookExW(WH_GETMESSAGE, Some(on_message), None, GetWindowThreadProcessId(wnd, None));
    HIT.store(false, Ordering::Relaxed);
    note!("movie {name}: {}", path.display());
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx): (SyncSender<Part>, Receiver<Part>) = sync_channel(8);
    let st = stop.clone();
    let th = std::thread::spawn(move || {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let r = decode(path, &tx, &st);
        let _ = tx.send(match r { Ok(_) => Part::End, Err(e) => Part::Fail(e) });
        CoUninitialize();
    });
    // the game's own sound rests meanwhile, as with the original player
    call(c, 0x4f67d0, &[]);
    let busy = api().busy;
    // test aids: HYPE_MOVIESHOTS=folder,seconds between pictures  HYPE_MOVIESKIP=seconds until a key is pressed
    let shots = env("HYPE_MOVIESHOTS").and_then(|v| v.rsplit_once(',').map(|(a, b)| (a.to_string(), b.parse::<f64>().unwrap_or(10.0) * 1000.0)));
    let skip_at = env("HYPE_MOVIESKIP").filter(|_| !crate::engine::playing()).and_then(|v| v.parse::<f64>().ok()).map(|v| v * 1000.0);
    let stem = name.split('.').next().unwrap_or(name).to_string();
    let mut next_shot = 1000.0;
    let (mut film, mut snd): (Option<render::Film>, Option<Sound>) = (None, None);
    let mut q: VecDeque<(f64, Vec<u8>)> = VecDeque::new();
    let (mut end, mut shown, mut dropped, mut worst, mut t) = (false, 0u32, 0u32, 0f64, 0f64);
    let mut free = false; // keys held from before do not count until they were released
    let mut why = "played to the end";
    let reads = READS;
    let mut polled = 0.0;
    loop {
        *busy = 1;
        pump();
        while !end && q.len() < 6 {
            match rx.try_recv() {
                Ok(Part::Size(w, h)) => film = render::film(w, h),
                Ok(Part::Video(t, p)) => q.push_back((t, p)),
                Ok(Part::Audio(d)) => snd.get_or_insert_with(|| Sound::open()).add(&d),
                Ok(Part::End) => { end = true; if let Some(s) = &mut snd { s.flush() } }
                Ok(Part::Fail(e)) => { note!("movie {name}: {e}"); end = true; why = "stopped" }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => { end = true; why = "stopped" }
            }
        }
        // start when a few pictures are ready
        if shown > 0 || q.len() >= 4 || end { t = snd.get_or_insert_with(|| Sound::open()).time() }
        let mut due = None;
        while q.front().is_some_and(|f| f.0 <= t + 2.0) && (shown > 0 || q.len() >= 4 || end) { if due.is_some() { dropped += 1 } due = q.pop_front() }
        if let (Some((ft, px)), Some(f)) = (&due, &film) {
            if let Some((dir, step)) = &shots { if *ft >= next_shot { render::capture(&format!("{dir}\\{stem}_{:03}.png", (*ft / 1000.0) as u32)); next_shot += step } }
            render::show_film(f, Some(px));
            if shown > 5 { worst = worst.max((t - ft).abs()) }
            shown += 1;
        } else { std::thread::sleep(std::time::Duration::from_millis(2)) }
        if end && q.is_empty() && due.is_none() {
            let left = snd.as_mut().map_or(0.0, |s| s.queued as f64 * 1000.0 / RATE as f64);
            if t + 1.0 >= left || t > left + 500.0 || film.is_none() { break }
        }
        let now = pace::now();
        if now - polled > 12.0 {
            polled = now;
            pad::p().ahead = (t * 0.06) as u32;
            let p = pressed(c, skip_at.is_some_and(|s| t > s && t < s + 300.0));
            if !p { free = true } else if free { why = "skipped"; break }
            // the window was closed: the game notices this itself and changes its state
            call(c, 0x401510, &[]);
            if r8(crate::engine::MODE) == 2 { why = "closed"; break }
        }
    }
    let peak = snd.as_ref().map_or(0, |s| s.peak * 100 / 32768);
    drop(snd);
    if let Some(f) = &film { render::show_film(f, None) }
    stop.store(true, Ordering::Relaxed);
    drop(rx);
    let _ = th.join();
    // the key that skipped the movie must not act in the game
    let t1 = pace::now();
    while why == "skipped" && pace::now() - t1 < 1500.0 && pressed(c, false) { *busy = 1; pump(); std::thread::sleep(std::time::Duration::from_millis(12)) }
    pad::p().ahead = 0;
    if let Ok(h) = listen { let _ = UnhookWindowsHookEx(h); }
    call(c, 0x4f6800, &[]);
    *busy = 0;
    note!("movie {name}: {why} after {:.1} s, {shown} pictures shown, {dropped} left out, at most {worst:.0} ms from the sound, loudest {peak}%, keyboard read {} times", t / 1000.0, READS - reads);
}
