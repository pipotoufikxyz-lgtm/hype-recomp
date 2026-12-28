//! Settings from Hype_recomp.ini. Every value can be overridden for tests with an environment variable HYPE_<NAME>.
use std::collections::HashMap;

pub struct Config {
    pub movies: bool,
    pub windowed: bool,
    pub window: Option<(i32, i32)>,
    pub render: Option<(u32, u32)>,
    pub scale: f32,
    pub aspect: Option<f32>,
    pub widescreen: bool,
    pub hud_corners: bool,
    pub msaa: u32,
    pub aniso: u32,
    pub vsync: bool,
    pub rate: Option<f64>,
    pub smooth: bool,
    pub gamepad: bool,
    pub deadzone: f32,
    pub rumble: bool,
    pub free_camera: bool,
    pub cam_return: bool,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_invert_x: bool,
    pub cam_invert_y: bool,
    pub buttons: HashMap<String, String>,
}
static mut CFG: Option<Config> = None;
pub fn cfg() -> &'static mut Config { unsafe { (*std::ptr::addr_of_mut!(CFG)).as_mut().expect("settings not loaded") } }

fn pair(s: &str) -> Option<(f32, f32)> {
    let (a, b) = s.split_once(['x', 'X', ':'])?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}
pub fn load(path: &str) {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let mut m: HashMap<String, String> = HashMap::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with(';') || l.starts_with('#') { continue }
        if let Some((k, v)) = l.split_once('=') {
            m.insert(k.trim().to_ascii_lowercase(), v.split(';').next().unwrap_or("").trim().to_string());
        }
    }
    let get = |k: &str, d: &str| -> String {
        std::env::var(format!("HYPE_{}", k.to_ascii_uppercase())).ok().or_else(|| m.get(&k.to_ascii_lowercase()).cloned()).filter(|v| !v.is_empty()).unwrap_or_else(|| d.to_string())
    };
    let on = |k: &str, d: &str| matches!(get(k, d).to_ascii_lowercase().as_str(), "1" | "yes" | "on" | "true");
    let num = |k: &str, d: f32| get(k, "").parse().unwrap_or(d);
    let auto = |v: String| if v.eq_ignore_ascii_case("auto") { None } else { Some(v) };
    let buttons = m.iter().filter_map(|(k, v)| k.strip_prefix("pad_").map(|b| (b.to_string(), v.to_ascii_lowercase()))).collect();
    let c = Config {
        movies: on("Movies", "1"),
        windowed: on("Windowed", "0"),
        window: auto(get("WindowSize", "auto")).and_then(|v| pair(&v)).map(|(a, b)| (a as i32, b as i32)),
        render: auto(get("Resolution", "auto")).and_then(|v| pair(&v)).map(|(a, b)| (a as u32, b as u32)),
        scale: num("RenderScale", 1.0).clamp(0.25, 4.0),
        aspect: auto(get("AspectRatio", "auto")).and_then(|v| pair(&v)).map(|(a, b)| a / b),
        widescreen: on("Widescreen", "1"),
        hud_corners: on("HudInCorners", "1"),
        msaa: num("Antialiasing", 4.0) as u32,
        aniso: num("Anisotropy", 16.0) as u32,
        vsync: on("VSync", "1"),
        rate: auto(get("FrameRate", "auto")).and_then(|v| v.parse().ok()),
        smooth: on("SmoothMotion", "1"),
        gamepad: on("Gamepad", "1"),
        deadzone: num("StickDeadzone", 0.24).clamp(0.05, 0.9),
        rumble: on("Rumble", "1"),
        free_camera: on("FreeCamera", "1"),
        cam_return: on("CameraReturns", "1"),
        cam_x: num("CameraSpeedX", 1.0),
        cam_y: num("CameraSpeedY", 1.0),
        cam_invert_x: on("CameraInvertX", "0"),
        cam_invert_y: on("CameraInvertY", "0"),
        buttons,
    };
    unsafe { CFG = Some(c) }
}
