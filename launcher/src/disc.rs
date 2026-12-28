//! Reads the game's disc: an image file (.iso, or .img/.bin with raw sectors), a drive, or a folder with the files.
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct Entry { pub name: String, pub dir: bool, pub size: u64, at: u32 }
pub enum Disc {
    /// `sector` bytes per sector, of which 2048 bytes from `skip` on are data
    Image { file: File, sector: u64, skip: u64, unicode: bool, root: (u32, u64) },
    Folder(PathBuf),
}
pub struct Info { pub languages: Vec<String>, pub size: u64 }

const DATA: u64 = 2048;
fn le32(b: &[u8], i: usize) -> u32 { u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) }

impl Disc {
    pub fn open(path: &Path) -> Result<Disc, String> {
        if path.is_dir() { return Ok(Disc::Folder(path.to_path_buf())); }
        let mut file = File::open(path).map_err(|e| format!("{} cannot be opened: {e}", path.display()))?;
        let mut h = [0u8; 16];
        file.read_exact(&mut h).map_err(|_| "This file is empty or too short.".to_string())?;
        // raw images carry 16 or 24 bytes of sector header before the data
        let raw = h[0] == 0 && h[1..11].iter().all(|b| *b == 255) && h[11] == 0;
        let (sector, skip) = if raw { (2352, if h[15] == 2 { 24 } else { 16 }) } else { (DATA, 0) };
        let mut d = Disc::Image { file, sector, skip, unicode: false, root: (0, 0) };
        for n in 16..32 {
            let b = d.sectors(n, 1).map_err(|_| "This is not a disc image.".to_string())?;
            if &b[1..6] != b"CD001" { return Err("This is not a disc image.".into()); }
            let wide = b[0] == 2 && b[88] == 0x25 && b[89] == 0x2f;
            if b[0] == 1 || wide {
                if let Disc::Image { root, unicode, .. } = &mut d { if !*unicode { *root = (le32(&b, 158), le32(&b, 166) as u64); *unicode = wide; } }
            }
            if b[0] == 255 { break; }
        }
        Ok(d)
    }

    fn sectors(&mut self, first: u64, count: u64) -> std::io::Result<Vec<u8>> {
        let Disc::Image { file, sector, skip, .. } = self else { return Ok(vec![]) };
        file.seek(SeekFrom::Start(first * *sector))?;
        let mut b = vec![0u8; (count * *sector) as usize];
        // the last sector of an image may be cut short
        let mut n = 0;
        while n < b.len() { match file.read(&mut b[n..])? { 0 => break, k => n += k } }
        if (n as u64) < (count - 1) * *sector + *skip + 1 { return Err(std::io::ErrorKind::UnexpectedEof.into()); }
        if *sector == DATA { return Ok(b); }
        let mut o = Vec::with_capacity((count * DATA) as usize);
        for s in b.chunks(*sector as usize) { o.extend_from_slice(&s[*skip as usize..(*skip + DATA) as usize]); }
        Ok(o)
    }

    fn list_at(&mut self, at: u32, size: u64) -> Result<Vec<Entry>, String> {
        let wide = matches!(self, Disc::Image { unicode: true, .. });
        let b = self.sectors(at as u64, size.div_ceil(DATA)).map_err(|_| "The disc image is incomplete.".to_string())?;
        let (mut v, mut i) = (vec![], 0usize);
        while i + 33 < b.len() {
            let n = b[i] as usize;
            if n == 0 { i = (i / DATA as usize + 1) * DATA as usize; continue; }
            let (r, k) = (&b[i..(i + n).min(b.len())], b[i + 32] as usize);
            i += n;
            if r.len() < 33 + k || (k == 1 && r[33] < 2) { continue; }
            let raw = &r[33..33 + k];
            let name = if wide { String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(raw).into_owned() };
            let name = name.split(';').next().unwrap_or("").trim_end_matches('.').to_string();
            // names come from a file: nothing that could leave the target folder
            if name.is_empty() || name == ".." || name.contains(['/', '\\', ':']) { continue; }
            v.push(Entry { name, dir: r[25] & 2 != 0, size: le32(r, 10) as u64, at: le32(r, 2) });
        }
        Ok(v)
    }

    /// The content of a folder such as `LangData\German`; None if there is no such folder.
    pub fn list(&mut self, path: &str) -> Result<Option<Vec<Entry>>, String> {
        if let Disc::Folder(p) = self {
            let p = p.join(path);
            if !p.is_dir() { return Ok(None); }
            let mut v = vec![];
            for e in fs::read_dir(&p).map_err(|e| format!("{} cannot be read: {e}", p.display()))?.flatten() {
                if let Ok(m) = e.metadata() { v.push(Entry { name: e.file_name().to_string_lossy().into_owned(), dir: m.is_dir(), size: m.len(), at: 0 }); }
            }
            return Ok(Some(v));
        }
        let Disc::Image { root, .. } = self else { return Ok(None) };
        let (at, size) = *root;
        let mut l = self.list_at(at, size)?;
        for part in path.split('\\').filter(|p| !p.is_empty()) {
            let Some(e) = l.iter().find(|e| e.dir && e.name.eq_ignore_ascii_case(part)) else { return Ok(None) };
            let (at, size) = (e.at, e.size);
            l = self.list_at(at, size)?;
        }
        Ok(Some(l))
    }

    /// Every file below a folder, as its path relative to that folder.
    pub fn files(&mut self, path: &str) -> Result<Vec<(String, Entry)>, String> {
        let (mut out, mut work) = (vec![], vec![String::new()]);
        while let Some(rel) = work.pop() {
            let full = if rel.is_empty() { path.to_string() } else { format!("{path}\\{rel}") };
            for e in self.list(&full)?.ok_or_else(|| format!("{path} is missing on the disc."))? {
                let r = if rel.is_empty() { e.name.clone() } else { format!("{rel}\\{}", e.name) };
                if e.dir { work.push(r) } else { out.push((r, e)) }
            }
        }
        Ok(out)
    }

    /// Writes one file to `to`. `tick` gets the number of bytes after each piece and stops the copy with an error.
    pub fn copy(&mut self, path: &str, e: &Entry, to: &Path, tick: &mut dyn FnMut(u64) -> Result<(), String>) -> Result<(), String> {
        let bad = |x: std::io::Error| if x.raw_os_error() == Some(112) { "The drive is full.".to_string() } else { format!("{} cannot be copied: {x}", path) };
        if let Some(p) = to.parent() { fs::create_dir_all(p).map_err(bad)?; }
        let mut w = File::create(to).map_err(bad)?;
        if let Disc::Folder(p) = self {
            let mut r = File::open(p.join(path)).map_err(bad)?;
            let mut b = vec![0u8; 1 << 20];
            loop { let n = r.read(&mut b).map_err(bad)?; if n == 0 { return Ok(()); } w.write_all(&b[..n]).map_err(bad)?; tick(n as u64)?; }
        }
        let (mut left, mut at) = (e.size, e.at as u64);
        while left > 0 {
            let n = left.div_ceil(DATA).min(512);
            let b = self.sectors(at, n).map_err(bad)?;
            let k = left.min(b.len() as u64) as usize;
            w.write_all(&b[..k]).map_err(bad)?;
            left -= k as u64; at += n; tick(k as u64)?;
        }
        Ok(())
    }

    /// Checks that this is the game and says which versions are on it.
    pub fn info(&mut self) -> Result<Info, String> {
        for d in ["Gamedata", "DLL", "LangData"] {
            if self.list(d)?.is_none() { return Err(format!("This is not a disc of Hype: The Time Quest. The folder {d} is missing on it.")); }
        }
        let mut languages: Vec<String> = self.list("LangData")?.unwrap_or_default().into_iter().filter(|e| e.dir).map(|e| e.name).collect();
        languages.sort();
        if languages.is_empty() { return Err("There is no language version in the folder LangData of this disc.".into()); }
        let size = self.files("Gamedata")?.iter().map(|f| f.1.size).sum::<u64>() + self.files("LangData")?.iter().map(|f| f.1.size).sum::<u64>();
        Ok(Info { languages, size })
    }

    #[cfg(test)]
    pub fn is_raw(&self) -> bool { matches!(self, Disc::Image { sector: 2352, .. }) }

    /// Writes the image with plain 2048-byte sectors, the only kind Windows can mount.
    pub fn save_iso(&mut self, to: &Path, tick: &mut dyn FnMut(u64, u64) -> Result<(), String>) -> Result<(), String> {
        let Disc::Image { file, sector, .. } = self else { return Ok(()) };
        let all = file.metadata().map_err(|e| e.to_string())?.len() / *sector;
        let mut w = File::create(to).map_err(|e| format!("{} cannot be written: {e}", to.display()))?;
        let mut n = 0;
        while n < all {
            let k = (all - n).min(1024);
            let b = self.sectors(n, k).map_err(|e| format!("The disc image cannot be read: {e}"))?;
            w.write_all(&b).map_err(|e| if e.raw_os_error() == Some(112) { "The drive is full.".into() } else { format!("{} cannot be written: {e}", to.display()) })?;
            n += k; tick(n, all)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// HYPE_DISC=path of an image: lists it and reads a file in full
    #[test]
    fn reads_a_disc() {
        let Ok(p) = std::env::var("HYPE_DISC") else { return };
        let mut d = Disc::open(Path::new(&p)).unwrap();
        let i = d.info().unwrap();
        println!("{:?} {} MB raw {}", i.languages, i.size >> 20, d.is_raw());
        let f = d.files("DLL").unwrap();
        for (n, e) in &f {
            let to = std::env::temp_dir().join("hype_disc_test").join(n);
            d.copy(&format!("DLL\\{n}"), e, &to, &mut |_| Ok(())).unwrap();
            assert_eq!(fs::metadata(&to).unwrap().len(), e.size);
            println!("{n} {}", e.size);
        }
    }
    #[test]
    fn refuses_other_files() {
        let p = std::env::temp_dir().join("hype_not_a_disc.iso");
        fs::write(&p, vec![7u8; 100_000]).unwrap();
        assert!(Disc::open(&p).is_err());
        fs::write(&p, b"short").unwrap();
        assert!(Disc::open(&p).is_err());
        fs::remove_file(&p).unwrap();
    }
}
