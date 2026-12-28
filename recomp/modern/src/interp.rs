//! Positions between two steps of logic, for pictures shown in between.
use crate::guest::*;
use std::collections::HashMap;

const WORDS: usize = 22; // one position matrix: type, translation, 3x3, 3x3
pub type M = [u32; WORDS];
#[derive(Clone, Copy)]
struct Obj { so: u32, m: u32, frame: u32, v: M }
struct Move { m: u32, so: u32, frame: u32, from: M, to: M, lerp: bool }
pub struct Interp { prev: Vec<Obj>, moves: Vec<Move>, applied: bool, map: HashMap<u32, usize>, seen: u32 }
static mut I: Option<Interp> = None;
fn i() -> &'static mut Interp { unsafe { (*std::ptr::addr_of_mut!(I)).get_or_insert_with(|| Interp { prev: Vec::new(), moves: Vec::new(), applied: false, map: HashMap::new(), seen: 0 }) } }

pub const FRAME: u32 = 0x8d5634;
pub const ROOT: u32 = 0x75701c;

#[inline(always)] pub fn f(v: u32) -> f32 { f32::from_bits(v) }
unsafe fn read(m: u32) -> M { *(m as *const M) }
unsafe fn write(m: u32, v: &M) { *(m as *mut M) = *v }

/// Every object of the scene tree with its world matrix.
unsafe fn scene(out: &mut Vec<Obj>) {
    let mut root = r32(ROOT);
    if root == 0 { return }
    let mut n = 0;
    while r32(root + 0x1c) != 0 && n < 64 { root = r32(root + 0x1c); n += 1 }
    let mut stack = vec![root];
    while let Some(so) = stack.pop() {
        if out.len() > 30000 { return }
        let m = r32(so + 0x24);
        if m > 0x10000 { out.push(Obj { so, m, frame: r32(so + 0x28), v: read(m) }) }
        let mut k = r32(so + 8);
        while k != 0 { stack.push(k); k = r32(k + 0x14) }
    }
}
pub fn forget() { let i = i(); i.prev.clear(); i.moves.clear(); i.applied = false }

/// After logic: remember the new state and find what moved since the previous one.
pub unsafe fn capture() {
    let i = i();
    let mut cur = Vec::with_capacity(i.prev.len() + 64);
    scene(&mut cur);
    i.moves.clear();
    let now = r32(FRAME);
    let mut mapped = false;
    for (n, o) in cur.iter().enumerate() {
        let p = match i.prev.get(n) {
            Some(p) if p.so == o.so => Some(*p),
            _ => {
                if !mapped { mapped = true; i.map.clear(); for (k, q) in i.prev.iter().enumerate() { i.map.insert(q.so, k); } }
                i.map.get(&o.so).map(|k| i.prev[*k])
            }
        };
        let valid = o.frame == now || o.frame == u32::MAX;
        let mut lerp = false;
        let mut from = o.v;
        if let Some(p) = p {
            if p.m == o.m && p.v != o.v && o.v[0] & p.v[0] & 0x80 != 0 && valid {
                let d: f32 = (1..4).map(|k| (f(o.v[k]) - f(p.v[k])).powi(2)).sum();
                // a jump is a teleport, not a movement
                if d < 4.0 { lerp = true; from = p.v }
            }
        }
        if lerp || !valid { i.moves.push(Move { m: o.m, so: o.so, frame: o.frame, from, to: o.v, lerp }) }
    }
    i.seen += 1;
    if i.seen % 600 == 0 { crate::note!("scene: {} objects, {} moving", cur.len(), i.moves.iter().filter(|m| m.lerp).count()) }
    i.prev = cur;
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
/// Blend the axes of a 3x3 stored as three consecutive vectors; keeps their lengths when they turn.
pub fn blend3(a: &[u32], b: &[u32], t: f32, o: &mut [u32]) {
    let len = |v: &[f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    for r in 0..3 {
        let (p, q): ([f32; 3], [f32; 3]) = (std::array::from_fn(|j| f(a[r * 3 + j])), std::array::from_fn(|j| f(b[r * 3 + j])));
        let v: [f32; 3] = std::array::from_fn(|j| lerp(p[j], q[j], t));
        let (want, have) = (lerp(len(&p), len(&q), t), len(&v));
        let k = if have > want * 0.3 && have > 1e-9 { want / have } else { 1.0 };
        for j in 0..3 { o[r * 3 + j] = (v[j] * k).to_bits() }
    }
}
fn blend(a: &M, b: &M, t: f32) -> M {
    let mut o = *b;
    for k in 1..4 { o[k] = lerp(f(a[k]), f(b[k]), t).to_bits() }
    blend3(&a[4..13], &b[4..13], t, &mut o[4..13]);
    blend3(&a[13..22], &b[13..22], t, &mut o[13..22]);
    o
}
pub unsafe fn apply(t: f32) {
    let i = i();
    for m in &i.moves {
        if m.lerp { write(m.m, &if t >= 0.9999 { m.to } else { blend(&m.from, &m.to, t) }) } else { write(m.m, &m.to); w32(m.so + 0x28, m.frame) }
    }
    i.applied = true;
}
/// Give the game back exactly the state its logic left.
pub unsafe fn restore() {
    let i = i();
    if !i.applied { return }
    i.applied = false;
    for m in &i.moves { if m.lerp { write(m.m, &m.to) } }
}
