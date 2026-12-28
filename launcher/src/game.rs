//! The installed game: its folder, language versions, settings, the disc it asks for, and starting it.
use crate::install::{version, MODERN};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::Storage::Vhd::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};

/// The settings the launcher shows, with the values it accepts.
pub const SETTINGS: &[(&str, &str)] = &[
    ("Windowed", "0"), ("Widescreen", "1"), ("AspectRatio", "auto"), ("FrameRate", "auto"), ("Antialiasing", "4"), ("RenderScale", "1"), ("HudInCorners", "1"), ("Movies", "1"),
    ("FreeCamera", "1"), ("CameraReturns", "1"), ("CameraInvertX", "0"), ("CameraInvertY", "0"), ("CameraSpeedX", "1.0"), ("CameraSpeedY", "1.0"), ("Rumble", "1"),
];

pub fn folder(home: &Path, language: &str) -> PathBuf { home.join("game").join("Languages").join(language) }
pub fn installed(home: &Path) -> bool { home.join("game").join("Hype_recomp.exe").exists() && !languages(home).is_empty() }
pub fn outdated(home: &Path) -> bool { fs::read_to_string(home.join("game").join("version.txt")).map_or(true, |v| v.trim() != version()) }
pub fn languages(home: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(home.join("game").join("Languages")).into_iter().flatten().flatten()
        .filter(|e| e.path().join("Gamedata").is_dir() && e.path().join("UbiSoft").join("ubi.ini").exists()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort_by_key(|l| (l != "English", l.clone()));
    v
}
pub fn has_movies(home: &Path, language: &str) -> bool { fs::read_dir(folder(home, language).join("Gamedata").join("Videos")).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x == "mp4")) }

fn ini(home: &Path) -> PathBuf { home.join("game").join("Hype_recomp.ini") }
pub fn setting(home: &Path, key: &str) -> Option<String> {
    fs::read_to_string(ini(home)).ok()?.lines().find_map(|l| { let (k, v) = l.split_once('=')?; (k.trim().eq_ignore_ascii_case(key)).then(|| v.split(';').next().unwrap_or("").trim().to_string()) })
}
/// Changes one line and leaves the rest of the file, with its explanations, as it is.
pub fn set(home: &Path, key: &str, value: &str) -> Result<(), String> {
    let p = ini(home);
    let old = fs::read_to_string(&p).map_err(|e| format!("The settings cannot be read: {e}"))?;
    fs::write(&p, with(&old, key, value)).map_err(|e| format!("The settings cannot be saved: {e}"))
}
fn with(old: &str, key: &str, value: &str) -> String {
    let end = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = false;
    let mut v: Vec<String> = old.lines().map(|l| if !found && l.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key)) { found = true; format!("{key}={value}") } else { l.to_string() }).collect();
    if !found {
        let part = if key.starts_with("Camera") || ["FreeCamera", "Rumble"].contains(&key) { "[Gamepad]" } else if ["Language", "Movies"].contains(&key) { "[Game]" } else { "[Video]" };
        match v.iter().position(|l| l.trim() == part) { Some(i) => v.insert(i + 1, format!("{key}={value}")), None => { v.push(part.into()); v.push(format!("{key}={value}")) } }
    }
    v.join(end) + end
}
pub fn language(home: &Path) -> String {
    let all = languages(home);
    setting(home, "Language").and_then(|s| all.iter().find(|l| l.eq_ignore_ascii_case(&s)).cloned()).or_else(|| all.first().cloned()).unwrap_or_default()
}

/// Writes the settings file of the original game. It holds full paths, so it is written again before every start.
pub fn prepare(home: &Path, language: &str) -> Result<(), String> {
    let d = folder(home, language);
    let text = format!("[SYSTEM]\r\nMemory=255\r\nMMX=1\r\nWindows colors=34\r\n\r\n[INSTALLED PRODUCTS]\r\nHype - The Time Quest\r\n\r\n[Hype - The Time Quest]\r\nPlayVideo=0\r\nSoundStream=1\r\nSoundOnHD=1\r\nMaxRAMForAGP=AUTO\r\nMipMapping=AUTO\r\nLowGraphicMode=0\r\nChangeMapMusic=0\r\nComplete=1\r\nLanguage={language}\r\nConfiguration=1\r\nVolumeName=Hype\r\nExecutableType=3DFX\r\nSrcDataPath={}\\Gamedata\\\r\nDirectory={}\\\r\nForceVideoMode=DXMedia\r\n\r\n[OSD]\r\nValid=TRUE\r\n", d.display(), home.join("game").display());
    for x in ["UbiSoft", "Gamedata\\SaveGame\\HYPE", "Gamedata\\Videos"] { fs::create_dir_all(d.join(x)).map_err(|e| format!("{} cannot be created: {e}", d.join(x).display()))?; }
    fs::write(d.join("UbiSoft").join("ubi.ini"), text).map_err(|e| format!("The game's settings cannot be written: {e}"))
}

/// A drive that holds the game's disc.
pub fn disc_drive() -> Option<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26).filter(|i| mask >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i as u8) as char)).find(|r| unsafe {
        let h = HSTRING::from(r.as_str());
        let mut name = [0u16; 64];
        GetDriveTypeW(&h) == 5 && GetVolumeInformationW(&h, Some(&mut name), None, None, None, None).is_ok() && String::from_utf16_lossy(&name).trim_end_matches('\0').eq_ignore_ascii_case("HYPE")
    }).map(PathBuf::from)
}
/// Free bytes on the drive of a folder that may not exist yet.
pub fn free(p: &Path) -> Option<u64> {
    let p = p.ancestors().find(|a| a.is_dir())?;
    let mut n = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(p.as_os_str()), Some(&mut n), None, None).ok()? };
    Some(n)
}

/// A mounted disc image. Windows ejects it when this is dropped, and also if the launcher should crash.
struct Mounted(HANDLE);
impl Drop for Mounted { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
fn mount(iso: &Path) -> Result<Mounted, String> {
    let kind = VIRTUAL_STORAGE_TYPE { DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO, VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT };
    unsafe {
        let mut h = HANDLE::default();
        OpenVirtualDisk(&kind, &HSTRING::from(iso.as_os_str()), VIRTUAL_DISK_ACCESS_ATTACH_RO | VIRTUAL_DISK_ACCESS_GET_INFO, OPEN_VIRTUAL_DISK_FLAG_NONE, None, &mut h).ok().map_err(|e| format!("The disc image cannot be opened: {}", e.message()))?;
        let m = Mounted(h);
        AttachVirtualDisk(h, None, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY, 0, None, None).ok().map_err(|e| format!("Windows cannot mount the disc image: {}", e.message()))?;
        for _ in 0..100 { if disc_drive().is_some() { return Ok(m); } std::thread::sleep(Duration::from_millis(100)); }
    }
    Err("The disc image was mounted, but no drive with the game's disc appeared.".into())
}

/// Starts the game and waits until it ends. `started` runs as soon as the program is up.
pub fn play(home: &Path, started: impl FnOnce()) -> Result<(), String> {
    let (g, l) = (home.join("game"), language(home));
    let dir = folder(home, &l);
    if fs::read(g.join("hype_modern.dll")).map_or(true, |b| b != MODERN) && !home.join(".git").exists() { fs::write(g.join("hype_modern.dll"), MODERN).map_err(|e| format!("hype_modern.dll cannot be updated: {e}"))?; }
    prepare(home, &l)?;
    let mut disc = None;
    if disc_drive().is_none() {
        let own = home.join("disc").join(format!("{l}.iso"));
        let any = || fs::read_dir(home.join("disc")).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("iso")));
        let iso = if own.exists() { Some(own) } else { any() }.ok_or("The game asks for its disc. Insert it, or add its image under Versions.")?;
        disc = Some(mount(&iso)?);
    }
    let _ = fs::remove_file(g.join("recomp.log"));
    let mut p = std::process::Command::new(g.join("Hype_recomp.exe")).current_dir(&dir).env("__COMPAT_LAYER", "RunAsInvoker").spawn().map_err(|e| format!("The game could not be started: {e}. A virus scanner may have blocked it."))?;
    started();
    let s = p.wait().map_err(|e| e.to_string())?;
    drop(disc);
    if s.success() { return Ok(()); }
    let log = fs::read(g.join("recomp.log")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    Err(format!("The game stopped with a problem. The details are in {}. {}", g.join("recomp.log").display(), log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("")))
}

pub fn shortcut(target: &Path) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let desk = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let to = PathBuf::from(desk.to_string().unwrap_or_default()).join("Hype The Time Quest.lnk");
        CoTaskMemFree(Some(desk.0 as *const _));
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(target.as_os_str()))?;
        if let Some(d) = target.parent() { l.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?; }
        l.SetDescription(windows::core::w!("Hype: The Time Quest"))?;
        l.cast::<IPersistFile>()?.Save(PCWSTR(HSTRING::from(to.as_os_str()).as_ptr()), true)
    }
}

#[cfg(test)]
mod tests {
    use super::with;
    #[test]
    fn settings_keep_their_comments() {
        let t = "; about\r\n[Game]\r\nLanguage=auto\r\n[Video]\r\n; Pictures\r\nFrameRate=auto\r\n";
        assert_eq!(with(t, "FrameRate", "120"), "; about\r\n[Game]\r\nLanguage=auto\r\n[Video]\r\n; Pictures\r\nFrameRate=120\r\n");
        assert_eq!(with(t, "Movies", "0"), "; about\r\n[Game]\r\nMovies=0\r\nLanguage=auto\r\n[Video]\r\n; Pictures\r\nFrameRate=auto\r\n");
        assert_eq!(with("", "Rumble", "0"), "[Gamepad]\nRumble=0\n");
    }
}
