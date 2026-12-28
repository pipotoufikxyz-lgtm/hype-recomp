//! The part of the 3dfx Glide 3 interface the game uses, recorded as a list of commands for `render`.
use crate::render::{self, Cmd, Draw, State, Tex, Vtx};
use std::collections::HashMap;
use std::ffi::{c_char, CStr};

/// How x coordinates (0..640) map to the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Space { World, Ui }

pub struct Glide {
    pub st: State,
    pub cmds: Vec<Cmd>,
    pub verts: Vec<Vtx>,
    pub space: Space,
    /// Horizontal squeeze that keeps interface elements 4:3-shaped on a wider picture.
    pub squeeze: f32,
    pub gamma: f32,
    textures: HashMap<u32, Tex>,
    palette: [u32; 256],
    pal_id: u32,
    pub fog_tables: Vec<[u8; 64]>,
    lfb: Vec<u16>,
    /// What the buffer held when the game got it for reading.
    lfb_seen: Vec<u16>,
    lfb_locked: bool,
    pub images: u32,
    pub gen: u32,
    /// The game passes colours as 0x00BBGGRR.
    pub bgr: bool,
}
static mut G: Option<Glide> = None;
pub fn g() -> &'static mut Glide {
    unsafe {
        let p = &mut *std::ptr::addr_of_mut!(G);
        p.get_or_insert_with(|| Glide {
            st: State::default(), cmds: Vec::with_capacity(4096), verts: Vec::with_capacity(65536), space: Space::Ui, squeeze: 1.0, gamma: 1.0,
            textures: HashMap::new(), palette: [0; 256], pal_id: 0, fog_tables: vec![[0; 64]], lfb: vec![0; 640 * 480], lfb_seen: Vec::new(), lfb_locked: false, images: 0, gen: 0, bgr: false,
        })
    }
}

impl Glide {
    fn rgb(&self, v: u32) -> u32 { if self.bgr { v & 0xff00ff00 | v >> 16 & 255 | (v & 255) << 16 } else { v } }
    /// x in game units to -1..1 across the picture.
    #[inline(always)]
    pub fn ndc_x(&self, x: f32) -> f32 {
        match self.space { Space::World => x / 320.0 - 1.0, Space::Ui => (x - 320.0) * self.squeeze / 320.0 }
    }
    #[inline(always)]
    unsafe fn push(&mut self, p: *const f32) {
        // vertex layout set by the game: x y . r g b z a q s t . . . .   (15 floats)
        let v = |i: usize| *p.add(i);
        let q = v(8);
        let z = if self.st.bias != 0 { q * (1.0 - self.st.bias as f32 / 4096.0) } else { q };
        let x = self.ndc_x(v(0));
        self.verts.push(Vtx { x, y: 1.0 - v(1) / 240.0, z: z.clamp(0.0, 1.0), q, col: [v(3), v(4), v(5), v(7)], s: v(9), t: v(10) });
    }
    fn draw(&mut self, first: usize) {
        let n = (self.verts.len() - first) as u32;
        if n == 0 { return }
        if let Some(Cmd::Draw(d)) = self.cmds.last_mut() {
            if d.state == self.st && (d.first + d.count) as usize == first { d.count += n; return }
        }
        self.cmds.push(Cmd::Draw(Draw { state: self.st, first: first as u32, count: n }));
    }
}

fn lod_dims(lod: i32, aspect: i32) -> (u32, u32) {
    let big = 1u32 << lod;
    if aspect >= 0 { (big, (big >> aspect).max(1)) } else { ((big >> -aspect).max(1), big) }
}
#[repr(C)]
pub struct TexInfo { small: i32, large: i32, aspect: i32, format: i32, data: *const u8 }
fn tex_bytes(i: &TexInfo) -> u32 {
    let bpp = if i.format >= 8 { 2 } else { 1 };
    let n: u32 = (i.small..=i.large).map(|l| { let (w, h) = lod_dims(l, i.aspect); w * h * bpp }).sum();
    (n + 7) & !7
}

macro_rules! gr { ($($name:ident($($a:ident: $t:ty),*) $(-> $r:ty)? $body:block)*) => {
    $(#[allow(non_snake_case)] unsafe extern "system" fn $name($($a: $t),*) $(-> $r)? $body)*
    /// Address of a Glide function by its exported name (`_grGlideInit@0` and so on).
    pub fn lookup(n: &str) -> u32 {
        let n = n.trim_start_matches('_').split('@').next().unwrap_or("");
        match n { $(stringify!($name) => $name as *const () as usize as u32,)* _ => 0 }
    }
} }

gr! {
    grGlideInit() {}
    grGlideShutdown() {}
    grSstSelect(_n: i32) {}
    grSstWinOpen(hwnd: u32, _res: i32, _refresh: i32, _fmt: i32, _origin: i32, _cb: i32, _ab: i32) -> u32 {
        g().bgr = _fmt == 1 || _fmt == 2; render::open(hwnd); 1
    }
    grSstWinClose(_c: u32) -> i32 { 1 }
    grGet(name: u32, len: u32, out: *mut i32) -> u32 {
        let v: [i32; 2] = match name {
            0x04 => [64, 0], 0x05 => [256, 0], 0x0a => [256, 0], 0x0b => [3, 0], 0x0d => [32 << 20, 0], 0x0f => [1, 0], 0x11 => [1, 0], 0x13 => [1, 0],
            0x24 => [256, 0], 0x27 | 0x28 => [0, 0xffff], _ => [0, 0],
        };
        *out = v[0]; if len >= 8 { *out.add(1) = v[1] }
        len
    }
    grGetString(name: u32) -> *const c_char {
        (match name { 0xa0 => c"", 0xa1 => c"Voodoo2", 0xa2 => c"Glide", 0xa3 => c"3Dfx Interactive", _ => c"3.10.00.0000" }).as_ptr()
    }
    grGetProcAddress(_n: *const c_char) -> u32 { 0 }
    grCoordinateSpace(_m: i32) {}
    grVertexLayout(param: u32, offset: i32, mode: i32) {
        let ok = matches!((param, offset), (1, 0) | (0x20, 0xc) | (2, 0x18) | (0x10, 0x1c) | (4, 0x20) | (3, 0x20) | (0x40, 0x24) | (0x41, 0x30));
        if !ok && mode != 0 { crate::note!("unexpected vertex layout {param:x} at {offset:x}") }
    }
    grEnable(_m: u32) {}
    grDisable(_m: u32) {}
    grColorMask(rgb: i32, a: i32) { let s = &mut g().st; s.color_mask = rgb != 0; s.alpha_mask = a != 0 }
    grDepthMask(m: i32) { g().st.depth_mask = m != 0 }
    grDepthBufferMode(m: i32) { g().st.depth_on = m != 0 }
    grDepthBufferFunction(f: i32) { g().st.depth_func = f as u8 }
    grDepthBiasLevel(l: i32) { g().st.bias = l as i16 as i32 }
    grAlphaBlendFunction(a: i32, b: i32, c: i32, d: i32) { g().st.blend = [a as u8, b as u8, c as u8, d as u8] }
    grAlphaCombine(f: i32, k: i32, l: i32, o: i32, i: i32) { g().st.ac = [f as u8, k as u8, l as u8, o as u8, (i != 0) as u8] }
    grColorCombine(f: i32, k: i32, l: i32, o: i32, i: i32) { g().st.cc = [f as u8, k as u8, l as u8, o as u8, (i != 0) as u8] }
    grTexCombine(tmu: i32, rf: i32, rk: i32, af: i32, ak: i32, _ri: i32, _ai: i32) { if tmu == 0 { g().st.tc = [rf as u8, rk as u8, af as u8, ak as u8] } }
    grAlphaTestFunction(f: i32) { g().st.at_func = f as u8 }
    grAlphaTestReferenceValue(v: i32) { g().st.at_ref = v as u8 }
    grChromakeyMode(m: i32) { g().st.chroma_on = m != 0 }
    grChromakeyValue(v: u32) { let c = g().rgb(v); g().st.chroma = c & 0xffffff }
    grConstantColorValue(v: u32) { let c = g().rgb(v); g().st.constant = c }
    grFogMode(m: i32) { g().st.fog = m as u8 }
    grFogColorValue(v: u32) { let c = g().rgb(v); g().st.fog_color = c & 0xffffff }
    grFogTable(t: *const u8) {
        let mut a = [0u8; 64]; std::ptr::copy_nonoverlapping(t, a.as_mut_ptr(), 64);
        let g = g();
        let k = g.fog_tables.iter().position(|x| *x == a).unwrap_or_else(|| { if g.fog_tables.len() > 4000 { g.fog_tables.truncate(1) } g.fog_tables.push(a); g.fog_tables.len() - 1 });
        g.st.fog_table = k as u32;
    }
    guFogTableIndexToW(i: i32) -> f64 { 2f64.powi(3 + (i >> 2)) / (8 - (i & 3)) as f64 }
    guFogGenerateLinear(t: *mut u8, near: f32, far: f32) {
        for i in 0..64 { let w = guFogTableIndexToW(i) as f32; *t.add(i as usize) = (((w - near) / (far - near)).clamp(0.0, 1.0) * 255.0) as u8 }
    }
    guGammaCorrectionRGB(r: f32, _g: f32, _b: f32) { g().gamma = r }
    grBufferClear(color: u32, _alpha: u32, depth: u32) {
        let g = g(); let s = g.st; let color = g.rgb(color);
        g.cmds.push(Cmd::Clear { color: s.color_mask.then_some(color), depth: s.depth_mask.then(|| 1.0 - (depth & 0xffff) as f32 / 65535.0) });
    }
    grBufferSwap(_interval: i32) { crate::pace::guest_swap() }

    grDrawTriangle(a: *const f32, b: *const f32, c: *const f32) {
        let g = g(); let n = g.verts.len(); g.push(a); g.push(b); g.push(c); g.draw(n);
    }
    grDrawVertexArrayContiguous(mode: u32, count: u32, p: *const f32, stride: u32) {
        let g = g(); let n = g.verts.len(); let at = |i: u32| (p as usize + (i * stride) as usize) as *const f32;
        match mode {
            3 | 5 => for i in 2..count { g.push(at(0)); g.push(at(i - 1)); g.push(at(i)) }, // polygon, fan
            4 => for i in 2..count { g.push(at(i - 2)); g.push(at(i - 1)); g.push(at(i)) }, // strip
            6 => for i in 0..count / 3 * 3 { g.push(at(i)) },
            _ => crate::note!("unsupported vertex array mode {mode}"),
        }
        g.draw(n);
    }
    grDrawLine(a: *const f32, b: *const f32) {
        let g = g(); let n = g.verts.len();
        g.push(a); g.push(b);
        let (mut v0, mut v1) = (g.verts[n], g.verts[n + 1]);
        g.verts.truncate(n);
        let k = render::aspect();
        let (dx, dy) = ((v1.x - v0.x) * k, v1.y - v0.y);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (ox, oy) = (-dy / l / 480.0 / k, dx / l / 480.0);
        let (mut w0, mut w1) = (v0, v1);
        v0.x -= ox; v0.y -= oy; w0.x += ox; w0.y += oy; v1.x -= ox; v1.y -= oy; w1.x += ox; w1.y += oy;
        g.verts.extend([v0, w0, v1, v1, w0, w1]);
        g.draw(n);
    }

    grTexMinAddress(_t: i32) -> u32 { 0 }
    grTexMaxAddress(_t: i32) -> u32 { 32 << 20 }
    grTexTextureMemRequired(_eo: i32, i: *const TexInfo) -> u32 { tex_bytes(&*i) }
    grTexMipMapMode(_t: i32, _m: i32, _b: i32) {}
    grTexLodBiasValue(_t: i32, _b: f32) {}
    grTexFilterMode(_t: i32, min: i32, _mag: i32) { g().st.linear = min != 0 }
    grTexClampMode(_t: i32, s: i32, t: i32) { g().st.clamp = [s as u8, t as u8] }
    grTexSource(_t: i32, addr: u32, _eo: i32, _i: *const TexInfo) {
        let g = g();
        let pal = g.pal_id;
        match g.textures.get_mut(&addr) {
            Some(t) => {
                if t.format == 5 && t.pal != pal { t.pal = pal; t.id = render::texture(t, &g.palette) }
                g.st.tex = t.id; g.st.tex_size = [t.w as u16, t.h as u16];
            }
            None => { g.st.tex = 0; g.st.tex_size = [256, 256] }
        }
    }
    grTexDownloadTable(kind: u32, data: *const u32) { if kind == 2 { grTexDownloadTablePartial(kind, data, 0, 255) } }
    grTexDownloadTablePartial(kind: u32, data: *const u32, from: i32, to: i32) {
        if kind != 2 { return }
        let g = g(); let mut ch = false;
        for i in from..=to { let v = *data.add((i - from) as usize) & 0xffffff; if g.palette[i as usize] != v { g.palette[i as usize] = v; ch = true } }
        if ch { let mut h = 0x811c9dc5u32; for v in g.palette { h = (h ^ v).wrapping_mul(0x01000193) } g.pal_id = h }
    }
    grTexDownloadMipMap(_t: i32, addr: u32, _eo: i32, i: *const TexInfo) {
        let i = &*i; let g = g(); let n = tex_bytes(i);
        let gone: Vec<u32> = g.textures.iter().filter(|(a, t)| **a < addr + n && addr < **a + t.bytes).map(|(a, _)| *a).collect();
        for a in gone { g.textures.remove(&a); }
        let (w, h) = lod_dims(i.large, i.aspect);
        let bpp = if i.format >= 8 { 2 } else { 1 };
        let levels = (i.large - i.small + 1) as u32;
        let size: usize = (0..levels as i32).map(|k| { let (a, b) = lod_dims(i.large - k, i.aspect); (a * b * bpp) as usize }).sum();
        let mut t = Tex { w, h, format: i.format, levels, bytes: n, data: std::slice::from_raw_parts(i.data, size).to_vec(), id: 0, pal: g.pal_id };
        t.id = render::texture(&t, &g.palette);
        g.textures.insert(addr, t);
        g.gen += 1;
    }

    grLfbLock(kind: i32, _buffer: i32, _mode: i32, _origin: i32, _pipe: i32, info: *mut u32) -> i32 {
        let g = g();
        if !g.lfb_locked {
            g.lfb_locked = true;
            if kind & 1 == 0 {
                // reading, for the picture in a saved game: the middle of the picture, 4:3
                let p = g.lfb.as_mut_ptr();
                render::read_small(640, 480, 1280, p);
                g.lfb_seen = g.lfb.clone();
            } else { g.lfb.fill(LFB_EMPTY); g.lfb_seen.clear() }
        }
        *info.add(1) = g.lfb.as_mut_ptr() as u32; *info.add(2) = 1280; *info.add(3) = 0; *info.add(4) = 0;
        1
    }
    grLfbUnlock(_type: i32, _buffer: i32) -> i32 {
        let g = g();
        if g.lfb_locked {
            g.lfb_locked = false;
            for (a, b) in g.lfb.iter_mut().zip(&g.lfb_seen) { if a == b { *a = LFB_EMPTY } }
            g.lfb_seen.clear();
            flush_lfb(g);
        }
        1
    }
    grLfbWriteRegion(_buf: i32, x: u32, y: u32, _fmt: i32, w: u32, h: u32, _pipe: i32, stride: i32, data: *const u8) -> i32 {
        let g = g();
        g.lfb.fill(LFB_EMPTY);
        for r in 0..h.min(480u32.saturating_sub(y)) {
            let src = data.offset(r as isize * stride as isize) as *const u16;
            for c in 0..w.min(640u32.saturating_sub(x)) { g.lfb[((y + r) * 640 + x + c) as usize] = src.add(c as usize).read_unaligned() }
        }
        flush_lfb(g);
        1
    }
    grLfbReadRegion(_buf: i32, _x: u32, _y: u32, w: u32, h: u32, stride: u32, out: *mut u16) -> i32 {
        render::read_small(w, h, stride, out) as i32
    }
}
/// A colour the game is very unlikely to write; marks pixels it left alone.
const LFB_EMPTY: u16 = 0xF83E;

fn flush_lfb(g: &mut Glide) {
    let used = g.lfb.iter().filter(|p| **p != LFB_EMPTY).count();
    if used == 0 { return }
    let id = render::image(&g.lfb, 640, 480, LFB_EMPTY);
    if used > 640 * 480 * 97 / 100 { g.cmds.push(Cmd::Clear { color: Some(0), depth: None }) }
    let old = g.space;
    g.space = Space::Ui;
    let (l, r) = (g.ndc_x(0.0), g.ndc_x(640.0));
    g.space = old;
    let v = |x: f32, y: f32, s: f32, t: f32| Vtx { x, y, z: 1.0, q: 1.0, col: [255.0; 4], s, t };
    let first = g.verts.len();
    g.verts.extend([v(l, 1.0, 0.0, 0.0), v(r, 1.0, 256.0, 0.0), v(l, -1.0, 0.0, 256.0), v(l, -1.0, 0.0, 256.0), v(r, 1.0, 256.0, 0.0), v(r, -1.0, 256.0, 256.0)]);
    let state = State { tex: id, tex_size: [256, 256], image: true, depth_on: false, depth_mask: false, color_mask: true, blend: [1, 5, 4, 0], clamp: [1, 1], linear: true, ..State::default() };
    g.cmds.push(Cmd::Draw(Draw { state, first: first as u32, count: 6 }));
    g.images += 1;
}

pub unsafe fn lookup_c(n: *const c_char) -> u32 {
    let s = CStr::from_ptr(n).to_string_lossy();
    let r = lookup(&s);
    if r == 0 { crate::note!("no replacement for {s}") }
    r
}
