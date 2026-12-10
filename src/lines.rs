//! The lines of stars: planes of polynomials.
//!
//! Take two polynomials p and q. Every real combination a·p + b·q has its roots on one
//! curve, the *root locus* {z : p(z)/q(z) is real}, and so does every integer one: each
//! integer polynomial in the plane spanned by p and q puts a star on the curve. The
//! smaller its coefficients, the brighter the star, so the curve shows as a line of
//! stars when the plane holds many small polynomials. Along the line the stars come in
//! the order of the fractions b/a (as the rationals do on the real line, wrapped round),
//! and the step from one star to the next changes at every bright one; zooming in shows
//! ever more of them between.
//!
//! Around a flower (a quadratic number β, a root of a quadratic f) the stars are about
//! β − λ/μ, where μ = f'(β)·s(β) runs over a lattice as p = f·s + r. A row of that
//! lattice is a progression p, p + f·s_v, p + 2f·s_v, ...: a plane, whose curve is a
//! circle through β, tangent there to a direction set by the row. Each family of rows
//! gives circles all touching at β, like the field lines of a magnet. Palindromic planes
//! put their stars on the unit circle (p/q is real there when both read the same
//! backwards).
//!
//! Rather than predict which planes show, `find_lines` finds them among the stars of a
//! render (`stars_of`): the planes that many pairs of neighbouring stars span, each
//! traced right across the view (by the angle θ of cos θ·p + sin θ·q, which passes
//! through every star of the plane), kept if far more stars lie on it than would by
//! chance. `FoundLine::stretch` gives a stretch of one for a video to follow
//! (`LocusPath`).

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

// ---------------------------------------------------------------- complex arithmetic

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

// ---------------------------------------------------------------- polynomials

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

// ---------------------------------------------------------------- planes

/// A plane of polynomials: all the real combinations a·p + b·q of two of them. Every
/// member's roots lie on one curve, {z : p(z)/q(z) is real}, whichever two members span
/// it, so a plane is a line of stars, and the stars on it are the integer polynomials in
/// it. Kept as its Plücker coordinates (the 2×2 minors p_i·q_j − p_j·q_i, i < j, with no
/// common factor and the first nonzero one positive), which are the same for any two
/// members that span it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Plane {
    n: usize,
    w: Vec<i128>,
}

impl Plane {
    /// The plane through p and q (None if one is a multiple of the other).
    pub fn of(p: &[i64], q: &[i64]) -> Option<Plane> {
        let n = p.len().max(q.len());
        let (g, h) = (|k: usize| *p.get(k).unwrap_or(&0) as i128, |k: usize| *q.get(k).unwrap_or(&0) as i128);
        let mut w = Vec::with_capacity(n * n.saturating_sub(1) / 2);
        for i in 0..n {
            for j in i + 1..n {
                w.push(g(i) * h(j) - g(j) * h(i));
            }
        }
        let gc = w.iter().fold(0i128, |a, &b| {
            let (mut a, mut b) = (a.abs(), b.abs());
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        });
        if gc == 0 {
            return None;
        }
        let s = if w.iter().find(|&&x| x != 0).is_some_and(|&x| x < 0) { -gc } else { gc };
        w.iter_mut().for_each(|x| *x /= s);
        Some(Plane { n, w })
    }

    /// Whether r is in the plane: every 3×3 minor of (p, q, r) is 0.
    pub fn has(&self, r: &[i64]) -> bool {
        if r.len() > self.n && r[self.n..].iter().any(|&c| c != 0) {
            return false;
        }
        let idx = |i: usize, j: usize| i * (2 * self.n - i - 1) / 2 + (j - i - 1);
        let c = |k: usize| *r.get(k).unwrap_or(&0) as i128;
        for i in 0..self.n {
            for j in i + 1..self.n {
                for k in j + 1..self.n {
                    if self.w[idx(i, j)] * c(k) - self.w[idx(i, k)] * c(j) + self.w[idx(j, k)] * c(i) != 0 {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// Two polynomials spanning a plane, as the curve's stars are its integer members. As θ
/// runs over the real numbers, the roots of cos θ·p + sin θ·q move along the curve (the
/// root locus, where p(z)/q(z) is real), passing through the root of every member: of
/// a·p + b·q where tan θ = b/a. After θ has gone round by π the polynomial is the same
/// again (times −1), so the curve closes up.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pencil {
    pub p: Vec<i64>,
    pub q: Vec<i64>,
}

impl Pencil {
    /// The coefficients of cos θ·p + sin θ·q.
    pub fn at(&self, a: f64) -> Vec<f64> {
        self.mix(a.cos(), a.sin())
    }

    fn mix(&self, c: f64, s: f64) -> Vec<f64> {
        let n = self.p.len().max(self.q.len());
        (0..n).map(|k| c * *self.p.get(k).unwrap_or(&0) as f64 + s * *self.q.get(k).unwrap_or(&0) as f64).collect()
    }

    /// The member p + j·q.
    pub fn member(&self, j: i64) -> Vec<i64> {
        let n = self.p.len().max(self.q.len());
        (0..n).map(|k| self.p.get(k).unwrap_or(&0) + j * self.q.get(k).unwrap_or(&0)).collect()
    }

    /// The root of cos θ·p + sin θ·q near `z`.
    pub fn root(&self, a: f64, z: (f64, f64)) -> Option<(f64, f64)> {
        newton(&self.at(a), z)
    }

    /// Which way the root at z (when the angle is θ) moves as θ rises: dz/dθ.
    pub fn tangent(&self, a: f64, z: (f64, f64)) -> (f64, f64) {
        let (_, d) = eval(&self.at(a), z);
        let (g, _) = eval(&self.mix(-a.sin(), a.cos()), z);
        cdiv((-g.0, -g.1), d)
    }

    /// The angle θ at which cos θ·p + sin θ·q is a multiple of r (r in the plane).
    pub fn angle_of(&self, r: &[i64]) -> f64 {
        let g = |v: &[i64], k: usize| *v.get(k).unwrap_or(&0) as i128;
        let n = self.p.len().max(self.q.len()).max(r.len());
        let (mut best, mut ij) = (0i128, (0, 1));
        for i in 0..n {
            for j in i + 1..n {
                let w = g(&self.p, i) * g(&self.q, j) - g(&self.p, j) * g(&self.q, i);
                if w.abs() > best.abs() {
                    (best, ij) = (w, (i, j));
                }
            }
        }
        let (i, j) = ij;
        let a = (g(r, i) * g(&self.q, j) - g(r, j) * g(&self.q, i)) as f64;
        let b = (g(&self.p, i) * g(r, j) - g(&self.p, j) * g(r, i)) as f64;
        b.atan2(a)
    }

    /// The plane the two span.
    pub fn plane(&self) -> Option<Plane> {
        Plane::of(&self.p, &self.q)
    }

    /// The two smallest polynomials (by the sum of squares of the coefficients) of the
    /// lattice that u and v span: the same plane, described by its simplest members.
    pub fn reduced(u: &[i64], v: &[i64]) -> Pencil {
        let n = u.len().max(v.len());
        let mut a: Vec<i128> = (0..n).map(|k| *u.get(k).unwrap_or(&0) as i128).collect();
        let mut b: Vec<i128> = (0..n).map(|k| *v.get(k).unwrap_or(&0) as i128).collect();
        let dot = |x: &[i128], y: &[i128]| x.iter().zip(y).map(|(p, q)| p * q).sum::<i128>();
        for _ in 0..200 {
            if dot(&a, &a) > dot(&b, &b) {
                std::mem::swap(&mut a, &mut b);
            }
            let aa = dot(&a, &a);
            if aa == 0 {
                break;
            }
            let m = (2 * dot(&a, &b) + aa).div_euclid(2 * aa);
            if m == 0 {
                break;
            }
            b.iter_mut().zip(&a).for_each(|(y, x)| *y -= m * x);
        }
        let back = |x: &[i128]| -> Vec<i64> {
            let mut v: Vec<i64> = x.iter().map(|&c| c as i64).collect();
            while v.len() > 1 && *v.last().unwrap() == 0 {
                v.pop();
            }
            normal(&v)
        };
        Pencil { p: back(&a), q: back(&b) }
    }

    /// For the status line: "a·(p) + b·(q)".
    pub fn text(&self) -> String {
        format!("a·({}) + b·({})", poly_text(&self.p), poly_text(&self.q))
    }

    /// Follows the root that is at `z0` when θ = a0 until θ = a1: (θ, z) samples, at
    /// most `step` apart in z. None if the root can't be followed (it meets another).
    pub fn trace(&self, a0: f64, a1: f64, z0: (f64, f64), step: f64) -> Option<Vec<(f64, (f64, f64))>> {
        let (pts, whole) = self.walk(a0, a1, z0, step, &mut |_, _| false);
        whole.then_some(pts)
    }

    /// Like `trace`, but stops (keeping what it has) where `stop(θ, z)` is true, or where
    /// the root can't be followed. Returns the samples and whether it reached a1.
    pub fn walk(&self, a0: f64, a1: f64, z0: (f64, f64), step: f64, stop: &mut dyn FnMut(f64, (f64, f64)) -> bool) -> (Vec<(f64, (f64, f64))>, bool) {
        let Some(mut z) = self.root(a0, z0) else { return (Vec::new(), false) };
        let mut a = a0;
        let mut out = vec![(a, z)];
        let dir = if a1 >= a0 { 1.0 } else { -1.0 };
        let mut h = (a1 - a0).abs().min(0.05) * dir;
        let mut guard = 0;
        while (a1 - a) * dir > 0.0 {
            guard += 1;
            if guard > 400_000 || stop(a, z) {
                return (out, false);
            }
            let an = if (a + h - a1) * dir > 0.0 { a1 } else { a + h };
            // predict along the tangent, then correct
            let dz = self.tangent(a, z);
            let pred = (z.0 + dz.0 * (an - a), z.1 + dz.1 * (an - a));
            let ok = newton(&self.at(an), pred).filter(|&zn| {
                let moved = cabs((zn.0 - z.0, zn.1 - z.1));
                let fix = cabs((zn.0 - pred.0, zn.1 - pred.1));
                moved <= step && fix <= 0.2 * moved + 64.0 * f64::EPSILON * cabs(zn).max(1e-300)
            });
            match ok {
                Some(zn) => {
                    (a, z) = (an, zn);
                    out.push((a, z));
                    h = (h * 1.5).clamp(-0.25, 0.25);
                }
                None => {
                    h = (an - a) / 2.0;
                    if h.abs() < 1e-15 * (1.0 + a.abs()) {
                        return (out, false);
                    }
                }
            }
        }
        (out, true)
    }
}

// ---------------------------------------------------------------- finding the lines

/// A line of stars found in a render: the curve of `pencil`'s plane through the view,
/// sampled at `points` (θ, z), with `stars` stars of the render lying on it, `excess`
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
    /// for a predicted line (see `crate::mirrors`), its equation, and how simple it is
    /// (the smaller the simpler); None and 0 for a line found in a render
    pub label: Option<String>,
    pub height: i64,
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
/// A curve that leaves the view and comes back in is traced again from a star there, up
/// to this many pieces in all.
const PIECES: usize = 6;
/// The planes tried: those that at least MIN_PAIRED stars span with a near neighbour,
/// at most CANDIDATES of them.
const MIN_PAIRED: usize = 4;
const CANDIDATES: usize = 400;

/// Traces the curve of `pencil` through the view (x0..x1, y0..y1, pixel size `px`) from
/// seeds (θ, z) on it: from the first both ways until it leaves the view (or comes back
/// round to the seed: a closed curve), then again from any seed the pieces so far missed
/// (the curve came back into the view there), up to PIECES pieces. Returns the samples
/// (θ, z), at most half a pixel apart, and the pieces as (first, seed, last) indices.
fn trace_pieces(pencil: &Pencil, seeds: impl Iterator<Item = (f64, (f64, f64))>, view: (f64, f64, f64, f64), px: f64) -> (Vec<(f64, (f64, f64))>, Vec<(usize, usize, usize)>) {
    use std::collections::HashSet;
    let (x0, x1, y0, y1) = view;
    let cell = 2.0 * BESIDE * px;
    let key = |z: (f64, f64)| (((z.0 - x0) / cell).floor() as i64, ((z.1 - y0) / cell).floor() as i64);
    let margin = 0.02 * (x1 - x0).max(y1 - y0);
    let outside = move |z: (f64, f64)| z.0 < x0 - margin || z.0 > x1 + margin || z.1 < y0 - margin || z.1 > y1 + margin;
    let step = px / 2.0;
    let span = 2.0 * std::f64::consts::PI * pencil.p.len().max(pencil.q.len()).max(2) as f64;
    let mut pts: Vec<(f64, (f64, f64))> = Vec::new();
    let mut pieces: Vec<(usize, usize, usize)> = Vec::new();
    let mut covered: HashSet<(i64, i64)> = HashSet::new();
    for (am, zm) in seeds {
        if pieces.len() >= PIECES {
            break;
        }
        let (cx, cy) = key(zm);
        if (-1..=1).any(|dx| (-1..=1).any(|dy| covered.contains(&(cx + dx, cy + dy)))) {
            continue;
        }
        let Some(zs) = pencil.root(am, zm) else { continue };
        let (mut went, mut last, mut closed) = (0.0, zs, false);
        let mut ahead = |_: f64, z: (f64, f64)| {
            went += cabs((z.0 - last.0, z.1 - last.1));
            last = z;
            if went > 8.0 * step && cabs((z.0 - zs.0, z.1 - zs.1)) <= step {
                closed = true;
            }
            closed || outside(z)
        };
        let (fwd, _) = pencil.walk(am, am + span, zs, step, &mut ahead);
        let mut back = if closed { vec![(am, zs)] } else { pencil.walk(am, am - span, zs, step, &mut |_, z| outside(z)).0 };
        if fwd.is_empty() || back.is_empty() {
            continue;
        }
        back.reverse();
        let first = pts.len();
        let seed = first + back.len() - 1;
        pts.extend(back);
        pts.extend(fwd.into_iter().skip(1));
        if pts.len() - first < 2 {
            pts.truncate(first);
            continue;
        }
        for &(_, z) in &pts[first..] {
            covered.insert(key(z));
        }
        pieces.push((first, seed, pts.len() - 1));
    }
    (pts, pieces)
}

/// The curve of `pencil` through the view (x0..x1, y0..y1, pixel size `px`), traced from
/// points on it, as a line drawn wherever it is in the view (with no stars counted).
/// None if it can't be traced from any of them.
pub fn traced(pencil: Pencil, points: &[(f64, f64)], view: (f64, f64, f64, f64), px: f64) -> Option<FoundLine> {
    let (pf, qf): (Vec<f64>, Vec<f64>) = (pencil.p.iter().map(|&c| c as f64).collect(), pencil.q.iter().map(|&c| c as f64).collect());
    // on the curve p/q is real, and cos θ·p + sin θ·q = 0 where tan θ = −p/q
    let seeds = points.iter().map(|&z| {
        let r = cdiv(eval(&pf, z).0, eval(&qf, z).0);
        ((-r.0).atan(), z)
    });
    let (pts, pieces) = trace_pieces(&pencil, seeds, view, px);
    if pieces.is_empty() {
        return None;
    }
    let drawn = pts.iter().map(|p| p.1).collect();
    let parts = pieces.iter().map(|&(a, _, b)| (a, b)).collect();
    Some(FoundLine { pencil, points: pts, drawn, stars: 0, excess: 0.0, parts, label: None, height: 0 })
}

/// The lines of stars in a render's `stars` (see `stars_of`): the curves of the planes
/// with the most stars, traced right across the view (x0..x1, y0..y1, pixel size `px`).
/// Each counts the stars within `near` pixels of it, and is kept if that's at least
/// `min_excess` times as many as lie as close by chance (judged from the stars 3–6 px
/// either side). Then the lines with the most stars, each star counted for one line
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
    let planes = find_planes(stars, MIN_PAIRED, CANDIDATES);
    // stars on a grid of cells as wide as the band beside the line
    let cell = 2.0 * BESIDE * px;
    let key = |z: (f64, f64)| (((z.0 - x0) / cell).floor() as i64, ((z.1 - y0) / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (_, z)) in stars.iter().enumerate() {
        grid.entry(key(*z)).or_default().push(i);
    }
    let size = ((x1 - x0).max(y1 - y0) / px).max(1.0);
    let mut cands: Vec<(FoundLine, Vec<usize>)> = Vec::new();
    for (pencil, members) in planes {
        // the curve, from the plane's stars
        let seeds = members.iter().map(|&m| (pencil.angle_of(&stars[m].0), stars[m].1));
        let (pts, pieces) = trace_pieces(&pencil, seeds, view, px);
        if pieces.is_empty() {
            continue;
        }
        // distance along the curve (in pixels) at each sample; the pieces far apart
        let mut along = Vec::with_capacity(pts.len());
        for &(first, _, last) in &pieces {
            let mut s = along.last().map_or(0.0, |&v: &f64| v + 1e9);
            for k in first..=last {
                if k > first {
                    s += cabs((pts[k].1 .0 - pts[k - 1].1 .0, pts[k].1 .1 - pts[k - 1].1 .1)) / px;
                }
                along.push(s);
            }
        }
        // each nearby star: how far along the curve, and how far to its left (pixels)
        let reach = TRACK + 2.0 * BESIDE;
        let mut near_stars: HashMap<usize, (f64, f64)> = HashMap::new();
        for &(first, _, last) in &pieces {
            for k in first..last {
                let (a, b) = (pts[k].1, pts[k + 1].1);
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
        }
        // Follow the strand out from each piece's seed star: its stars drift slowly off
        // the curve (it's a bundle of nearly identical curves), so the line shifts
        // sideways to follow each next star within `near` of where it has got to.
        let mut ordered: Vec<(f64, f64, usize)> = near_stars.iter().map(|(&i, &(a, o))| (a, o, i)).collect();
        ordered.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.2.cmp(&q.2)));
        let mut on = Vec::new();
        let mut knots = Vec::new();
        for &(first, seed, last) in &pieces {
            let (lo, hi) = (ordered.partition_point(|e| e.0 < along[first]), ordered.partition_point(|e| e.0 <= along[last]));
            let start = ordered.partition_point(|e| e.0 < along[seed]).clamp(lo, hi);
            knots.push((along[seed], 0.0));
            for dir in [1i32, -1] {
                let mut o: f64 = 0.0;
                let range: Box<dyn Iterator<Item = &(f64, f64, usize)>> =
                    if dir > 0 { Box::new(ordered[start..hi].iter()) } else { Box::new(ordered[lo..start].iter().rev()) };
                for &(a, off, i) in range {
                    let r = off - o;
                    if r.abs() <= near {
                        on.push(i);
                        o = (o + 0.5 * r).clamp(-TRACK, TRACK);
                        knots.push((a, o));
                    }
                }
            }
        }
        knots.sort_by(|p, q| p.0.total_cmp(&q.0));
        // the offset at any distance along: straight between the stars that set it
        let offset_at = |a: f64| -> f64 {
            let k = knots.partition_point(|e| e.0 < a);
            match (k.checked_sub(1).map(|j| knots[j]), knots.get(k)) {
                (Some(p), Some(q)) if q.0 > p.0 && q.0 - p.0 < 1e8 => p.1 + (q.1 - p.1) * (a - p.0) / (q.0 - p.0),
                (Some(p), Some(q)) => if a - p.0 <= q.0 - a { p.1 } else { q.1 },
                (Some(p), None) => p.1,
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
        // where to draw it: the curve, shifted sideways (to its left) by the offset
        let drawn: Vec<(f64, f64)> = pts
            .iter()
            .enumerate()
            .map(|(k, &(a, z))| {
                let (sx, sy) = pencil.tangent(a, z);
                let l = sx.hypot(sy);
                if !(l > 0.0 && l.is_finite()) {
                    return z;
                }
                let o = offset_at(along[k]) * px;
                (z.0 - sy / l * o, z.1 + sx / l * o)
            })
            .collect();
        // The stretches worth drawing: from star to star along the curve, bridging gaps
        // up to a few times the line's own typical spacing (some lines' stars are tens of
        // pixels apart), but not the far wider gap across a flower's empty middle.
        let mut marks: Vec<f64> = on.iter().map(|i| near_stars[i].0).collect();
        marks.sort_by(f64::total_cmp);
        let mut spacings: Vec<f64> = marks.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.0 && *d < 1e8).collect();
        spacings.sort_by(f64::total_cmp);
        let typical = spacings.get(spacings.len() / 2).copied().unwrap_or(GAP);
        let gap = (GAP_TIMES * typical).clamp(GAP, size / 4.0);
        let pad = gap.min(GAP); // drawn a little past the end stars
        let mut parts: Vec<(usize, usize)> = Vec::new();
        let mut last = f64::MIN;
        for m in marks {
            // within the piece the star is on
            let &(first, _, end) = pieces.iter().find(|p| along[p.2] >= m).unwrap_or(&pieces[pieces.len() - 1]);
            let index_at = |a: f64| (first + along[first..=end].partition_point(|&v| v < a)).min(end);
            let (lo, hi) = (index_at(m - pad), index_at(m + pad));
            match parts.last_mut() {
                Some(p) if m - last <= gap && p.0 >= first => p.1 = p.1.max(hi),
                _ => parts.push((lo, hi)),
            }
            last = m;
        }
        let n = on.len();
        cands.push((FoundLine { pencil, points: pts, drawn, stars: n, excess, parts, label: None, height: 0 }, on));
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

/// The planes among `stars` that many pairs of near neighbours span (all the stars of a
/// line lie in its plane, so each star and the next along the line span it, however the
/// step between them changes): those with at least `min` stars from such pairs, the most
/// first, at most `limit`. Each as two of its simplest members, with its stars from the
/// pairs.
pub fn find_planes(stars: &[(Vec<i64>, (f64, f64))], min: usize, limit: usize) -> Vec<(Pencil, Vec<usize>)> {
    use std::collections::HashMap;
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
    let mut planes: HashMap<Plane, Vec<usize>> = HashMap::new();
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
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for &(_, j) in near.iter().take(8) {
            if j < i {
                continue; // each pair once
            }
            if let Some(pl) = Plane::of(&stars[i].0, &stars[j].0) {
                planes.entry(pl).or_default().extend([i, j]);
            }
        }
    }
    let mut out: Vec<Vec<usize>> = planes
        .into_values()
        .filter_map(|mut v| {
            v.sort_unstable();
            v.dedup();
            (v.len() >= min).then_some(v)
        })
        .collect();
    out.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    out.truncate(limit);
    out.into_iter()
        .filter_map(|v| {
            let u = &stars[v[0]].0;
            let w = v[1..].iter().map(|&j| &stars[j].0).find(|w| Plane::of(u, w).is_some())?;
            Some((Pencil::reduced(u, w), v))
        })
        .collect()
}

// ---------------------------------------------------------------- following a line

/// A stretch of a line of stars for a video to follow: the root of cos θ·p + sin θ·q
/// (`pencil`) that is at `z0` when θ = a0, followed until θ = a1.
#[derive(Clone, Debug)]
pub struct LocusPath {
    pub pencil: Pencil,
    pub a0: f64,
    pub z0: (f64, f64),
    pub a1: f64,
    /// (length so far, θ, z) along the way
    table: Vec<(f64, f64, (f64, f64))>,
}

impl PartialEq for LocusPath {
    fn eq(&self, o: &LocusPath) -> bool {
        (&self.pencil, self.a0, self.z0, self.a1) == (&o.pencil, o.a0, o.z0, o.a1)
    }
}

impl LocusPath {
    /// None if the root can't be followed from a0 to a1.
    pub fn new(pencil: Pencil, a0: f64, z0: (f64, f64), a1: f64) -> Option<LocusPath> {
        let rough = pencil.trace(a0, a1, z0, f64::INFINITY)?;
        let len: f64 = rough.windows(2).map(|w| cabs((w[1].1 .0 - w[0].1 .0, w[1].1 .1 - w[0].1 .1))).sum();
        let pts = pencil.trace(a0, a1, z0, (len / 2000.0).max(f64::MIN_POSITIVE))?;
        let mut s = 0.0;
        let mut table = Vec::with_capacity(pts.len());
        for (k, &(a, z)) in pts.iter().enumerate() {
            if k > 0 {
                let p = pts[k - 1].1;
                s += cabs((z.0 - p.0, z.1 - p.1));
            }
            table.push((s, a, z));
        }
        Some(LocusPath { pencil, a0, z0, a1, table })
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

    /// The point a fraction `frac` of the length along: exactly on the line (Newton at
    /// the θ found from the table), and exactly the ends at 0 and 1.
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

    /// θ and the point a fraction `frac` of the length along.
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
        Some((LocusPath::new(self.pencil.clone(), self.a0, self.z0, t)?, LocusPath::new(self.pencil.clone(), t, z, self.a1)?))
    }

    /// The same stretch the other way.
    pub fn reversed(&self) -> Option<LocusPath> {
        LocusPath::new(self.pencil.clone(), self.a1, self.end(), self.a0)
    }

    /// This stretch followed by `next`, if that carries on along the same curve.
    pub fn join(&self, next: &LocusPath) -> Option<LocusPath> {
        let e = self.end();
        // (allowing for rounding: the two ends are the same root, found twice)
        let close = cabs((next.start().0 - e.0, next.start().1 - e.1)) <= 1e-9 * self.length() + 1e-13 * cabs(e);
        (self.pencil == next.pencil && self.a1 == next.a0 && close).then(|| LocusPath::new(self.pencil.clone(), self.a0, self.z0, next.a1)).flatten()
    }

    /// The same path, lengthened or shortened at its end to `length` along the line (or
    /// as far as it can be followed). None if it can't be followed at all.
    pub fn with_length(&self, length: f64) -> Option<LocusPath> {
        along(&self.pencil, self.a0, self.z0, self.up(), length)
    }

    /// Whether it goes the way θ rises.
    pub fn up(&self) -> bool {
        self.a1 >= self.a0
    }

    /// The line carried on from where this path ends, the same way, for `length`.
    pub fn continued(&self, length: f64) -> Option<LocusPath> {
        along(&self.pencil, self.a1, self.end(), self.up(), length)
    }

    /// Whether `next` carries on from this path: the same curve, from where it ends.
    pub fn carries_on(&self, next: &LocusPath, tol: f64) -> bool {
        let e = self.end();
        self.pencil == next.pencil && self.a1 == next.a0 && cabs((next.start().0 - e.0, next.start().1 - e.1)) <= tol
    }

    /// For the project file: "p;q;θ0;re;im;θ1;angle", coefficients separated by spaces.
    pub fn to_text(&self) -> String {
        let join = |v: &[i64]| v.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" ");
        format!("{};{};{};{};{};{};angle", join(&self.pencil.p), join(&self.pencil.q), self.a0, self.z0.0, self.z0.1, self.a1)
    }

    /// Reads `to_text`, or version 0.4.0's "p;q;t0;re;im;t1", which followed the roots
    /// of p + t·q (the same as θ = arctan t).
    pub fn from_text(s: &str) -> Option<LocusPath> {
        let f: Vec<&str> = s.trim().split(';').collect();
        let old = match (f.len(), f.get(6)) {
            (6, _) => true,
            (7, Some(&"angle")) => false,
            _ => return None,
        };
        let ints = |t: &str| t.split_whitespace().map(|c| c.parse::<i64>().ok()).collect::<Option<Vec<i64>>>();
        let num = |t: &str| t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let pencil = Pencil { p: ints(f[0])?, q: ints(f[1])? };
        if pencil.q.iter().all(|&c| c == 0) {
            return None;
        }
        let (mut a0, mut a1) = (num(f[2])?, num(f[5])?);
        if old {
            (a0, a1) = (a0.atan(), a1.atan());
        }
        LocusPath::new(pencil, a0, (num(f[3])?, num(f[4])?), a1)
    }
}

/// The path from the root at z0 (when θ = a0) as θ rises (`up`) or falls, until it has
/// gone `length` along the line (or as far as it can be followed).
fn along(pencil: &Pencil, a0: f64, z0: (f64, f64), up: bool, length: f64) -> Option<LocusPath> {
    let (mut went, mut last) = (0.0, z0);
    let dir = if up { 1.0 } else { -1.0 };
    let span = 2.0 * std::f64::consts::PI * pencil.p.len().max(2) as f64;
    let mut stop = |_: f64, z: (f64, f64)| {
        went += cabs((z.0 - last.0, z.1 - last.1));
        last = z;
        went >= length
    };
    let (pts, _) = pencil.walk(a0, a0 + dir * span, z0, (length / 2000.0).max(f64::MIN_POSITIVE), &mut stop);
    // the last step went past `length`: back to where it's reached, between its ends
    let mut a1 = pts.last()?.0;
    if pts.len() >= 2 {
        let total: f64 = pts.windows(2).map(|w| cabs((w[1].1 .0 - w[0].1 .0, w[1].1 .1 - w[0].1 .1))).sum();
        let (p, q) = (pts[pts.len() - 2], pts[pts.len() - 1]);
        let last = cabs((q.1 .0 - p.1 .0, q.1 .1 - p.1 .1));
        if total > length && last > 0.0 {
            a1 = p.0 + (q.0 - p.0) * ((last - (total - length)) / last).clamp(0.0, 1.0);
        }
    }
    (a1 != a0).then(|| LocusPath::new(pencil.clone(), a0, z0, a1)).flatten()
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

    /// Which way the line heads at sample k as θ rises: (dx, dy), on the plane.
    pub fn heading(&self, k: usize) -> (f64, f64) {
        let (a, z) = self.points[k];
        self.pencil.tangent(a, z)
    }

    /// A stretch of the line for a video to pan along: from sample k, as θ rises (`up`)
    /// or falls, until it has gone `length` (or the curve ends).
    pub fn stretch(&self, k: usize, up: bool, length: f64) -> Option<LocusPath> {
        let (a0, z0) = self.points[k];
        along(&self.pencil, a0, z0, up, length)
    }

    /// The nearest point of the line (where it's drawn) to z, and its distance.
    pub fn nearest(&self, z: (f64, f64)) -> ((f64, f64), f64) {
        self.parts
            .iter()
            .map(|&(a, b)| nearest_on(self.drawn[a..=b].iter().copied(), z))
            .fold(((f64::NAN, f64::NAN), f64::MAX), |x, y| if y.1 < x.1 { y } else { x })
    }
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

    /// The remainder of q on division by d.
    fn remainder(q: &[i64], d: &[i64]) -> Vec<f64> {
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
        r.resize(n, 0.0);
        r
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

    /// A plane is the same whichever two of its members span it, and holds exactly its
    /// integer combinations; the simplest pair spans it too.
    #[test]
    fn planes() {
        let (p, q) = (vec![3, -1, 4, 1], vec![5, 9, -2, 6]);
        let comb = |a: i64, b: i64| p.iter().zip(&q).map(|(x, y)| a * x + b * y).collect::<Vec<i64>>();
        let pl = Plane::of(&p, &q).unwrap();
        assert_eq!(Plane::of(&comb(2, 7), &comb(-3, 5)), Some(pl.clone()));
        assert!(pl.has(&comb(11, -4)) && pl.has(&p) && !pl.has(&[3, -1, 4, 2]));
        assert_eq!(Plane::of(&p, &comb(-2, 0)), None);
        let r = Pencil::reduced(&comb(13, 21), &comb(8, 13));
        assert_eq!(r.plane(), Some(pl));
        assert_eq!(r.p.iter().map(|c| c * c).sum::<i64>().min(r.q.iter().map(|c| c * c).sum()), 1 + 9 + 16 + 1);
        // the angle of a member, and the root there is its root
        let a = r.angle_of(&comb(2, 3));
        let z = r.root(a, (0.3, 0.9)).unwrap();
        let (v, _) = eval(&comb(2, 3).iter().map(|&c| c as f64).collect::<Vec<_>>(), z);
        assert!(cabs(v) < 1e-9, "{v:?}");
    }

    /// The roots of a palindromic plane stay exactly on the unit circle, and following
    /// one by the angle passes through the root of q (at θ = π/2), where p + t·q would
    /// have stopped.
    #[test]
    fn palindromic_locus_is_the_unit_circle() {
        let p = Pencil { p: vec![1, 1, 1, 1, 1], q: vec![1, 0, 0, 0, 1] };
        let z0 = ((std::f64::consts::TAU / 5.0).cos(), (std::f64::consts::TAU / 5.0).sin());
        let pts = p.trace(0.0, 0.4, z0, 1e-3).unwrap();
        assert!(pts.len() > 10);
        for (_, z) in pts {
            assert!((cabs(z) - 1.0).abs() < 1e-12, "{z:?}");
        }
        let half = std::f64::consts::FRAC_PI_2;
        let (round, _) = p.walk(0.0, 3.0, z0, 1e-2, &mut |_, _| false);
        assert!(round.last().unwrap().0 > half + 0.1, "{:?}", round.last());
        for (_, z) in &round {
            assert!((cabs(*z) - 1.0).abs() < 1e-12, "{z:?}");
        }
        let zq = p.root(half, round.iter().min_by(|a, b| (a.0 - half).abs().total_cmp(&(b.0 - half).abs())).unwrap().1).unwrap();
        let (v, _) = eval(&[1.0, 0.0, 0.0, 0.0, 1.0], zq);
        assert!(cabs(v) < 1e-12, "{zq:?}");
    }

    /// Around the user's "lines not following" flower, a root of 12x² − 7x + 5, the
    /// strongest lines are its field lines: their planes hold a multiple of the quadratic
    /// (a row's step), with several times as many stars on them as chance would put there.
    #[test]
    fn finds_a_flowers_field_lines() {
        let beta = (7.0 / 24.0, (5.0f64 / 12.0 - 49.0 / 576.0).sqrt());
        let r = render_square(4, 40, beta, 5e-4, 200);
        let lines = lines_of(&r);
        assert!(lines.len() >= 3, "{}", lines.len());
        let f = [5, -7, 12];
        // some combination of p and q is a multiple of f: their remainders are parallel
        let holds_f = |l: &FoundLine| {
            let (a, b) = (remainder(&l.pencil.p, &f), remainder(&l.pencil.q, &f));
            (a[0] * b[1] - a[1] * b[0]).abs() < 1e-9
        };
        let on_flower = lines.iter().filter(|l| holds_f(l)).count();
        assert!(on_flower * 2 > lines.len(), "{on_flower} of {}", lines.len());
        for l in &lines {
            assert!(l.excess >= 3.0 && !l.parts.is_empty());
            // the points are on the locus
            for &(a, z) in l.points.iter().step_by(97) {
                let (v, d) = eval(&l.pencil.at(a), z);
                assert!(cabs(v) <= 1e-9 * cabs(d) * 5e-4, "{a} {z:?}");
            }
        }
    }

    /// The unit circle is a line of stars, found from the stars alone.
    #[test]
    fn finds_the_unit_circle() {
        let r = render_square(4, 10, (2.0f64.cos(), 2.0f64.sin()), 0.005, 160);
        let lines = lines_of(&r);
        let pal = |v: &[i64]| v.len() == 5 && v.iter().eq(v.iter().rev());
        let circle = lines.iter().find(|l| pal(&l.pencil.p) && pal(&l.pencil.q));
        let c = circle.unwrap_or_else(|| panic!("{:?}", lines.iter().map(|l| l.pencil.text()).collect::<Vec<_>>()));
        for &(_, z) in &c.points {
            assert!((cabs(z) - 1.0).abs() < 1e-12);
        }
    }

    /// The user's "cricle broken" location: a line (a big circle, nearly straight here)
    /// whose step from star to star changes at each bright star on it is found whole,
    /// through the bright stars, rather than stopping at one.
    #[test]
    fn lines_go_through_bright_stars() {
        let r = render_square(3, 14000, (0.4717805905011801, 0.8672687149980084), 5.93e-8, 300);
        let lines = lines_of(&r);
        let best = &lines[0];
        let px = (r.re_axis[1] - r.re_axis[0]).abs();
        // drawn right across the view, in one piece
        let drawn: f64 = best.parts.iter().map(|&(a, b)| best.drawn[a..=b].windows(2).map(|w| cabs((w[1].0 - w[0].0, w[1].1 - w[0].1))).sum::<f64>()).sum();
        assert!(drawn / px > 250.0, "{} px, {} parts", drawn / px, best.parts.len());
        // and its stars are all in the one plane, with more than one step between them
        let pl = best.pencil.plane().unwrap();
        let stars = stars_of(&r);
        let on: Vec<&Vec<i64>> = stars.iter().filter(|s| pl.has(&s.0)).map(|s| &s.0).collect();
        assert!(on.len() >= 20, "{}", on.len());
    }

    /// A stretch of a found line follows its locus exactly, starts at the sample asked
    /// for, and survives the project file.
    #[test]
    fn paths_follow_a_line() {
        let beta = (7.0 / 24.0, (5.0f64 / 12.0 - 49.0 / 576.0).sqrt());
        let r = render_square(4, 40, beta, 5e-4, 200);
        let lines = lines_of(&r);
        let l = &lines[0];
        let (s, e) = l.parts[0];
        let ka = s + (e - s) / 5;
        let path = l.stretch(ka, true, 2e-4).expect("no path");
        assert!(cabs((path.start().0 - l.points[ka].1 .0, path.start().1 - l.points[ka].1 .1)) < 1e-15);
        assert!((path.length() - 2e-4).abs() < 1e-6, "{}", path.length());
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
        // version 0.4.0's text, along p + t·q: the same stretch
        let old = format!("{};{};0;{};{};0.5", "1 1 1 1 1", "1 0 0 0 1", (1.2566370614359172f64).cos(), (1.2566370614359172f64).sin());
        let o = LocusPath::from_text(&old).unwrap();
        assert!((o.a1 - 0.5f64.atan()).abs() < 1e-15);
        // a stretch for a pan video (right-click on a line): from the sample, either way,
        // as long as asked, on the curve
        let k = s + (e - s) / 2;
        for up in [true, false] {
            let st = l.stretch(k, up, 3e-4).expect("a stretch");
            assert!(cabs((st.start().0 - l.points[k].1 .0, st.start().1 - l.points[k].1 .1)) < 1e-15);
            assert!((st.length() - 3e-4).abs() < 1e-6, "{}", st.length());
            let (h, d) = (l.heading(k), (st.point_at(0.01).0 - st.start().0, st.point_at(0.01).1 - st.start().1));
            assert_eq!(h.0 * d.0 + h.1 * d.1 > 0.0, up, "heads the way asked");
            // and lengthened, from the same start
            let longer = st.with_length(6e-4).unwrap();
            assert_eq!(longer.start(), st.start());
            assert!((longer.length() - 6e-4).abs() < 2e-6, "{}", longer.length());
        }
    }
}
