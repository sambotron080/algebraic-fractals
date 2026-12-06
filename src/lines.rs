//! The lines of stars: strings of beads.
//!
//! An arithmetic progression of polynomials p, p + q, p + 2q, ... puts a star at the
//! root of each member, and as t runs over the real numbers the roots of p + t·q move
//! along smooth curves, the *root locus* {z : p(z)/q(z) is real}. So the stars of a
//! progression are beads on a curve. A step q with small coefficients lets many members
//! fit within the max coefficient, and the beads show as a line; other progressions
//! with the same step (or nearly the same curve) add more beads to it.
//!
//! Around a flower (a quadratic number β, a root of a quadratic f) the stars are about
//! β − λ/μ, where μ = f'(β)·s(β) runs over a lattice as p = f·s + r. A row of that
//! lattice is a progression whose step is f·s_v, and its curve is a circle through β,
//! tangent there to a direction set by the row: each family of rows gives circles all
//! touching at β, like the field lines of a magnet. Palindromic steps put the beads on
//! the unit circle (p/q is real there when both read the same backwards).
//!
//! Rather than predict which progressions show, `find_lines` finds them among the
//! stars of a render (`stars_of`): steps that link many neighbouring stars
//! (`find_families`), each traced right across the view, kept if far more stars lie on
//! it than would by chance. `path_between` picks one through two points for a video to
//! follow (`LocusPath`).

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

// ---------------------------------------------------------------- strings of beads

type C = (f64, f64);

fn cmul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn cdiv(a: C, b: C) -> C {
    let n = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / n, (a.1 * b.0 - a.0 * b.1) / n)
}

fn cabs(a: C) -> f64 {
    a.0.hypot(a.1)
}

/// p(z) and p'(z), coefficients [c0..cn].
fn eval(c: &[f64], z: C) -> (C, C) {
    let (mut v, mut d) = ((0.0, 0.0), (0.0, 0.0));
    for &k in c.iter().rev() {
        d = cmul(d, z);
        d = (d.0 + v.0, d.1 + v.1);
        v = cmul(v, z);
        v = (v.0 + k, v.1);
    }
    (v, d)
}

/// The root of c near `z` by Newton's method, if it converges.
fn newton(c: &[f64], mut z: C) -> Option<C> {
    for _ in 0..60 {
        let (v, d) = eval(c, z);
        if d == (0.0, 0.0) {
            return None;
        }
        let dz = cdiv(v, d);
        z = (z.0 - dz.0, z.1 - dz.1);
        if cabs(dz) <= 4.0 * f64::EPSILON * cabs(z).max(1e-300) {
            return Some(z);
        }
    }
    let (v, d) = eval(c, z);
    (cabs(cdiv(v, d)) <= 1e-12 * cabs(z).max(1e-300)).then_some(z)
}

fn gcd_all(v: &[i64]) -> i64 {
    v.iter().fold(0, |g, &x| gcd(g, x))
}

/// v divided by the gcd of its entries, with the highest nonzero entry positive.
pub fn primitive(v: &[i64]) -> Vec<i64> {
    let g = gcd_all(v).max(1);
    let s = if v.iter().rev().find(|&&x| x != 0).is_some_and(|&x| x < 0) { -g } else { g };
    let mut out: Vec<i64> = v.iter().map(|x| x / s).collect();
    while out.len() > 1 && *out.last().unwrap() == 0 {
        out.pop();
    }
    out
}

/// The sign convention of the renders: the highest nonzero coefficient positive.
fn normal(v: &[i64]) -> Vec<i64> {
    let neg = v.iter().rev().find(|&&x| x != 0).is_some_and(|&x| x < 0);
    v.iter().map(|&x| if neg { -x } else { x }).collect()
}

/// The polynomial as text, highest power first ("12x³ − 7x² + 5x").
pub fn poly_text(c: &[i64]) -> String {
    let sup = |n: usize| -> String {
        n.to_string().chars().map(|d| ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'][d as usize - '0' as usize]).collect()
    };
    let mut s = String::new();
    for (k, &c) in c.iter().enumerate().rev() {
        if c == 0 {
            continue;
        }
        let sign = if c < 0 { "−" } else { "+" };
        if s.is_empty() {
            if c < 0 {
                s.push('−');
            }
        } else {
            s += &format!(" {sign} ");
        }
        let a = c.abs();
        if a != 1 || k == 0 {
            s += &a.to_string();
        }
        match k {
            0 => {}
            1 => s.push('x'),
            _ => s += &format!("x{}", sup(k)),
        }
    }
    if s.is_empty() {
        "0".into()
    } else {
        s
    }
}

/// An arithmetic progression of polynomials p, p + q, p + 2q, ... As t runs over the
/// real numbers, the roots of p + t·q move along curves (the root locus, where
/// p(z)/q(z) is real), and at every whole t there is a star: a string of beads. When q
/// has small coefficients, many members fit within the max coefficient, and the beads
/// show as a line.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pencil {
    pub p: Vec<i64>,
    pub q: Vec<i64>,
}

impl Pencil {
    /// The coefficients of p + t·q.
    pub fn at(&self, t: f64) -> Vec<f64> {
        let n = self.p.len().max(self.q.len());
        (0..n).map(|k| *self.p.get(k).unwrap_or(&0) as f64 + t * *self.q.get(k).unwrap_or(&0) as f64).collect()
    }

    /// The member at whole number j, p + j·q.
    pub fn member(&self, j: i64) -> Vec<i64> {
        let n = self.p.len().max(self.q.len());
        (0..n).map(|k| self.p.get(k).unwrap_or(&0) + j * self.q.get(k).unwrap_or(&0)).collect()
    }

    /// The root of p + t·q near `z`.
    pub fn root(&self, t: f64, z: (f64, f64)) -> Option<(f64, f64)> {
        newton(&self.at(t), z)
    }

    /// Follows the root that is at `z0` when t = t0 until t = t1: (t, z) samples, at
    /// most `step` apart in z. None if the root can't be followed (it meets another).
    pub fn trace(&self, t0: f64, t1: f64, z0: (f64, f64), step: f64) -> Option<Vec<(f64, (f64, f64))>> {
        let (pts, whole) = self.walk(t0, t1, z0, step, &|_| false);
        whole.then_some(pts)
    }

    /// Like `trace`, but stops (keeping what it has) where `stop(z)` is true, or where
    /// the root can't be followed. Returns the samples and whether it reached t1.
    pub fn walk(&self, t0: f64, t1: f64, z0: (f64, f64), step: f64, stop: &dyn Fn((f64, f64)) -> bool) -> (Vec<(f64, (f64, f64))>, bool) {
        let Some(mut z) = self.root(t0, z0) else { return (Vec::new(), false) };
        let mut t = t0;
        let mut out = vec![(t, z)];
        let dir = if t1 >= t0 { 1.0 } else { -1.0 };
        let mut h = (t1 - t0).abs().min(0.25) * dir;
        let mut guard = 0;
        while (t1 - t) * dir > 0.0 {
            guard += 1;
            if guard > 200_000 || stop(z) {
                return (out, false);
            }
            let tn = if (t + h - t1) * dir > 0.0 { t1 } else { t + h };
            // predict along the tangent dz/dt = -q(z)/f'(z), then correct
            let f = self.at(t);
            let (_, d) = eval(&f, z);
            let qc: Vec<f64> = self.q.iter().map(|&c| c as f64).collect();
            let (qv, _) = eval(&qc, z);
            let dzdt = cdiv((-qv.0, -qv.1), d);
            let pred = (z.0 + dzdt.0 * (tn - t), z.1 + dzdt.1 * (tn - t));
            let ok = newton(&self.at(tn), pred).filter(|&zn| {
                let moved = cabs((zn.0 - z.0, zn.1 - z.1));
                let fix = cabs((zn.0 - pred.0, zn.1 - pred.1));
                moved <= step && fix <= 0.2 * moved + 64.0 * f64::EPSILON * cabs(zn).max(1e-300)
            });
            match ok {
                Some(zn) => {
                    (t, z) = (tn, zn);
                    out.push((t, z));
                    h *= 1.5;
                }
                None => {
                    h = (tn - t) / 2.0;
                    if h.abs() < 1e-9 * (1.0 + t.abs()) {
                        return (out, false);
                    }
                }
            }
        }
        (out, true)
    }
}

/// A line of stars found in a render: the root locus of `pencil` through the view,
/// sampled at `points` (t, z), with `stars` stars of the render lying on it, `excess`
/// times as many as lie that close by chance there. The stars drift slowly off the curve
/// (a strand is a bundle of nearly identical curves): `drawn` follows them, point for
/// point beside `points`. `parts` are the stretches with stars on them (index ranges into
/// both), the ones worth drawing.
#[derive(Clone, Debug)]
pub struct FoundLine {
    pub pencil: Pencil,
    pub points: Vec<(f64, (f64, f64))>,
    pub drawn: Vec<(f64, f64)>,
    pub stars: usize,
    pub excess: f64,
    pub parts: Vec<(usize, usize)>,
}

/// Stars further from a line than this many pixels (and within twice it) measure the
/// density around it.
const BESIDE: f64 = 3.0;
/// A stretch of line with no stars on it for more than GAP_TIMES its typical spacing (but
/// at least GAP pixels, and at most a quarter of the view) isn't drawn.
const GAP: f64 = 24.0;
const GAP_TIMES: f64 = 4.0;
/// How far (pixels) a line may shift sideways off its curve to follow its stars.
const TRACK: f64 = 4.0;

/// The lines of stars in a render's `stars` (see `stars_of`): the root loci of the
/// strongest strings of beads, traced right across the view (x0..x1, y0..y1, pixel size
/// `px`). Each counts the stars within `near` pixels of it, and is kept if that's at
/// least `min_excess` times as many as lie as close by chance (judged from the stars 3–6
/// px either side). Then the lines with the most stars, each star counted for one line
/// only: at most `limit` lines, of at least `min_stars`.
pub fn find_lines(
    stars: &[(Vec<i64>, (f64, f64))],
    view: (f64, f64, f64, f64),
    px: f64,
    near: f64,
    min_excess: f64,
    min_stars: usize,
    limit: usize,
) -> Vec<FoundLine> {
    use std::collections::{HashMap, HashSet};
    let (x0, x1, y0, y1) = view;
    let families = find_families(stars, 4, 12);
    // the candidates: the longest chains of each of the strongest families
    let mut chains: Vec<&Chain> = Vec::new();
    for f in &families {
        let mut c: Vec<&Chain> = f.chains.iter().collect();
        c.sort_by(|a, b| b.js.len().cmp(&a.js.len()));
        chains.extend(c.into_iter().take(80));
    }
    // stars on a grid of cells as wide as the band beside the line
    let cell = 2.0 * BESIDE * px;
    let key = |z: (f64, f64)| (((z.0 - x0) / cell).floor() as i64, ((z.1 - y0) / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (_, z)) in stars.iter().enumerate() {
        grid.entry(key(*z)).or_default().push(i);
    }
    let margin = 0.02 * (x1 - x0).max(y1 - y0);
    let outside = move |z: (f64, f64)| z.0 < x0 - margin || z.0 > x1 + margin || z.1 < y0 - margin || z.1 > y1 + margin;
    let step = px / 2.0;
    let mut cands: Vec<(FoundLine, Vec<usize>)> = Vec::new();
    let mut seen_pencils: HashSet<Pencil> = HashSet::new();
    for c in chains {
        if !seen_pencils.insert(c.pencil.clone()) {
            continue;
        }
        let mid = c.js.len() / 2;
        let (tm, zm) = (c.js[mid] as f64, c.roots[mid]);
        let (mut back, _) = c.pencil.walk(tm, tm - 1e6, zm, step, &outside);
        let (fwd, _) = c.pencil.walk(tm, tm + 1e6, zm, step, &outside);
        back.reverse();
        if back.is_empty() {
            continue;
        }
        let seed = back.len() - 1; // where the walk started, at the chain's middle star
        back.extend(fwd.into_iter().skip(1));
        if back.len() < 2 {
            continue;
        }
        // distance along the curve (in pixels) at each sample
        let mut along = Vec::with_capacity(back.len());
        let mut s = 0.0;
        for (k, p) in back.iter().enumerate() {
            if k > 0 {
                s += cabs((p.1 .0 - back[k - 1].1 .0, p.1 .1 - back[k - 1].1 .1)) / px;
            }
            along.push(s);
        }
        // each nearby star: how far along the curve, and how far to its left (pixels)
        let reach = TRACK + 2.0 * BESIDE;
        let mut near_stars: HashMap<usize, (f64, f64)> = HashMap::new();
        for (k, w) in back.windows(2).enumerate() {
            let (a, b) = (w[0].1, w[1].1);
            let (sx, sy) = (b.0 - a.0, b.1 - a.1);
            let l2 = sx * sx + sy * sy;
            if l2 == 0.0 {
                continue;
            }
            let (cx, cy) = key(a);
            for dx in -2..=2 {
                for dy in -2..=2 {
                    for &i in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        let z = stars[i].1;
                        let (vx, vy) = (z.0 - a.0, z.1 - a.1);
                        let u = (vx * sx + vy * sy) / l2;
                        if !(-0.01..=1.01).contains(&u) {
                            continue; // nearer another segment
                        }
                        let off = (sx * vy - sy * vx) / l2.sqrt() / px;
                        if off.abs() <= reach && near_stars.get(&i).is_none_or(|e| off.abs() < e.1.abs()) {
                            near_stars.insert(i, (along[k] + u * (along[k + 1] - along[k]), off));
                        }
                    }
                }
            }
        }
        // Follow the strand out from the middle star: its stars drift slowly off the
        // curve (it's a bundle of nearly identical curves), so the line shifts sideways
        // to follow each next star within `near` of where it has got to.
        let mut ordered: Vec<(f64, f64, usize)> = near_stars.iter().map(|(&i, &(a, o))| (a, o, i)).collect();
        ordered.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.2.cmp(&q.2)));
        let start = ordered.partition_point(|e| e.0 < along[seed]);
        let mut on = Vec::new();
        let mut knots = vec![(along[seed], 0.0)];
        for dir in [1i32, -1] {
            let mut o: f64 = 0.0;
            let range: Box<dyn Iterator<Item = &(f64, f64, usize)>> =
                if dir > 0 { Box::new(ordered[start..].iter()) } else { Box::new(ordered[..start].iter().rev()) };
            for &(a, off, i) in range {
                let r = off - o;
                if r.abs() <= near {
                    on.push(i);
                    o = (o + 0.5 * r).clamp(-TRACK, TRACK);
                    knots.push((a, o));
                }
            }
        }
        knots.sort_by(|p, q| p.0.total_cmp(&q.0));
        // the offset at any distance along: straight between the stars that set it
        let offset_at = |a: f64| -> f64 {
            let k = knots.partition_point(|e| e.0 < a);
            match (k.checked_sub(1).map(|j| knots[j]), knots.get(k)) {
                (Some(p), Some(q)) if q.0 > p.0 => p.1 + (q.1 - p.1) * (a - p.0) / (q.0 - p.0),
                (Some(p), _) => p.1,
                (None, Some(q)) => q.1,
                (None, None) => 0.0,
            }
        };
        let beside = ordered.iter().filter(|e| (BESIDE..=2.0 * BESIDE).contains(&(e.1 - offset_at(e.0)).abs())).count();
        // the band beside is 2·BESIDE wide in all (both sides), the line's 2·near
        let chance = (beside as f64 * near / BESIDE).max(1.0);
        let excess = on.len() as f64 / chance;
        if excess < min_excess || on.len() < min_stars {
            continue;
        }
        // where to draw it: the curve, shifted sideways by the offset
        let drawn: Vec<(f64, f64)> = (0..back.len())
            .map(|k| {
                let (a, b) = (back[k.saturating_sub(1)].1, back[(k + 1).min(back.len() - 1)].1);
                let (sx, sy) = (b.0 - a.0, b.1 - a.1);
                let l = sx.hypot(sy).max(f64::MIN_POSITIVE);
                let o = offset_at(along[k]) * px;
                (back[k].1 .0 - sy / l * o, back[k].1 .1 + sx / l * o)
            })
            .collect();
        // The stretches worth drawing: from star to star along the curve, bridging gaps
        // up to a few times the line's own typical spacing (some lines' stars are tens of
        // pixels apart), but not the far wider gap across a flower's empty middle.
        let mut marks: Vec<f64> = on.iter().map(|i| near_stars[i].0).collect();
        marks.sort_by(f64::total_cmp);
        let mut spacings: Vec<f64> = marks.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.0).collect();
        spacings.sort_by(f64::total_cmp);
        let typical = spacings.get(spacings.len() / 2).copied().unwrap_or(GAP);
        let size = ((x1 - x0).max(y1 - y0) / px).max(1.0);
        let gap = (GAP_TIMES * typical).clamp(GAP, size / 4.0);
        let pad = gap.min(GAP); // drawn a little past the end stars
        let index_at = |a: f64| along.partition_point(|&v| v < a).min(back.len() - 1);
        let mut parts: Vec<(usize, usize)> = Vec::new();
        let mut last = f64::MIN;
        for m in marks {
            let (lo, hi) = (index_at(m - pad), index_at(m + pad));
            match parts.last_mut() {
                Some(p) if m - last <= gap => p.1 = p.1.max(hi),
                _ => parts.push((lo, hi)),
            }
            last = m;
        }
        let n = on.len();
        cands.push((FoundLine { pencil: c.pencil.clone(), points: back, drawn, stars: n, excess, parts }, on));
    }
    // greedy: the line with the most stars not already on a chosen line
    let mut claimed: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    while out.len() < limit {
        let best = cands
            .iter()
            .enumerate()
            .map(|(k, (_, on))| (on.iter().filter(|i| !claimed.contains(i)).count(), k))
            .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        match best {
            Some((n, k)) if n >= min_stars => {
                let (mut line, on) = cands.swap_remove(k);
                claimed.extend(on.iter().copied());
                line.stars = n;
                out.push(line);
            }
            _ => break,
        }
    }
    out
}

/// A string of beads found in a render: members `p + j·q` for j in `js` (rising), whose
/// roots are `roots`.
#[derive(Clone, Debug)]
pub struct Chain {
    pub pencil: Pencil,
    pub js: Vec<i64>,
    pub roots: Vec<(f64, f64)>,
}

/// All the chains sharing one step q: around a flower these are its field lines.
#[derive(Clone, Debug)]
pub struct Family {
    pub q: Vec<i64>,
    pub chains: Vec<Chain>,
}

impl Family {
    pub fn stars(&self) -> usize {
        self.chains.iter().map(|c| c.js.len()).sum()
    }
}

/// The stars of a render: each distinct best polynomial, with its root (by Newton from
/// its lowest-residual pixel), keeping those whose root is inside the image.
pub fn stars_of(r: &crate::engine::Render) -> Vec<(Vec<i64>, (f64, f64))> {
    use std::collections::HashMap;
    let mut best: HashMap<&[i32], usize> = HashMap::new();
    for i in 0..r.width * r.height {
        let c = &r.coeffs[i * r.nterms..(i + 1) * r.nterms];
        best.entry(c).and_modify(|b| {
            if r.residual[i] < r.residual[*b] {
                *b = i;
            }
        }).or_insert(i);
    }
    let (x0, x1) = (r.re_axis[0], r.re_axis[r.width - 1]);
    let (y0, y1) = (r.im_axis[r.height - 1], r.im_axis[0]);
    let mut out: Vec<(Vec<i64>, (f64, f64))> = best
        .into_iter()
        .filter_map(|(c, i)| {
            let cf: Vec<f64> = c.iter().map(|&v| v as f64).collect();
            let z = newton(&cf, (r.re_axis[i % r.width], r.im_axis[i / r.width]))?;
            ((x0..=x1).contains(&z.0) && (y0..=y1).contains(&z.1)).then(|| (c.iter().map(|&v| v as i64).collect(), z))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0)); // deterministic
    out
}

/// The strings of beads among `stars`: steps q that link many neighbouring stars
/// (p, p + q, p + 2q, ... with at most one missing in a row), grouped into families by
/// step, the families with the most stars first: at most `limit` families, of chains of
/// at least `min_chain` stars.
pub fn find_families(stars: &[(Vec<i64>, (f64, f64))], min_chain: usize, limit: usize) -> Vec<Family> {
    use std::collections::{HashMap, HashSet};
    let n = stars.len();
    if n < 2 {
        return Vec::new();
    }
    // a grid of cells, about 2 stars each, to find each star's nearest neighbours
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (_, z) in stars {
        (x0, x1, y0, y1) = (x0.min(z.0), x1.max(z.0), y0.min(z.1), y1.max(z.1));
    }
    let cell = (((x1 - x0) * (y1 - y0)).max(1e-300) / n as f64 * 2.0).sqrt();
    let key = |z: (f64, f64)| (((z.0 - x0) / cell) as i64, ((z.1 - y0) / cell) as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (_, z)) in stars.iter().enumerate() {
        grid.entry(key(*z)).or_default().push(i);
    }
    let len = stars.iter().map(|s| s.0.len()).max().unwrap_or(0);
    let pad = |v: &[i64]| -> Vec<i64> { (0..len).map(|k| *v.get(k).unwrap_or(&0)).collect() };
    let polys: Vec<Vec<i64>> = stars.iter().map(|s| pad(&s.0)).collect();
    let index: HashMap<&[i64], usize> = polys.iter().enumerate().map(|(i, p)| (p.as_slice(), i)).collect();
    // count the steps between near neighbours
    let mut counts: HashMap<Vec<i64>, Vec<usize>> = HashMap::new();
    for (i, (_, z)) in stars.iter().enumerate() {
        let (cx, cy) = key(*z);
        let mut near: Vec<(f64, usize)> = Vec::new();
        for dx in -2..=2 {
            for dy in -2..=2 {
                if let Some(v) = grid.get(&(cx + dx, cy + dy)) {
                    near.extend(v.iter().filter(|&&j| j != i).map(|&j| (cabs((stars[j].1 .0 - z.0, stars[j].1 .1 - z.1)), j)));
                }
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, j) in near.iter().take(8) {
            if j < i {
                continue; // each pair once
            }
            for s in [-1, 1] {
                let d: Vec<i64> = polys[j].iter().zip(&polys[i]).map(|(b, a)| b + s * a).collect();
                if d.iter().any(|&x| x != 0) {
                    counts.entry(primitive(&d)).or_default().extend([i, j]);
                }
            }
        }
    }
    let mut steps: Vec<(Vec<usize>, Vec<i64>)> = counts.into_iter().filter(|(_, c)| c.len() >= 6).map(|(q, c)| (c, q)).collect();
    steps.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.1.cmp(&b.1)));
    steps.truncate(400);
    let find = |v: &[i64]| index.get(normal(v).as_slice()).copied();
    let mut families: Vec<Family> = Vec::new();
    for (seen, q) in steps {
        let q = pad(&q);
        let mut used: HashSet<usize> = HashSet::new();
        let mut chains = Vec::new();
        let mut seen = seen;
        seen.sort_unstable();
        seen.dedup();
        for start in seen {
            if used.contains(&start) {
                continue;
            }
            // walk back to the first member (allowing one missing), then forward
            let at = |base: &[i64], j: i64| -> Vec<i64> { base.iter().zip(&q).map(|(a, b)| a + j * b).collect() };
            let base = polys[start].clone();
            let mut lo = 0i64;
            while find(&at(&base, lo - 1)).is_some() || find(&at(&base, lo - 2)).is_some() {
                lo -= if find(&at(&base, lo - 1)).is_some() { 1 } else { 2 };
            }
            let mut js = Vec::new();
            let mut members = Vec::new();
            let mut j = lo;
            loop {
                match find(&at(&base, j)) {
                    Some(m) => {
                        js.push(j - lo);
                        members.push(m);
                        j += 1;
                    }
                    None if find(&at(&base, j + 1)).is_some() => j += 1,
                    None => break,
                }
            }
            used.extend(members.iter().copied());
            if members.len() >= min_chain {
                let p = at(&base, lo);
                chains.push(Chain { pencil: Pencil { p, q: q.clone() }, js, roots: members.iter().map(|&m| stars[m].1).collect() });
            }
        }
        if !chains.is_empty() {
            families.push(Family { q: primitive(&q), chains });
        }
    }
    families.sort_by(|a, b| b.stars().cmp(&a.stars()).then(a.q.cmp(&b.q)));
    // a star belongs to the strongest family that has it
    let mut taken: HashSet<Vec<i64>> = HashSet::new();
    let mut out = Vec::new();
    for mut f in families {
        f.chains.retain(|c| c.js.iter().all(|&j| !taken.contains(&normal(&c.pencil.member(j)))));
        if f.chains.is_empty() {
            continue;
        }
        for c in &f.chains {
            taken.extend(c.js.iter().map(|&j| normal(&c.pencil.member(j))));
        }
        out.push(f);
        if out.len() >= limit {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------- following a line

/// A stretch of a line of stars for a video to follow: the root of `pencil` that is at
/// `z0` when t = t0, followed until t = t1.
#[derive(Clone, Debug)]
pub struct LocusPath {
    pub pencil: Pencil,
    pub t0: f64,
    pub z0: (f64, f64),
    pub t1: f64,
    /// (length so far, t, z) along the way
    table: Vec<(f64, f64, (f64, f64))>,
}

impl PartialEq for LocusPath {
    fn eq(&self, o: &LocusPath) -> bool {
        (&self.pencil, self.t0, self.z0, self.t1) == (&o.pencil, o.t0, o.z0, o.t1)
    }
}

impl LocusPath {
    /// None if the root can't be followed from t0 to t1.
    pub fn new(pencil: Pencil, t0: f64, z0: (f64, f64), t1: f64) -> Option<LocusPath> {
        let rough = pencil.trace(t0, t1, z0, f64::INFINITY)?;
        let len: f64 = rough.windows(2).map(|w| cabs((w[1].1 .0 - w[0].1 .0, w[1].1 .1 - w[0].1 .1))).sum();
        let pts = pencil.trace(t0, t1, z0, (len / 2000.0).max(f64::MIN_POSITIVE))?;
        let mut s = 0.0;
        let mut table = Vec::with_capacity(pts.len());
        for (k, &(t, z)) in pts.iter().enumerate() {
            if k > 0 {
                let p = pts[k - 1].1;
                s += cabs((z.0 - p.0, z.1 - p.1));
            }
            table.push((s, t, z));
        }
        Some(LocusPath { pencil, t0, z0, t1, table })
    }

    pub fn start(&self) -> (f64, f64) {
        self.table[0].2
    }

    pub fn end(&self) -> (f64, f64) {
        self.table[self.table.len() - 1].2
    }

    /// The length along the line.
    pub fn length(&self) -> f64 {
        self.table[self.table.len() - 1].0
    }

    /// How many of the progression's stars lie along the way (whole numbers t).
    pub fn beads(&self) -> usize {
        let (lo, hi) = (self.t0.min(self.t1), self.t0.max(self.t1));
        (hi.floor() - lo.ceil() + 1.0).max(0.0) as usize
    }

    /// The point a fraction `frac` of the length along: exactly on the line (Newton at
    /// the t found from the table), and exactly the ends at 0 and 1.
    pub fn point_at(&self, frac: f64) -> (f64, f64) {
        if frac <= 0.0 {
            return self.start();
        }
        if frac >= 1.0 {
            return self.end();
        }
        let s = frac * self.length();
        let k = self.table.partition_point(|e| e.0 <= s).clamp(1, self.table.len() - 1);
        let (a, b) = (self.table[k - 1], self.table[k]);
        let u = if b.0 > a.0 { (s - a.0) / (b.0 - a.0) } else { 0.0 };
        let t = a.1 + u * (b.1 - a.1);
        let guess = (a.2 .0 + u * (b.2 .0 - a.2 .0), a.2 .1 + u * (b.2 .1 - a.2 .1));
        self.pencil.root(t, guess).unwrap_or(guess)
    }

    /// The nearest point of the path to z.
    pub fn project(&self, z: (f64, f64)) -> (f64, f64) {
        nearest_on(self.table.iter().map(|e| e.2), z).0
    }

    /// t and the point a fraction `frac` of the length along.
    fn at_fraction(&self, frac: f64) -> (f64, (f64, f64)) {
        let s = frac.clamp(0.0, 1.0) * self.length();
        let k = self.table.partition_point(|e| e.0 <= s).clamp(1, self.table.len() - 1);
        let (a, b) = (self.table[k - 1], self.table[k]);
        let u = if b.0 > a.0 { ((s - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
        (a.1 + u * (b.1 - a.1), self.point_at(frac))
    }

    /// The two halves either side of the point a fraction `frac` along.
    pub fn split(&self, frac: f64) -> Option<(LocusPath, LocusPath)> {
        let (t, z) = self.at_fraction(frac);
        Some((LocusPath::new(self.pencil.clone(), self.t0, self.z0, t)?, LocusPath::new(self.pencil.clone(), t, z, self.t1)?))
    }

    /// The same stretch the other way.
    pub fn reversed(&self) -> Option<LocusPath> {
        LocusPath::new(self.pencil.clone(), self.t1, self.end(), self.t0)
    }

    /// This stretch followed by `next`, if that carries on along the same curve.
    pub fn join(&self, next: &LocusPath) -> Option<LocusPath> {
        let e = self.end();
        // (allowing for rounding: the two ends are the same root, found twice)
        let close = cabs((next.start().0 - e.0, next.start().1 - e.1)) <= 1e-9 * self.length() + 1e-13 * cabs(e);
        (self.pencil == next.pencil && self.t1 == next.t0 && close).then(|| LocusPath::new(self.pencil.clone(), self.t0, self.z0, next.t1)).flatten()
    }

    /// For the project file: "p;q;t0;re;im;t1", coefficients separated by spaces.
    pub fn to_text(&self) -> String {
        let join = |v: &[i64]| v.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" ");
        format!("{};{};{};{};{};{}", join(&self.pencil.p), join(&self.pencil.q), self.t0, self.z0.0, self.z0.1, self.t1)
    }

    pub fn from_text(s: &str) -> Option<LocusPath> {
        let f: Vec<&str> = s.trim().split(';').collect();
        if f.len() != 6 {
            return None;
        }
        let ints = |t: &str| t.split_whitespace().map(|c| c.parse::<i64>().ok()).collect::<Option<Vec<i64>>>();
        let num = |t: &str| t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let pencil = Pencil { p: ints(f[0])?, q: ints(f[1])? };
        if pencil.q.iter().all(|&c| c == 0) {
            return None;
        }
        LocusPath::new(pencil, num(f[2])?, (num(f[3])?, num(f[4])?), num(f[5])?)
    }
}

/// The nearest point to z of the polyline through `pts`, and its distance.
fn nearest_on(pts: impl Iterator<Item = (f64, f64)>, z: (f64, f64)) -> ((f64, f64), f64) {
    let mut best = ((f64::NAN, f64::NAN), f64::MAX);
    let mut prev: Option<(f64, f64)> = None;
    for p in pts {
        let a = prev.unwrap_or(p);
        let (dx, dy) = (p.0 - a.0, p.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let u = if l2 > 0.0 { (((z.0 - a.0) * dx + (z.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let q = (a.0 + u * dx, a.1 + u * dy);
        let d = cabs((z.0 - q.0, z.1 - q.1));
        if d < best.1 {
            best = (q, d);
        }
        prev = Some(p);
    }
    best
}

impl FoundLine {
    /// The sample nearest z where the line is drawn, and how far it is.
    pub fn nearest_sample(&self, z: (f64, f64)) -> Option<(usize, f64)> {
        self.parts
            .iter()
            .flat_map(|&(s, e)| s..=e)
            .map(|k| (k, cabs((self.drawn[k].0 - z.0, self.drawn[k].1 - z.1))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Which way the line heads at sample k as t rises: (dx, dy), on the plane.
    pub fn heading(&self, k: usize) -> (f64, f64) {
        let (a, b) = (self.points[k.saturating_sub(1)].1, self.points[(k + 1).min(self.points.len() - 1)].1);
        (b.0 - a.0, b.1 - a.1)
    }

    /// A stretch of the line for a video to pan along: from sample k, as t rises (`up`)
    /// or falls, until it has gone `length` (or the curve ends).
    pub fn stretch(&self, k: usize, up: bool, length: f64) -> Option<LocusPath> {
        use std::cell::Cell;
        let (t0, z0) = self.points[k];
        let (went, last) = (Cell::new(0.0), Cell::new(z0));
        let stop = |z: (f64, f64)| {
            let l = last.replace(z);
            went.set(went.get() + cabs((z.0 - l.0, z.1 - l.1)));
            went.get() >= length
        };
        let dir = if up { 1.0 } else { -1.0 };
        let (pts, _) = self.pencil.walk(t0, t0 + dir * 1e6, z0, (length / 2000.0).max(f64::MIN_POSITIVE), &stop);
        let &(t1, _) = pts.last()?;
        (t1 != t0).then(|| LocusPath::new(self.pencil.clone(), t0, z0, t1)).flatten()
    }

    /// The nearest point of the line (where it's drawn) to z, and its distance.
    pub fn nearest(&self, z: (f64, f64)) -> ((f64, f64), f64) {
        self.parts
            .iter()
            .map(|&(a, b)| nearest_on(self.drawn[a..=b].iter().copied(), z))
            .fold(((f64::NAN, f64::NAN), f64::MAX), |x, y| if y.1 < x.1 { y } else { x })
    }
}

/// Of `lines` (found around `a`), the one that passes nearest both `a` and `b` (followed
/// onwards beyond what was found), within `tol_a` of `a` and `tol_b` of `b`: the path
/// along it between the nearest points to them. Nearest rather than strongest: lines of
/// one family often run side by side, a little apart.
pub fn path_between(lines: &[FoundLine], a: (f64, f64), tol_a: f64, b: (f64, f64), tol_b: f64) -> Option<LocusPath> {
    use std::cell::Cell;
    let gap = cabs((b.0 - a.0, b.1 - a.1));
    // (how far off, relative to the tolerances; the path)
    let mut best_path: Option<(f64, LocusPath)> = None;
    for line in lines {
        // the sample nearest a where the line has stars (as drawn); the path starts on the
        // curve there, exactly, at its own t
        let near_a = line.parts.iter().flat_map(|&(s, e)| s..=e);
        let Some(k) = near_a.min_by(|&p, &q| cabs((line.drawn[p].0 - a.0, line.drawn[p].1 - a.1)).total_cmp(&cabs((line.drawn[q].0 - a.0, line.drawn[q].1 - a.1)))) else {
            continue;
        };
        let (ta, za) = line.points[k];
        if cabs((za.0 - a.0, za.1 - a.1)) > tol_a {
            continue;
        }
        let step = (gap.max(tol_b) / 2000.0).max(f64::MIN_POSITIVE);
        for dir in [1.0, -1.0] {
            // follow it until it has come within tol_b of b and is moving away again,
            // or has gone ten times as far as b is
            let (best, went, last) = (Cell::new(f64::MAX), Cell::new(0.0), Cell::new(za));
            let stop = |z: (f64, f64)| {
                let l = last.replace(z);
                went.set(went.get() + cabs((z.0 - l.0, z.1 - l.1)));
                let d = cabs((z.0 - b.0, z.1 - b.1));
                best.set(best.get().min(d));
                (best.get() <= tol_b && d > best.get() + tol_b) || went.get() > 10.0 * gap + 4.0 * tol_b
            };
            let (pts, _) = line.pencil.walk(ta, ta + dir * 1e6, za, step, &stop);
            let Some(&(tb, zb)) = pts.iter().min_by(|p, q| cabs((p.1 .0 - b.0, p.1 .1 - b.1)).total_cmp(&cabs((q.1 .0 - b.0, q.1 .1 - b.1)))) else {
                continue;
            };
            let off = (cabs((za.0 - a.0, za.1 - a.1)) / tol_a).max(cabs((zb.0 - b.0, zb.1 - b.1)) / tol_b);
            if off <= 1.0 && tb != ta && best_path.as_ref().is_none_or(|bp| off < bp.0) {
                if let Some(p) = LocusPath::new(line.pencil.clone(), ta, za, tb) {
                    best_path = Some((off, p));
                }
            }
        }
    }
    best_path.map(|bp| bp.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{render, Coefs, Plan, Region, Render};
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    fn render_square(order: usize, m: i32, c: (f64, f64), hw: f64, w: usize) -> Render {
        let plan = Plan::new(order, &Coefs::ints(m), false).unwrap();
        render(&plan, &Region::square(c.0, c.1, hw, w), 4, &AtomicBool::new(false), &AtomicUsize::new(0)).unwrap()
    }

    fn lines_of(r: &Render) -> Vec<FoundLine> {
        let px = (r.re_axis[r.width - 1] - r.re_axis[0]) / (r.width - 1) as f64;
        let view = (r.re_axis[0], r.re_axis[r.width - 1], r.im_axis[r.height - 1], r.im_axis[0]);
        find_lines(&stars_of(r), view, px, 0.75, 3.0, 8, 20)
    }

    /// Whether q is a multiple of d.
    fn divides(q: &[i64], d: &[i64]) -> bool {
        let mut r: Vec<f64> = q.iter().map(|&c| c as f64).collect();
        let n = d.len() - 1;
        while r.len() > n {
            let lead = r[r.len() - 1] / d[n] as f64;
            let k = r.len() - 1 - n;
            for (i, &c) in d.iter().enumerate() {
                r[k + i] -= lead * c as f64;
            }
            r.pop();
        }
        r.iter().all(|c| c.abs() < 1e-6)
    }

    /// A strand's stars drift slowly off any one curve (it's a bundle of nearly identical
    /// ones); the lines follow the drift, so most come out whole rather than in pieces.
    /// The view is near the user's "lines not following" flower, at auto's density.
    #[test]
    fn lines_follow_their_drifting_stars() {
        let r = render_square(4, 165, (0.29178005274343305, 0.575819141309446), 3.2e-5, 384);
        let lines = lines_of(&r);
        assert!(lines.len() >= 10, "{}", lines.len());
        let whole = lines.iter().filter(|l| l.parts.len() == 1).count();
        assert!(whole * 4 >= lines.len() * 3, "{whole} of {} whole", lines.len());
        // drawn beside the curve, by no more than TRACK pixels
        let px = (r.re_axis[1] - r.re_axis[0]).abs();
        for l in &lines {
            for (p, d) in l.points.iter().zip(&l.drawn) {
                assert!(cabs((p.1 .0 - d.0, p.1 .1 - d.1)) <= TRACK * px * 1.001);
            }
        }
    }

    #[test]
    fn text_and_steps() {
        assert_eq!(poly_text(&[5, -7, 12]), "12x² − 7x + 5");
        assert_eq!(poly_text(&[0, -1, 0, 1]), "x³ − x");
        assert_eq!(primitive(&[0, 0, -10, 14, -24, 0]), vec![0, 0, 5, -7, 12]);
        let p = Pencil { p: vec![1, 2, 3], q: vec![0, 1] };
        assert_eq!(p.member(2), vec![1, 4, 3]);
    }

    /// The roots of a palindromic progression stay exactly on the unit circle.
    #[test]
    fn palindromic_locus_is_the_unit_circle() {
        let p = Pencil { p: vec![1, 1, 1, 1, 1], q: vec![1, 0, 0, 0, 1] };
        let z0 = ((std::f64::consts::TAU / 5.0).cos(), (std::f64::consts::TAU / 5.0).sin());
        let pts = p.trace(0.0, 0.4, z0, 1e-3).unwrap();
        assert!(pts.len() > 10);
        for (_, z) in pts {
            assert!((cabs(z) - 1.0).abs() < 1e-12, "{z:?}");
        }
    }

    /// Around the user's "lines not following" flower, a root of 12x² − 7x + 5, the
    /// strongest lines are its field lines: their steps are multiples of the quadratic,
    /// with several times as many stars on them as chance would put there.
    #[test]
    fn finds_a_flowers_field_lines() {
        let beta = (7.0 / 24.0, (5.0f64 / 12.0 - 49.0 / 576.0).sqrt());
        let r = render_square(4, 40, beta, 5e-4, 200);
        let lines = lines_of(&r);
        assert!(lines.len() >= 3, "{}", lines.len());
        let f = [5, -7, 12];
        let on_flower = lines.iter().filter(|l| divides(&l.pencil.q, &f)).count();
        assert!(on_flower * 2 > lines.len(), "{on_flower} of {}", lines.len());
        for l in &lines {
            assert!(l.excess >= 3.0 && !l.parts.is_empty());
            // the points are on the locus
            for &(t, z) in l.points.iter().step_by(97) {
                let (v, d) = eval(&l.pencil.at(t), z);
                assert!(cabs(v) <= 1e-9 * cabs(d) * 5e-4, "{t} {z:?}");
            }
        }
    }

    /// The unit circle is a line of stars, found from the stars alone.
    #[test]
    fn finds_the_unit_circle() {
        let r = render_square(4, 10, (2.0f64.cos(), 2.0f64.sin()), 0.005, 160);
        let lines = lines_of(&r);
        let circle = lines.iter().find(|l| l.pencil.q.iter().eq(l.pencil.q.iter().rev()));
        let c = circle.unwrap_or_else(|| panic!("{:?}", lines.iter().map(|l| poly_text(&l.pencil.q)).collect::<Vec<_>>()));
        for &(_, z) in &c.points {
            assert!((cabs(z) - 1.0).abs() < 1e-12);
        }
    }

    /// A path between two points of a found line follows its locus exactly, ends at the
    /// nearest points to them, and survives the project file.
    #[test]
    fn paths_follow_a_line() {
        let beta = (7.0 / 24.0, (5.0f64 / 12.0 - 49.0 / 576.0).sqrt());
        let r = render_square(4, 40, beta, 5e-4, 200);
        let lines = lines_of(&r);
        let l = &lines[0];
        let (s, e) = l.parts[0];
        let (a, b) = (l.points[s + (e - s) / 5].1, l.points[e - (e - s) / 5].1);
        let tol = 2e-5;
        let path = path_between(&lines, (a.0 + 3e-6, a.1), tol, (b.0, b.1 - 3e-6), tol).expect("no path");
        assert!(cabs((path.start().0 - a.0, path.start().1 - a.1)) < tol);
        assert!(cabs((path.end().0 - b.0, path.end().1 - b.1)) < tol);
        assert!(path.length() >= cabs((b.0 - a.0, b.1 - a.1)) * 0.999);
        for k in 0..=20 {
            let z = path.point_at(k as f64 / 20.0);
            // on the curve; the table's straight steps cut its corners by a little
            let (_, d) = nearest_on(path.table.iter().map(|e| e.2), z);
            assert!(d < 1e-6 * path.length(), "{k}: {d}");
        }
        assert_eq!(path.point_at(0.0), path.start());
        assert_eq!(path.point_at(1.0), path.end());
        let back = LocusPath::from_text(&path.to_text()).unwrap();
        assert_eq!(back, path);
        assert_eq!(back.point_at(0.37), path.point_at(0.37));
        // nothing near a line: no path
        assert_eq!(path_between(&lines, (beta.0 + 4e-4, beta.1 + 4e-4), 1e-9, b, 1e-9), None);
        // a stretch for a pan video (right-click on a line): from the sample, either way,
        // as long as asked, on the curve
        let k = s + (e - s) / 2;
        for up in [true, false] {
            let st = l.stretch(k, up, 3e-4).expect("a stretch");
            assert!(cabs((st.start().0 - l.points[k].1 .0, st.start().1 - l.points[k].1 .1)) < 1e-15);
            assert!((st.length() - 3e-4).abs() < 1e-6, "{}", st.length());
            let (h, d) = (l.heading(k), (st.point_at(0.01).0 - st.start().0, st.point_at(0.01).1 - st.start().1));
            assert_eq!(h.0 * d.0 + h.1 * d.1 > 0.0, up, "heads the way asked");
        }
    }
}
