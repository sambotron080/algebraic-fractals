//! Saved locations' renders. A location keeps the render that was showing when it was
//! saved, with the settings it was made and coloured with, so going back there shows it
//! at once instead of searching again.
//!
//! Each is a file in the settings folder's `renders` folder, named by an id that the
//! location's line in locations.tsv ends with. Layout:
//!   "AFR1", u32 length of the settings text (little-endian), the settings text
//!   (`key<tab>value` lines, as in settings.tsv), then the render as an .algf file,
//!   zlib-compressed (its polynomials repeat from pixel to pixel, so they shrink a lot).
//!
//! Files no location refers to are deleted whenever the locations are stored (`prune`).

use crate::algf::{self, Header};
use crate::common::settings_dir;
use crate::engine::{Coefs, Render};
use crate::settings::Settings;
use std::io;
use std::path::PathBuf;

const MAGIC: &[u8; 4] = b"AFR1";
const EXT: &str = "afr";

pub fn dir() -> PathBuf {
    settings_dir().join("renders")
}

/// Whether `id` can name a render file (letters and digits only, so it can't reach
/// outside the folder).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

fn path(id: &str) -> PathBuf {
    dir().join(format!("{id}.{EXT}"))
}

/// A new id, from the time and a counter, so no two are the same.
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    format!("{nanos:x}{:x}", COUNT.fetch_add(1, Ordering::Relaxed) % 4096)
}

/// The file's bytes: `settings`, and `r` searched with `order` and `coefs`.
pub fn to_bytes(settings: &Settings, r: &Render, order: usize, coefs: &Coefs) -> Vec<u8> {
    let text = settings.to_text();
    let z = miniz_oxide::deflate::compress_to_vec_zlib(&algf::to_bytes(r, order, coefs, false), 1);
    let mut b = Vec::with_capacity(8 + text.len() + z.len());
    b.extend_from_slice(MAGIC);
    b.extend_from_slice(&(text.len() as u32).to_le_bytes());
    b.extend_from_slice(text.as_bytes());
    b.extend_from_slice(&z);
    b
}

pub fn from_bytes(b: &[u8]) -> io::Result<(Settings, Header, Render)> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
    if b.len() < 8 || &b[..4] != MAGIC {
        return Err(bad("not a saved render"));
    }
    let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let text = b.get(8..8 + n).ok_or_else(|| bad("the saved render is cut short"))?;
    let settings = Settings::from_text(&String::from_utf8_lossy(text));
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&b[8 + n..]).map_err(|_| bad("the saved render is damaged"))?;
    let (h, r) = algf::from_bytes(&raw)?;
    Ok((settings, h, r))
}

/// Writes render `id` (to a temporary file first, so a half-written one is never read).
pub fn write(id: &str, settings: &Settings, r: &Render, order: usize, coefs: &Coefs) -> io::Result<()> {
    if !valid_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad render id"));
    }
    std::fs::create_dir_all(dir())?;
    let tmp = dir().join(format!("{id}.tmp"));
    std::fs::write(&tmp, to_bytes(settings, r, order, coefs))?;
    std::fs::rename(&tmp, path(id))
}

/// Render `id`: its settings, what it was searched for, and the render.
pub fn read(id: &str) -> io::Result<(Settings, Header, Render)> {
    if !valid_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad render id"));
    }
    from_bytes(&std::fs::read(path(id))?)
}

/// Deletes the render files whose ids aren't in `keep`, and temporary files over a day
/// old (from a save that was cut off).
pub fn prune<'a>(keep: impl IntoIterator<Item = &'a str>) {
    let keep: std::collections::HashSet<&str> = keep.into_iter().collect();
    let Ok(entries) = std::fs::read_dir(dir()) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let (Some(stem), Some(ext)) = (p.file_stem().and_then(|s| s.to_str()), p.extension().and_then(|s| s.to_str())) else { continue };
        let old = || e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 86_400);
        if (ext == EXT && !keep.contains(stem)) || (ext == "tmp" && old()) {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{render, CoefSet, Plan, Region};

    /// A saved render reads back exactly, with its settings.
    #[test]
    fn round_trip() {
        let coefs = Coefs { set: CoefSet::Ints, max: 9, zero: true, zero_root: true, no_orbs: true };
        let plan = Plan::new(4, &coefs, false).unwrap();
        let r = render(&plan, &Region { re: (0.1, 0.5), im: (0.2, 0.45), width: 64 }, 2, &Default::default(), &Default::default()).unwrap();
        let mut s = Settings::default();
        s.set("shape", "portrait");
        s.set_flag("number_line", true);
        let b = to_bytes(&s, &r, 4, &coefs);
        let raw = 8 * (r.width + r.height + r.residual.len()) + 4 * r.coeffs.len();
        eprintln!("{} bytes, from {raw}", b.len());
        let (s2, h, back) = from_bytes(&b).unwrap();
        assert_eq!(s2, s);
        assert_eq!((h.order, h.coefs, h.width, h.height), (4, coefs, r.width, r.height));
        assert_eq!((back.re_axis, back.im_axis, back.residual, back.coeffs), (r.re_axis, r.im_axis, r.residual, r.coeffs));
        assert!(from_bytes(&b[..b.len() - 10]).is_err());
        assert!(from_bytes(b"AFR1").is_err());
    }

    /// cargo test --release --lib saved_size -- --ignored --nocapture
    #[test]
    #[ignore]
    fn saved_size() {
        let coefs = Coefs { set: CoefSet::Ints, max: 6, zero: true, zero_root: true, no_orbs: false };
        let plan = Plan::new(5, &coefs, false).unwrap();
        let (cr, ci, hw) = (0.3, 0.9, 0.2);
        let (w, h) = (1080usize, 2400usize);
        let hx = hw * w as f64 / h as f64;
        let r = render(&plan, &Region { re: (cr - hx, cr + hx), im: (ci - hw, ci + hw), width: w }, 12, &Default::default(), &Default::default()).unwrap();
        let t = std::time::Instant::now();
        let b = to_bytes(&Settings::default(), &r, 5, &coefs);
        let made = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        from_bytes(&b).unwrap();
        let raw = 8 * (r.width + r.height + r.residual.len()) + 4 * r.coeffs.len();
        eprintln!("{}x{} order 5: {:.1} MB (from {:.1} MB) in {made:.2} s, read in {:.2} s", r.width, r.height, b.len() as f64 / 1e6, raw as f64 / 1e6, t.elapsed().as_secs_f64());
    }

    #[test]
    fn ids() {
        let (a, b) = (new_id(), new_id());
        assert!(a != b && valid_id(&a) && valid_id(&b));
        assert!(!valid_id("") && !valid_id("../x") && !valid_id("a.b"));
    }
}
