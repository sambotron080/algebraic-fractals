//! Finds the lines of stars (see algfrac::lines) in a saved render (a `.afr` file from
//! the settings folder's `renders`) and draws them over it.
//!
//!   cargo run --release --example lines_check -- <render.afr> <out.png>
//!   ... <render.afr> <out.png> raw          the image without the lines
//!   ... <render.afr> - steps                the commonest steps between neighbouring stars
//!   ... <render.afr> - dump <col> <row>     the stars within 12 px of a pixel

use algfrac::colour::{colourise, ColourBy, Colormap, Stats, Style};
use algfrac::lines::{find_lines, poly_text, stars_of};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("can't read the render");
    // a saved render (.afr) or the command line's data file (.algf)
    let (h, r) = match algfrac::saved::from_bytes(&bytes) {
        Ok((_, h, r)) => (h, r),
        Err(_) => algfrac::algf::from_bytes(&bytes).expect("not a saved render or .algf file"),
    };
    println!("order {}, max coefficient {}, {} x {}", h.order, h.coefs.max, r.width, r.height);
    let style = Style { by: ColourBy::Log, cmap: Colormap::Inferno, ..Style::default() };
    let mut rgb = colourise(&r, &Stats::new(&r), &style);
    let (w, hh) = (r.width, r.height);
    if args.get(3).is_some_and(|a| a == "raw") {
        algfrac::png::write_png(&args[2], w, hh, &rgb).expect("can't write the image");
        return;
    }
    let px = (r.re_axis[w - 1] - r.re_axis[0]) / (w - 1) as f64;
    let view = (r.re_axis[0], r.re_axis[w - 1], r.im_axis[hh - 1], r.im_axis[0]);
    let t = std::time::Instant::now();
    let stars = stars_of(&r);
    if args.get(3).is_some_and(|a| a == "steps") {
        // the most common steps between each star and its k-th nearest neighbour
        use std::collections::HashMap;
        let pos: Vec<(f64, f64)> = stars.iter().map(|(_, z)| ((z.0 - r.re_axis[0]) / px, (r.im_axis[0] - z.1) / px)).collect();
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in pos.iter().enumerate() {
            grid.entry(((p.0 / 16.0) as i64, (p.1 / 16.0) as i64)).or_default().push(i);
        }
        for k in 0..3 {
            let mut counts: HashMap<Vec<i64>, (usize, f64)> = HashMap::new();
            for (i, p) in pos.iter().enumerate() {
                let (cx, cy) = ((p.0 / 16.0) as i64, (p.1 / 16.0) as i64);
                let mut near: Vec<(f64, usize)> = Vec::new();
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for &j in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                            if j != i {
                                near.push(((pos[j].0 - p.0).hypot(pos[j].1 - p.1), j));
                            }
                        }
                    }
                }
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                if let Some(&(d, j)) = near.get(k) {
                    let (a, b) = (&stars[i].0, &stars[j].0);
                    let n = a.len().max(b.len());
                    let g = |v: &Vec<i64>, x: usize| *v.get(x).unwrap_or(&0);
                    let best = [-1, 1]
                        .iter()
                        .map(|&s| algfrac::lines::primitive(&(0..n).map(|x| g(b, x) + s * g(a, x)).collect::<Vec<_>>()))
                        .min_by_key(|q| q.iter().map(|c| c.abs()).max().unwrap_or(0))
                        .unwrap();
                    let e = counts.entry(best).or_default();
                    e.0 += 1;
                    e.1 += d;
                }
            }
            let mut v: Vec<_> = counts.into_iter().collect();
            v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
            println!("neighbour {}:", k + 1);
            for (q, (c, d)) in v.iter().take(8) {
                println!("  {c:6}  {:30}  mean distance {:.1} px", poly_text(q), d / *c as f64);
            }
        }
        return;
    }
    if args.get(3).is_some_and(|a| a == "px") {
        // the best polynomial and residual at some pixels
        for (c, rr) in [(0, 0), (384, 384), (700, 100), (100, 700), (767, 767)] {
            let i = rr * r.width + c;
            println!("({c}, {rr}): {:?}, residual {:.3e}", r.coeffs_at(rr, c), r.residual[i]);
        }
        return;
    }
    if args.get(3).is_some_and(|a| a == "dump") {
        // the stars within 12 px of pixel (col, row), with their pixel positions
        let (c0, r0): (f64, f64) = (args[4].parse().unwrap(), args[5].parse().unwrap());
        let mut near: Vec<_> = stars
            .iter()
            .map(|(p, z)| (p, (z.0 - r.re_axis[0]) / px, (r.im_axis[0] - z.1) / px))
            .filter(|(_, c, rr)| (c - c0).hypot(rr - r0) < 12.0)
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (p, c, rr) in near {
            println!("{c:7.1} {rr:7.1}  {p:?}");
        }
        return;
    }
    if args.get(3).is_some_and(|a| a == "planes") {
        // the planes spanned by each star and its 8 nearest neighbours, by how many stars
        use algfrac::lines::Plane;
        use std::collections::{HashMap, HashSet};
        let pos: Vec<(f64, f64)> = stars.iter().map(|(_, z)| ((z.0 - r.re_axis[0]) / px, (r.im_axis[0] - z.1) / px)).collect();
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in pos.iter().enumerate() {
            grid.entry(((p.0 / 16.0) as i64, (p.1 / 16.0) as i64)).or_default().push(i);
        }
        let mut planes: HashMap<Plane, HashSet<usize>> = HashMap::new();
        for (i, p) in pos.iter().enumerate() {
            let (cx, cy) = ((p.0 / 16.0) as i64, (p.1 / 16.0) as i64);
            let mut near: Vec<(f64, usize)> = Vec::new();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for &j in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        if j != i {
                            near.push(((pos[j].0 - p.0).hypot(pos[j].1 - p.1), j));
                        }
                    }
                }
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for &(_, j) in near.iter().take(8) {
                if let Some(pl) = Plane::of(&stars[i].0, &stars[j].0) {
                    planes.entry(pl).or_default().extend([i, j]);
                }
            }
        }
        let mut v: Vec<_> = planes.into_iter().collect();
        v.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        println!("{} planes", v.len());
        for (pl, s) in v.iter().take(15) {
            let all: Vec<usize> = (0..stars.len()).filter(|&i| pl.has(&stars[i].0)).collect();
            let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
            for &i in &all {
                lo = (lo.0.min(pos[i].0), lo.1.min(pos[i].1));
                hi = (hi.0.max(pos[i].0), hi.1.max(pos[i].1));
            }
            println!("  {:5} from pairs, {:5} in all, x {:.0}..{:.0}, y {:.0}..{:.0}", s.len(), all.len(), lo.0, hi.0, lo.1, hi.1);
        }
        return;
    }
    let lines = find_lines(&stars, view, px, 0.75, 3.0, 12, 40);
    if args.get(3).is_some_and(|a| a == "profile") {
        // the stars within 3 px of line k, by distance along it: (along, off) in pixels
        let l = &lines[args[4].parse::<usize>().unwrap()];
        println!("parts {:?} of {} samples", l.parts, l.points.len());
        let mut along = vec![0.0];
        for w in l.points.windows(2) {
            along.push(along.last().unwrap() + (w[1].1 .0 - w[0].1 .0).hypot(w[1].1 .1 - w[0].1 .1) / px);
        }
        let mut rows = Vec::new();
        for (_, z) in &stars {
            let (k, d) = l.points.iter().enumerate().map(|(k, p)| (k, (p.1 .0 - z.0).hypot(p.1 .1 - z.1) / px)).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            if d <= 3.0 && k > 0 && k + 1 < l.points.len() {
                rows.push((along[k], d, k));
            }
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (a, d, k) in rows {
            let inpart = l.parts.iter().any(|&(s, e)| (s..=e).contains(&k));
            println!("{a:8.1} {d:5.2} {}", if inpart { "" } else { "  (not drawn)" });
        }
        return;
    }
    println!("{} stars, {} lines, in {:.0} ms", stars.len(), lines.len(), t.elapsed().as_secs_f64() * 1000.0);
    for (k, l) in lines.iter().enumerate() {
        println!("line {k}: {} stars, {:.1}x chance, step {}, {} parts", l.stars, l.excess, poly_text(&l.pencil.q), l.parts.len());
        let col = if k < 8 { [80, 255, 255] } else { [120, 255, 80] };
        for &z in l.parts.iter().flat_map(|&(a, b)| &l.drawn[a..=b]) {
            let c = ((z.0 - r.re_axis[0]) / px).round();
            let row = ((r.im_axis[0] - z.1) / px).round();
            if c >= 0.0 && row >= 0.0 && (c as usize) < w && (row as usize) < hh {
                let i = (row as usize * w + c as usize) * 3;
                rgb[i..i + 3].copy_from_slice(&col);
            }
        }
    }
    algfrac::png::write_png(&args[2], w, hh, &rgb).expect("can't write the image");
}
