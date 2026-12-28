//! Direct3D 11 back end: draws the recorded Glide commands at any size and presents them.
use crate::config::cfg;
use crate::glide::g;
use std::collections::HashMap;
use windows::core::{s, Interface, PCSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq)]
pub struct State {
    pub cc: [u8; 5], pub ac: [u8; 5], pub tc: [u8; 4], pub blend: [u8; 4],
    pub depth_on: bool, pub depth_mask: bool, pub depth_func: u8, pub bias: i32,
    pub color_mask: bool, pub alpha_mask: bool,
    pub at_func: u8, pub at_ref: u8,
    pub chroma_on: bool, pub chroma: u32, pub constant: u32,
    pub fog: u8, pub fog_color: u32, pub fog_table: u32,
    pub tex: u32, pub tex_size: [u16; 2], pub clamp: [u8; 2], pub linear: bool, pub image: bool,
}
impl Default for State {
    fn default() -> Self {
        State { cc: [3, 8, 1, 1, 0], ac: [3, 8, 1, 0, 0], tc: [1, 0, 1, 0], blend: [4, 0, 4, 0], depth_on: false, depth_mask: false, depth_func: 1, bias: 0,
            color_mask: true, alpha_mask: false, at_func: 7, at_ref: 0, chroma_on: false, chroma: 0, constant: 0xffff_ffff, fog: 0, fog_color: 0, fog_table: 0,
            tex: 0, tex_size: [256, 256], clamp: [0, 0], linear: true, image: false }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vtx { pub x: f32, pub y: f32, pub z: f32, pub q: f32, pub col: [f32; 4], pub s: f32, pub t: f32 }
#[derive(Clone, Copy)]
pub struct Draw { pub state: State, pub first: u32, pub count: u32 }
#[derive(Clone, Copy)]
pub enum Cmd { Draw(Draw), Clear { color: Option<u32>, depth: Option<f32> } }
pub struct Tex { pub w: u32, pub h: u32, pub format: i32, pub levels: u32, pub bytes: u32, pub data: Vec<u8>, pub id: u32, pub pal: u32 }

struct Gpu { base: Option<ID3D11ShaderResourceView>, keyed: Option<(u32, ID3D11ShaderResourceView)>, px: Vec<u8>, w: u32, h: u32, levels: u32, last: u32, fmt: i32 }

#[repr(C)]
#[derive(Clone, Copy)]
struct Consts { constant: [f32; 4], chroma: [f32; 4], fog_color: [f32; 4], cc: [i32; 4], ac: [i32; 4], tc: [i32; 4], misc: [i32; 4], misc2: [i32; 4], scale: [f32; 4], fog: [[f32; 4]; 16] }

pub struct Render {
    hwnd: HWND, dev: ID3D11Device, ctx: ID3D11DeviceContext, swap: IDXGISwapChain1,
    pub win: (u32, u32), pub size: (u32, u32), rect: (f32, f32, f32, f32), aspect: f32,
    samples: u32, color: ID3D11Texture2D, color_v: ID3D11RenderTargetView, depth_v: ID3D11DepthStencilView,
    flat: ID3D11Texture2D, flat_v: ID3D11ShaderResourceView,
    vs: ID3D11VertexShader, ps: ID3D11PixelShader, vs_out: ID3D11VertexShader, ps_out: ID3D11PixelShader, layout: ID3D11InputLayout,
    vb: ID3D11Buffer, vb_cap: u32, cb: ID3D11Buffer, cb_out: ID3D11Buffer, raster: ID3D11RasterizerState,
    blends: HashMap<[u8; 6], ID3D11BlendState>, depths: HashMap<(bool, bool, u8), ID3D11DepthStencilState>, samplers: HashMap<([u8; 2], bool), ID3D11SamplerState>,
    tex: Vec<Gpu>, by_hash: HashMap<u64, u32>, white: ID3D11ShaderResourceView, frame: u32,
    pub shot: Option<String>, tearing: bool, pub occluded: bool,
}
static mut R: Option<Render> = None;
fn r() -> Option<&'static mut Render> { unsafe { (*std::ptr::addr_of_mut!(R)).as_mut() } }
/// Width / height of the picture.
pub fn aspect() -> f32 { r().map_or(4.0 / 3.0, |r| r.aspect) }
pub fn window() -> Option<HWND> { r().map(|r| r.hwnd) }
pub fn capture(path: &str) { if let Some(r) = r() { r.shot = Some(path.to_string()) } }

const SHADER: &str = include_str!("shader.hlsl");

fn check<T>(what: &str, v: windows::core::Result<T>) -> T {
    v.unwrap_or_else(|e| {
        note!("STOP: {what}: {e}");
        let m: Vec<u16> = format!("The graphics card could not be used ({what}).\n{e}\0").encode_utf16().collect();
        unsafe {
            if std::env::var_os("HYPE_QUIET").is_none() { MessageBoxW(None, windows::core::PCWSTR(m.as_ptr()), windows::core::w!("Hype"), MB_ICONERROR); }
            windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), 1).ok();
        }
        unreachable!()
    })
}
unsafe fn compile(entry: PCSTR, target: PCSTR) -> ID3DBlob {
    let (mut b, mut e) = (None, None);
    let x = D3DCompile(SHADER.as_ptr() as _, SHADER.len(), s!("shader"), None, None, entry, target, 0, 0, &mut b, Some(&mut e));
    if x.is_err() { if let Some(e) = e { note!("shader: {}", String::from_utf8_lossy(std::slice::from_raw_parts(e.GetBufferPointer() as *const u8, e.GetBufferSize()))) } }
    check("shader", x);
    b.unwrap()
}
unsafe fn blob(b: &ID3DBlob) -> &[u8] { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }

/// Exact refresh rate of the screen the window is on.
pub fn refresh() -> f64 {
    unsafe {
        let mut t = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
        if DwmGetCompositionTimingInfo(None, &mut t).is_ok() {
            let (a, b) = (std::ptr::addr_of!(t.rateRefresh.uiNumerator).read_unaligned(), std::ptr::addr_of!(t.rateRefresh.uiDenominator).read_unaligned());
            if b != 0 && a / b >= 24 { return a as f64 / b as f64 }
        }
        let mut m = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut m).as_bool() && m.dmDisplayFrequency >= 24 { m.dmDisplayFrequency as f64 } else { 60.0 }
    }
}

unsafe fn place(hwnd: HWND) -> (u32, u32) {
    let c = cfg();
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    let m = mi.rcMonitor;
    let (mw, mh) = (m.right - m.left, m.bottom - m.top);
    let (w, h) = c.window.filter(|_| c.windowed || crate::guest::api().testing != 0).unwrap_or(if c.windowed { (mw * 3 / 4, mh * 3 / 4) } else { (mw, mh) });
    let vis = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0;
    if c.windowed {
        let st = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        SetWindowLongW(hwnd, GWL_STYLE, (st.0 | vis) as i32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, 0);
        let mut q = RECT { left: 0, top: 0, right: w, bottom: h };
        let _ = AdjustWindowRectEx(&mut q, st, false, WINDOW_EX_STYLE(0));
        let (ow, oh) = (q.right - q.left, q.bottom - q.top);
        let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, m.left + (mw - ow) / 2, m.top + (mh - oh) / 2, ow, oh, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    } else {
        SetWindowLongW(hwnd, GWL_STYLE, (WS_POPUP.0 | WS_CLIPSIBLINGS.0 | vis) as i32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, 0);
        let _ = SetWindowPos(hwnd, HWND_TOP, m.left, m.top, w, h, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    }
    let mut q = RECT::default();
    let _ = GetClientRect(hwnd, &mut q);
    ((q.right - q.left).max(64) as u32, (q.bottom - q.top).max(64) as u32)
}

pub fn open(hwnd: u32) { unsafe {
    let hwnd = HWND(hwnd as usize as *mut _);
    if r().is_some() { place(hwnd); return }
    let c = cfg();
    let win = place(hwnd);
    let (mut dev, mut ctx) = (None, None);
    let lv = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut x = D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, D3D11_CREATE_DEVICE_SINGLETHREADED, Some(&lv), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx));
    if x.is_err() { x = D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, None, D3D11_CREATE_DEVICE_SINGLETHREADED, Some(&lv), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)) }
    check("start Direct3D 11", x);
    let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.unwrap(), ctx.unwrap());
    let dxgi: IDXGIDevice1 = check("DXGI", dev.cast());
    let ad = check("adapter", dxgi.GetAdapter());
    let fac: IDXGIFactory2 = check("factory", ad.GetParent());
    let tearing = !c.vsync && fac.cast::<IDXGIFactory5>().map(|f| { let mut b = BOOL(0); f.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, &mut b as *mut _ as _, 4).is_ok() && b.as_bool() }).unwrap_or(false);
    let d = DXGI_SWAP_CHAIN_DESC1 { Width: win.0, Height: win.1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 3, Scaling: DXGI_SCALING_STRETCH, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, Flags: if tearing { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32 } else { 0 }, ..Default::default() };
    let swap = check("swap chain", fac.CreateSwapChainForHwnd(&dev, hwnd, &d, None, None));
    let _ = fac.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);
    let _ = dxgi.SetMaximumFrameLatency(1);

    // picture shape: the whole window, or the requested shape centred in it
    let wa = win.0 as f32 / win.1 as f32;
    let want = if c.widescreen { c.aspect.unwrap_or(wa) } else { 4.0 / 3.0 }.max(4.0 / 3.0);
    let (rw, rh) = if wa > want { (win.1 as f32 * want, win.1 as f32) } else { (win.0 as f32, win.0 as f32 / want) };
    let rect = (((win.0 as f32 - rw) / 2.0).round(), ((win.1 as f32 - rh) / 2.0).round(), rw.round(), rh.round());
    let base = c.render.unwrap_or((rect.2 as u32, rect.3 as u32));
    let base = if c.render.is_some() { ((base.1 as f32 * want).round() as u32, base.1) } else { base };
    let size = (((base.0 as f32 * c.scale) as u32).clamp(320, 16384), ((base.1 as f32 * c.scale) as u32).clamp(240, 16384));

    let mut samples = match c.msaa { 0 | 1 => 1, 2 | 3 => 2, 4..=7 => 4, _ => 8 };
    while samples > 1 && dev.CheckMultisampleQualityLevels(DXGI_FORMAT_R8G8B8A8_UNORM, samples).unwrap_or(0) == 0 { samples /= 2 }
    let tex2 = |fmt: DXGI_FORMAT, n: u32, bind: u32| {
        let d = D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: fmt, SampleDesc: DXGI_SAMPLE_DESC { Count: n, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: bind, ..Default::default() };
        let mut t = None; check("render target", dev.CreateTexture2D(&d, None, Some(&mut t))); t.unwrap()
    };
    let color = tex2(DXGI_FORMAT_R8G8B8A8_UNORM, samples, D3D11_BIND_RENDER_TARGET.0 as u32);
    let depth = tex2(DXGI_FORMAT_D32_FLOAT, samples, D3D11_BIND_DEPTH_STENCIL.0 as u32);
    let flat = tex2(DXGI_FORMAT_R8G8B8A8_UNORM, 1, (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32);
    let (mut color_v, mut depth_v, mut flat_v) = (None, None, None);
    check("view", dev.CreateRenderTargetView(&color, None, Some(&mut color_v)));
    check("view", dev.CreateDepthStencilView(&depth, None, Some(&mut depth_v)));
    check("view", dev.CreateShaderResourceView(&flat, None, Some(&mut flat_v)));

    let (bv, bp, bvo, bpo) = (compile(s!("vs"), s!("vs_4_0")), compile(s!("ps"), s!("ps_4_0")), compile(s!("vs_out"), s!("vs_4_0")), compile(s!("ps_out"), s!("ps_4_0")));
    let (mut vs, mut ps, mut vso, mut pso, mut layout) = (None, None, None, None, None);
    check("shader", dev.CreateVertexShader(blob(&bv), None, Some(&mut vs)));
    check("shader", dev.CreatePixelShader(blob(&bp), None, Some(&mut ps)));
    check("shader", dev.CreateVertexShader(blob(&bvo), None, Some(&mut vso)));
    check("shader", dev.CreatePixelShader(blob(&bpo), None, Some(&mut pso)));
    let el = |n: PCSTR, f: DXGI_FORMAT, o: u32| D3D11_INPUT_ELEMENT_DESC { SemanticName: n, SemanticIndex: 0, Format: f, InputSlot: 0, AlignedByteOffset: o, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, InstanceDataStepRate: 0 };
    check("layout", dev.CreateInputLayout(&[el(s!("POS"), DXGI_FORMAT_R32G32B32A32_FLOAT, 0), el(s!("COL"), DXGI_FORMAT_R32G32B32A32_FLOAT, 16), el(s!("TEX"), DXGI_FORMAT_R32G32_FLOAT, 32)], blob(&bv), Some(&mut layout)));
    let buf = |n: u32, bind: D3D11_BIND_FLAG| { let d = D3D11_BUFFER_DESC { ByteWidth: n, Usage: D3D11_USAGE_DYNAMIC, BindFlags: bind.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() }; let mut b = None; check("buffer", dev.CreateBuffer(&d, None, Some(&mut b))); b.unwrap() };
    let vb_cap = 120_000u32;
    let rd = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: BOOL(0), MultisampleEnable: BOOL((samples > 1) as i32), ..Default::default() };
    let mut raster = None; check("rasteriser", dev.CreateRasterizerState(&rd, Some(&mut raster)));
    let white = make_tex(&dev, &[255; 4], 1, 1, 1);
    note!("Direct3D 11: window {}x{}, picture {}x{} at {}x{}, {}x antialiasing, screen {:.2} Hz", win.0, win.1, rect.2, rect.3, size.0, size.1, samples, refresh());
    R = Some(Render {
        vb: buf(vb_cap * std::mem::size_of::<Vtx>() as u32, D3D11_BIND_VERTEX_BUFFER), vb_cap, cb: buf(std::mem::size_of::<Consts>() as u32, D3D11_BIND_CONSTANT_BUFFER), cb_out: buf(16, D3D11_BIND_CONSTANT_BUFFER),
        hwnd, dev, ctx, swap, win, size, rect, aspect: want, samples, color, color_v: color_v.unwrap(), depth_v: depth_v.unwrap(), flat, flat_v: flat_v.unwrap(),
        vs: vs.unwrap(), ps: ps.unwrap(), vs_out: vso.unwrap(), ps_out: pso.unwrap(), layout: layout.unwrap(), raster: raster.unwrap(),
        blends: HashMap::new(), depths: HashMap::new(), samplers: HashMap::new(), tex: vec![Gpu { base: Some(white.clone()), keyed: None, px: vec![255; 4], w: 1, h: 1, levels: 1, last: 0, fmt: 10 }], by_hash: HashMap::new(), white, frame: 0,
        shot: None, tearing, occluded: false,
    });
    g().squeeze = (4.0 / 3.0) / want;
    let k = r().unwrap();
    k.ctx.ClearRenderTargetView(&k.color_v, &[0.0, 0.0, 0.0, 1.0]);
    k.ctx.ClearDepthStencilView(&k.depth_v, D3D11_CLEAR_DEPTH.0 as u32, 0.0, 0);
} }

unsafe fn make_tex(dev: &ID3D11Device, px: &[u8], w: u32, h: u32, levels: u32) -> ID3D11ShaderResourceView {
    let mut sub = Vec::new(); let (mut a, mut b, mut o) = (w, h, 0usize);
    for _ in 0..levels { sub.push(D3D11_SUBRESOURCE_DATA { pSysMem: px[o..].as_ptr() as _, SysMemPitch: a * 4, SysMemSlicePitch: 0 }); o += (a * b * 4) as usize; a = (a / 2).max(1); b = (b / 2).max(1) }
    let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: levels, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
    let (mut t, mut v) = (None, None);
    check("texture", dev.CreateTexture2D(&d, Some(sub.as_ptr()), Some(&mut t)));
    check("texture", dev.CreateShaderResourceView(t.as_ref().unwrap(), None, Some(&mut v)));
    v.unwrap()
}
fn e5(v: u32) -> u8 { ((v << 3) | (v >> 2)) as u8 }
fn e6(v: u32) -> u8 { ((v << 2) | (v >> 4)) as u8 }
fn rgb565(p: u32) -> [u8; 4] { [e5(p >> 11 & 31), e6(p >> 5 & 63), e5(p & 31), 255] }
fn decode(t: &Tex, pal: &[u32; 256], out: &mut Vec<u8>) {
    let n = (t.w * t.h) as usize;
    if t.format >= 8 {
        for i in 0..n {
            let p = t.data[i * 2] as u32 | (t.data[i * 2 + 1] as u32) << 8;
            out.extend(match t.format {
                0xb => [e5(p >> 10 & 31), e5(p >> 5 & 31), e5(p & 31), if p & 0x8000 != 0 { 255 } else { 0 }],
                0xc => [(p >> 8 & 15) as u8 * 17, (p >> 4 & 15) as u8 * 17, (p & 15) as u8 * 17, (p >> 12) as u8 * 17],
                0xd => [p as u8, p as u8, p as u8, (p >> 8) as u8],
                0xe => { let c = pal[(p & 255) as usize]; [(c >> 16) as u8, (c >> 8) as u8, c as u8, (p >> 8) as u8] }
                _ => rgb565(p),
            });
        }
    } else {
        for i in 0..n {
            let p = t.data[i] as u32;
            out.extend(match t.format {
                0 => [((p >> 5) * 255 / 7) as u8, ((p >> 2 & 7) * 255 / 7) as u8, ((p & 3) * 85) as u8, 255],
                2 => [p as u8; 4],
                4 => { let i = (p & 15) as u8 * 17; [i, i, i, (p >> 4) as u8 * 17] }
                5 => { let c = pal[p as usize]; [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255] }
                _ => [p as u8, p as u8, p as u8, 255],
            });
        }
    }
}
/// Fully transparent pixels take the colour of their neighbours, so filtering does not pull a fringe in.
fn bleed(px: &mut [u8], w: usize, h: usize) {
    if px.chunks_exact(4).all(|p| p[3] != 0) { return }
    for _ in 0..4 {
        let old = px.to_vec(); let mut again = false;
        for y in 0..h { for x in 0..w {
            let i = (y * w + x) * 4;
            if old[i + 3] != 0 || old[i] | old[i + 1] | old[i + 2] != 0 { continue }
            let (mut s, mut n) = ([0u32; 3], 0);
            for (dx, dy) in [(1, 0), (w - 1, 0), (0, 1), (0, h - 1)] {
                let j = ((y + dy) % h * w + (x + dx) % w) * 4;
                if old[j + 3] != 0 || old[j] | old[j + 1] | old[j + 2] != 0 { for k in 0..3 { s[k] += old[j + k] as u32 } n += 1 }
            }
            if n > 0 { for k in 0..3 { px[i + k] = (s[k] / n).max(1) as u8 } again = true }
        } }
        if !again { break }
    }
}
/// Append smaller levels down to 1x1; colour is weighted by alpha.
fn mips(px: &mut Vec<u8>, w: u32, h: u32) -> u32 {
    let (mut a, mut b, mut o, mut n) = (w as usize, h as usize, 0usize, 1);
    while a > 1 || b > 1 {
        let (na, nb) = ((a / 2).max(1), (b / 2).max(1));
        for y in 0..nb { for x in 0..na {
            let (mut s, mut al) = ([0u32; 3], 0u32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = o + ((y * 2 + dy).min(b - 1) * a + (x * 2 + dx).min(a - 1)) * 4;
                let wt = px[i + 3] as u32 + 1; al += px[i + 3] as u32;
                for k in 0..3 { s[k] += px[i + k] as u32 * wt }
            }
            let t = al + 4;
            px.extend([(s[0] / t) as u8, (s[1] / t) as u8, (s[2] / t) as u8, (al / 4) as u8]);
        } }
        o += a * b * 4; a = na; b = nb; n += 1;
    }
    n
}
fn hash(b: &[u8], seed: u64) -> u64 { b.chunks(8).fold(seed ^ 0xcbf2_9ce4_8422_2325, |h, c| { let mut v = [0u8; 8]; v[..c.len()].copy_from_slice(c); (h ^ u64::from_le_bytes(v)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29) }) }

fn add(px: Vec<u8>, w: u32, h: u32, levels: u32, key: Option<u64>, fmt: i32) -> u32 {
    let Some(r) = r() else { return 0 };
    let gp = Gpu { base: None, keyed: None, px, w, h, levels, last: r.frame, fmt };
    // reuse the slot of a texture nobody used for a long time
    let id = if r.tex.len() > 3000 { (1..r.tex.len()).min_by_key(|i| r.tex[*i].last).unwrap() } else { r.tex.push(Gpu { base: None, keyed: None, px: vec![], w: 0, h: 0, levels: 0, last: 0, fmt: 10 }); r.tex.len() - 1 };
    if r.tex.len() > 3000 { r.by_hash.retain(|_, v| *v != id as u32); }
    r.tex[id] = gp;
    if let Some(k) = key { r.by_hash.insert(k, id as u32); }
    id as u32
}
/// A GPU texture for downloaded texture memory. Identical contents share one.
pub fn texture(t: &Tex, pal: &[u32; 256]) -> u32 {
    let k = hash(&t.data, (t.w as u64) << 40 ^ (t.h as u64) << 20 ^ (t.format as u64) << 8 ^ if matches!(t.format, 5 | 0xe) { (t.pal as u64) << 32 } else { 0 });
    if let Some(r) = r() { if let Some(i) = r.by_hash.get(&k) { r.tex[*i as usize].last = r.frame; return *i } }
    let mut px = Vec::with_capacity((t.w * t.h * 6) as usize);
    decode(t, pal, &mut px);
    add(px, t.w, t.h, 0, Some(k), t.format)
}
static mut IMAGE: u32 = 0;
/// The software-drawn 640x480 picture. Contents that repeat every frame are recognised by hash.
pub fn image(p: &[u16], w: u32, h: u32, empty: u16) -> u32 {
    let b = unsafe { std::slice::from_raw_parts(p.as_ptr() as *const u8, p.len() * 2) };
    let k = hash(b, 0x1111);
    if let Some(r) = r() { if let Some(i) = r.by_hash.get(&k) { r.tex[*i as usize].last = r.frame; return *i } }
    let mut px = Vec::with_capacity(p.len() * 4);
    for v in p { px.extend(if *v == empty { [0; 4] } else { rgb565(*v as u32) }) }
    let i = add(px, w, h, 1, Some(k), 10); unsafe { IMAGE = i } i
}

fn debug() -> bool { static mut D: Option<bool> = None; unsafe { *(*std::ptr::addr_of_mut!(D)).get_or_insert_with(|| std::env::var_os("HYPE_DEBUGSTATES").is_some()) } }
impl Render {
    /// Test aid: list every combination of drawing state once.
    fn describe(&self, s: &State) {
        static mut SEEN: Option<std::collections::HashSet<String>> = None;
        let t = &self.tex[s.tex as usize]; let n = (t.w * t.h * 4) as usize;
        let clear = t.px[..n.min(t.px.len())].chunks_exact(4).filter(|p| p[3] == 0).count();
        let mut h: HashMap<[u8; 4], usize> = HashMap::new(); for p in t.px[..n.min(t.px.len())].chunks_exact(4) { *h.entry([p[0], p[1], p[2], p[3]]).or_default() += 1 }
        let top = h.iter().max_by_key(|x| x.1).map(|x| (*x.0, *x.1));
        let k = format!("cc{:?} ac{:?} tc{:?} bl{:?} z{}{}{} b{} at{},{} key{}:{:06x} fog{} cl{:?} lin{}", s.cc, s.ac, s.tc, s.blend, s.depth_on as u8, s.depth_mask as u8, s.depth_func, s.bias, s.at_func, s.at_ref, s.chroma_on, s.chroma, s.fog, s.clamp, s.linear);
        let new = unsafe { (*std::ptr::addr_of_mut!(SEEN)).get_or_insert_with(Default::default).insert(if s.chroma_on || s.at_func != 7 { format!("{k}{}", s.tex) } else { k.clone() }) };
        if new { note!("{k} | tex {} {}x{} transparent {} top {:?} at {}", s.tex, t.w, t.h, clear, top, self.frame) }
    }
    unsafe fn view(&mut self, s: &State) -> ID3D11ShaderResourceView {
        let dev = self.dev.clone(); let f = self.frame;
        let Some(t) = self.tex.get_mut(s.tex as usize) else { return self.white.clone() };
        t.last = f;
        if s.chroma_on && !s.image {
            if let Some((k, v)) = &t.keyed { if *k == s.chroma { return v.clone() } }
            let n = (t.w * t.h * 4) as usize; let mut px = t.px[..n].to_vec();
            let (cr, cg, cb) = ((s.chroma >> 16) as i32, (s.chroma >> 8 & 255) as i32, (s.chroma & 255) as i32);
            // 16-bit colours were widened to 8 bits per channel: compare the bits they really have
            let (a, b) = match t.fmt { 0xb => (3, 3), 0xc => (4, 4), 5 | 0xe => (0, 0), _ => (3, 2) };
            for p in px.chunks_exact_mut(4) { if p[0] as i32 >> a == cr >> a && p[1] as i32 >> b == cg >> b && p[2] as i32 >> a == cb >> a { p.copy_from_slice(&[0; 4]) } else { p[3] = 255 } }
            bleed(&mut px, t.w as usize, t.h as usize);
            let l = mips(&mut px, t.w, t.h);
            let v = make_tex(&dev, &px, t.w, t.h, l);
            t.keyed = Some((s.chroma, v.clone()));
            return v;
        }
        if t.base.is_none() {
            if t.levels == 0 { let n = (t.w * t.h * 4) as usize; let mut px = t.px[..n].to_vec(); bleed(&mut px, t.w as usize, t.h as usize); let l = mips(&mut px, t.w, t.h); t.base = Some(make_tex(&dev, &px, t.w, t.h, l)) }
            else { t.base = Some(make_tex(&dev, &t.px, t.w, t.h, t.levels)); }
        }
        t.base.clone().unwrap()
    }
    unsafe fn blend(&mut self, s: &State) -> ID3D11BlendState {
        let k = [s.blend[0], s.blend[1], s.blend[2], s.blend[3], s.color_mask as u8, s.alpha_mask as u8];
        let dev = &self.dev;
        self.blends.entry(k).or_insert_with(|| {
            let f = |v: u8, src: bool| match v { 0 => D3D11_BLEND_ZERO, 1 => D3D11_BLEND_SRC_ALPHA, 2 => if src { D3D11_BLEND_DEST_COLOR } else { D3D11_BLEND_SRC_COLOR }, 3 => D3D11_BLEND_DEST_ALPHA, 4 => D3D11_BLEND_ONE, 5 => D3D11_BLEND_INV_SRC_ALPHA,
                6 => if src { D3D11_BLEND_INV_DEST_COLOR } else { D3D11_BLEND_INV_SRC_COLOR }, 7 => D3D11_BLEND_INV_DEST_ALPHA, _ => D3D11_BLEND_SRC_ALPHA_SAT };
            let mut d = D3D11_BLEND_DESC::default();
            d.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: BOOL((k[..2] != [4, 0]) as i32), SrcBlend: f(k[0], true), DestBlend: f(k[1], false), BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_ZERO, BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: if s.color_mask { 7 } else { 0 } };
            let mut b = None; check("blend state", dev.CreateBlendState(&d, Some(&mut b))); b.unwrap()
        }).clone()
    }
    unsafe fn depth(&mut self, s: &State) -> ID3D11DepthStencilState {
        let dev = &self.dev; let k = (s.depth_on, s.depth_mask, s.depth_func);
        // stored depth is 1/w: nearer is larger, so comparisons are reversed
        self.depths.entry(k).or_insert_with(|| {
            let f = match k.2 { 0 => D3D11_COMPARISON_NEVER, 1 => D3D11_COMPARISON_GREATER, 2 => D3D11_COMPARISON_EQUAL, 3 => D3D11_COMPARISON_GREATER_EQUAL, 4 => D3D11_COMPARISON_LESS, 5 => D3D11_COMPARISON_NOT_EQUAL, 6 => D3D11_COMPARISON_LESS_EQUAL, _ => D3D11_COMPARISON_ALWAYS };
            let d = D3D11_DEPTH_STENCIL_DESC { DepthEnable: BOOL(k.0 as i32), DepthWriteMask: if k.1 { D3D11_DEPTH_WRITE_MASK_ALL } else { D3D11_DEPTH_WRITE_MASK_ZERO }, DepthFunc: f, ..Default::default() };
            let mut b = None; check("depth state", dev.CreateDepthStencilState(&d, Some(&mut b))); b.unwrap()
        }).clone()
    }
    unsafe fn sampler(&mut self, s: &State) -> ID3D11SamplerState {
        let dev = &self.dev; let an = cfg().aniso.min(16); let k = (s.clamp, s.linear);
        self.samplers.entry(k).or_insert_with(|| {
            let m = |v: u8| match v { 0 => D3D11_TEXTURE_ADDRESS_WRAP, 1 => D3D11_TEXTURE_ADDRESS_CLAMP, _ => D3D11_TEXTURE_ADDRESS_MIRROR };
            let d = D3D11_SAMPLER_DESC { Filter: if !k.1 { D3D11_FILTER_MIN_MAG_MIP_POINT } else if an > 1 { D3D11_FILTER_ANISOTROPIC } else { D3D11_FILTER_MIN_MAG_MIP_LINEAR }, AddressU: m(k.0[0]), AddressV: m(k.0[1]), AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: an.max(1), ComparisonFunc: D3D11_COMPARISON_NEVER, MaxLOD: f32::MAX, ..Default::default() };
            let mut b = None; check("sampler", dev.CreateSamplerState(&d, Some(&mut b))); b.unwrap()
        }).clone()
    }
    unsafe fn upload<T>(&self, b: &ID3D11Buffer, d: &[T]) {
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        check("upload", self.ctx.Map(b, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m)));
        std::ptr::copy_nonoverlapping(d.as_ptr() as *const u8, m.pData as *mut u8, std::mem::size_of_val(d));
        self.ctx.Unmap(b, 0);
    }
    unsafe fn run(&mut self, cmds: &[Cmd], verts: &[Vtx], fog: &[[u8; 64]]) {
        if verts.len() as u32 > self.vb_cap {
            self.vb_cap = verts.len() as u32 * 3 / 2;
            let d = D3D11_BUFFER_DESC { ByteWidth: self.vb_cap * std::mem::size_of::<Vtx>() as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
            let mut b = None; check("buffer", self.dev.CreateBuffer(&d, None, Some(&mut b))); self.vb = b.unwrap();
        }
        if !verts.is_empty() { self.upload(&self.vb, verts) }
        let c = self.ctx.clone();
        c.OMSetRenderTargets(Some(&[Some(self.color_v.clone())]), &self.depth_v);
        c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: self.size.0 as f32, Height: self.size.1 as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
        c.RSSetState(&self.raster);
        c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        c.IASetInputLayout(&self.layout);
        c.IASetVertexBuffers(0, 1, Some(&Some(self.vb.clone())), Some(&(std::mem::size_of::<Vtx>() as u32)), Some(&0));
        c.VSSetShader(&self.vs, None); c.PSSetShader(&self.ps, None);
        c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
        let rgb = |v: u32| [(v >> 16 & 255) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, (v >> 24) as f32 / 255.0];
        let mut prev: Option<State> = None;
        for q in cmds {
            match q {
                Cmd::Clear { color, depth } => {
                    if let Some(v) = color { let k = rgb(*v); c.ClearRenderTargetView(&self.color_v, &[k[0], k[1], k[2], 1.0]) }
                    if let Some(d) = depth { c.ClearDepthStencilView(&self.depth_v, D3D11_CLEAR_DEPTH.0 as u32, *d, 0) }
                }
                Cmd::Draw(d) => {
                    let s = &d.state;
                    if prev.as_ref() != Some(s) {
                        if debug() { self.describe(s) }
                        let v = self.view(s); c.PSSetShaderResources(0, Some(&[Some(v)]));
                        let sm = self.sampler(s); c.PSSetSamplers(0, Some(&[Some(sm)]));
                        let b = self.blend(s); c.OMSetBlendState(&b, None, u32::MAX);
                        let z = self.depth(s); c.OMSetDepthStencilState(&z, 0);
                        let mut k = Consts { constant: rgb(s.constant), chroma: rgb(s.chroma), fog_color: rgb(s.fog_color), cc: [s.cc[0] as i32, s.cc[1] as i32, s.cc[2] as i32, s.cc[3] as i32], ac: [s.ac[0] as i32, s.ac[1] as i32, s.ac[2] as i32, s.ac[3] as i32],
                            tc: [s.tc[0] as i32, s.tc[1] as i32, s.tc[2] as i32, s.tc[3] as i32], misc: [s.at_func as i32, s.at_ref as i32, s.chroma_on as i32, s.fog as i32], misc2: [s.cc[4] as i32, s.ac[4] as i32, s.image as i32, (s.tex != 0) as i32],
                            scale: { let m = s.tex_size[0].max(s.tex_size[1]) as f32 / 256.0; [m / s.tex_size[0] as f32, m / s.tex_size[1] as f32, 0.0, 0.0] }, fog: [[0.0; 4]; 16] };
                        if s.fog != 0 { let t = &fog[(s.fog_table as usize).min(fog.len() - 1)]; for i in 0..64 { k.fog[i / 4][i % 4] = t[i] as f32 / 255.0 } }
                        self.upload(&self.cb, &[k]);
                        prev = Some(*s);
                    }
                    c.Draw(d.count, d.first);
                }
            }
        }
    }
    unsafe fn finish(&mut self, gamma: f32) {
        let c = self.ctx.clone();
        if self.samples > 1 { c.ResolveSubresource(&self.flat, 0, &self.color, 0, DXGI_FORMAT_R8G8B8A8_UNORM) } else { c.CopyResource(&self.flat, &self.color) }
        let bb: ID3D11Texture2D = check("back buffer", self.swap.GetBuffer(0));
        let mut v = None; check("back buffer", self.dev.CreateRenderTargetView(&bb, None, Some(&mut v))); let v = v.unwrap();
        c.OMSetRenderTargets(Some(&[Some(v.clone())]), None);
        c.ClearRenderTargetView(&v, &[0.0, 0.0, 0.0, 1.0]);
        c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: self.rect.0, TopLeftY: self.rect.1, Width: self.rect.2, Height: self.rect.3, MinDepth: 0.0, MaxDepth: 1.0 }]));
        self.upload(&self.cb_out, &[1.0 / gamma.max(0.1), self.size.0 as f32 / self.rect.2, self.size.1 as f32 / self.rect.3, 0.0f32]);
        c.VSSetShader(&self.vs_out, None); c.PSSetShader(&self.ps_out, None); c.PSSetConstantBuffers(0, Some(&[Some(self.cb_out.clone())]));
        c.PSSetShaderResources(0, Some(&[Some(self.flat_v.clone())]));
        let sm = self.sampler(&State { clamp: [1, 1], linear: true, ..State::default() }); c.PSSetSamplers(0, Some(&[Some(sm)]));
        c.OMSetBlendState(None, None, u32::MAX); c.OMSetDepthStencilState(None, 0);
        c.IASetInputLayout(None); c.Draw(3, 0);
        c.PSSetShaderResources(0, Some(&[None]));
        if let Some(p) = self.shot.take() { self.save(&bb, &p) }
    }
    unsafe fn read(&self, t: &ID3D11Texture2D) -> (u32, u32, Vec<u8>) {
        let mut d = D3D11_TEXTURE2D_DESC::default(); t.GetDesc(&mut d);
        d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32; d.MiscFlags = 0;
        let mut s = None; check("read back", self.dev.CreateTexture2D(&d, None, Some(&mut s))); let s = s.unwrap();
        self.ctx.CopyResource(&s, t);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default(); check("read back", self.ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m)));
        let mut o = Vec::with_capacity((d.Width * d.Height * 4) as usize);
        for y in 0..d.Height { o.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), (d.Width * 4) as usize)) }
        self.ctx.Unmap(&s, 0);
        (d.Width, d.Height, o)
    }
    unsafe fn save(&self, t: &ID3D11Texture2D, path: &str) {
        let (w, h, px) = self.read(t);
        let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
        for r in px.chunks_exact((w * 4) as usize) { raw.push(0); for p in r.chunks_exact(4) { raw.extend_from_slice(&p[..3]) } }
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut part = |n: &[u8; 4], d: &[u8]| { out.extend((d.len() as u32).to_be_bytes()); let i = out.len(); out.extend(n); out.extend(d);
            let mut c = !0u32; for b in &out[i..] { c ^= *b as u32; for _ in 0..8 { c = if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 } } } out.extend((!c).to_be_bytes()) };
        let mut hd = Vec::new(); hd.extend(w.to_be_bytes()); hd.extend(h.to_be_bytes()); hd.extend([8, 2, 0, 0, 0]);
        part(b"IHDR", &hd); part(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 4)); part(b"IEND", &[]);
        match std::fs::write(path, out) { Ok(_) => note!("screenshot {path}"), Err(e) => note!("screenshot {path}: {e}") }
    }
}

/// Draw everything recorded so far and put it on the back buffer. `keep` leaves the recording alone.
pub fn execute() {
    let g = g();
    if let Some(r) = r() { unsafe { r.run(&g.cmds, &g.verts, &g.fog_tables) } }
    g.cmds.clear(); g.verts.clear();
}
pub fn present(vsync: bool) {
    if let Some(r) = r() { unsafe {
        r.finish(g().gamma);
        let x = r.swap.Present(if vsync { 1 } else { 0 }, if r.tearing && !vsync { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) });
        r.occluded = x == DXGI_STATUS_OCCLUDED;
        if x.is_err() { check("show picture", x.ok()) }
        r.frame += 1;
    } }
}
/// The middle of the current picture, 4:3, scaled down to `w` x `h` in the game's old 16-bit format.
pub fn read_small(w: u32, h: u32, stride: u32, out: *mut u16) -> bool {
    execute();
    let Some(r) = r() else { return false };
    unsafe {
        if r.samples > 1 { r.ctx.ResolveSubresource(&r.flat, 0, &r.color, 0, DXGI_FORMAT_R8G8B8A8_UNORM) } else { r.ctx.CopyResource(&r.flat, &r.color) }
        let (sw, sh, px) = r.read(&r.flat);
        let part = ((sh * 4 + 2) / 3).min(sw); let left = (sw - part) / 2;
        for y in 0..h { for x in 0..w {
            let i = ((y * sh / h) * sw + left + x * part / w) as usize * 4;
            *((out as usize + (y * stride) as usize) as *mut u16).add(x as usize) = ((px[i] as u16 >> 3) << 11) | ((px[i + 1] as u16 >> 2) << 5) | (px[i + 2] as u16 >> 3);
        } }
    }
    true
}

/// A movie's picture on the graphics card.
pub struct Film { tex: ID3D11Texture2D, view: ID3D11ShaderResourceView, w: u32, h: u32 }
pub fn film(w: u32, h: u32) -> Option<Film> {
    let r = r()?;
    let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8X8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DYNAMIC, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
    let (mut t, mut v) = (None, None);
    unsafe {
        check("movie", r.dev.CreateTexture2D(&d, None, Some(&mut t)));
        check("movie", r.dev.CreateShaderResourceView(t.as_ref().unwrap(), None, Some(&mut v)));
    }
    Some(Film { tex: t.unwrap(), view: v.unwrap(), w, h })
}
/// Show one picture of a movie (blue, green, red, unused), or a black screen: 4:3, as large as fits in the middle of the window.
pub fn show_film(f: &Film, px: Option<&[u8]>) {
    let Some(r) = r() else { return };
    unsafe {
        let c = r.ctx.clone();
        let bb: ID3D11Texture2D = check("back buffer", r.swap.GetBuffer(0));
        let mut v = None; check("back buffer", r.dev.CreateRenderTargetView(&bb, None, Some(&mut v))); let v = v.unwrap();
        c.ClearRenderTargetView(&v, &[0.0, 0.0, 0.0, 1.0]);
        if let Some(px) = px {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default(); check("movie", c.Map(&f.tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m)));
            for y in 0..f.h as usize { std::ptr::copy_nonoverlapping(px[y * f.w as usize * 4..].as_ptr(), (m.pData as *mut u8).add(y * m.RowPitch as usize), f.w as usize * 4) }
            c.Unmap(&f.tex, 0);
            let (ww, wh) = (r.win.0 as f32, r.win.1 as f32); let shape = f.w as f32 / f.h as f32;
            let (w, h) = if ww / wh > shape { ((wh * shape).round(), wh) } else { (ww, (ww / shape).round()) };
            c.OMSetRenderTargets(Some(&[Some(v.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: ((ww - w) / 2.0).round(), TopLeftY: ((wh - h) / 2.0).round(), Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }]));
            r.upload(&r.cb_out, &[1.0, f.w as f32 / w, f.h as f32 / h, 0.0f32]);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST); c.IASetInputLayout(None); c.RSSetState(&r.raster);
            c.VSSetShader(&r.vs_out, None); c.PSSetShader(&r.ps_out, None); c.PSSetConstantBuffers(0, Some(&[Some(r.cb_out.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(f.view.clone())]));
            let sm = r.sampler(&State { clamp: [1, 1], linear: true, ..State::default() }); c.PSSetSamplers(0, Some(&[Some(sm)]));
            c.OMSetBlendState(None, None, u32::MAX); c.OMSetDepthStencilState(None, 0);
            c.Draw(3, 0);
            c.PSSetShaderResources(0, Some(&[None]));
            if let Some(p) = r.shot.take() { r.save(&bb, &p) }
        }
        let x = r.swap.Present(1, DXGI_PRESENT(0));
        if x.is_err() { check("show picture", x.ok()) }
    }
}
