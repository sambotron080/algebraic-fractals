//! The simple lines that stars gather along, predicted rather than found: the mirrors of
//! the Möbius reflections with whole-number coefficients, and the real axis.
//!
//! For integers a, b, c with a² + bc > 0, g(x) = (ax + b)/(cx − a) is an involution
//! (g(g(x)) = x), and u(x) = x + g(x) = (cx² + b)/(cx − a) is unchanged by it. For any
//! integer polynomial Q of degree m,
//!
//!   p(x) = (cx − a)^m · Q(u(x)) = Σ q_k (cx² + b)^k (cx − a)^(m−k)
//!
//! is an integer polynomial of degree 2m whose roots come in pairs swapped by g. Each
//! real root u₀ of Q gives the pair cx² − c·u₀·x + (b + a·u₀) = 0; when that pair isn't
//! real it's a conjugate pair, so g(x) = x̄: the roots lie exactly on the mirror of the
//! reflection x ↦ g(x̄), the circle
//!
//!   c(x² + y²) − 2a·x − b = 0
//!
//! (centre a/c on the real axis, radius² (a² + bc)/c²; a vertical line when c = 0).
//! Palindromic polynomials (a = 0, b = c = 1) put their roots on the unit circle, for
//! example, and the mirrors through a quadratic number fan out from it, one for each
//! rational slope: the lines of the quadratics.
//!
//! How strong a line is: there are about (M / K^m)^(m+1) such p with coefficients up to
//! M, K ≈ |a| + |b| + |c|, so the simplest mirrors are much the strongest, and the higher
//! the order the more stars they carry.
//!
//! Each mirror is also the curve of a plane of polynomials (see `crate::lines`): of
//! (cx² + b) and (cx − a), whose ratio u(x) is real on it; of (2ax + b)² and 1 for a
//! vertical one; of x and 1 for the real axis. So `mirror_lines` traces them with the
//! same machinery as the lines found in a render, and videos can follow them.

use crate::lines::{traced, FoundLine, Pencil};

/// A simple line. `Circle` is c(x² + y²) − 2a·x − b = 0 (a vertical line when c = 0),
/// kept with gcd(a, b, c) = 1 and c > 0 (or c = 0 and a > 0).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mirror {
    RealAxis,
    Circle { a: i64, b: i64, c: i64 },
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

/// n/d in lowest terms, as text ("1/3", "-2", "0").
fn fraction(n: i64, d: i64) -> String {
    let g = gcd(n, d).max(1);
    let (n, d) = if d < 0 { (-n / g, -d / g) } else { (n / g, d / g) };
    if d == 1 {
        format!("{n}")
    } else {
        format!("{n}/{d}")
    }
}

/// The integer square root of n, if n is a perfect square.
fn exact_sqrt(n: i64) -> Option<i64> {
    if n < 0 {
        return None;
    }
    let r = (n as f64).sqrt().round() as i64;
    (r - 1..=r + 1).find(|&s| s >= 0 && s * s == n)
}

impl Mirror {
    /// The mirror c(x² + y²) − 2a·x − b = 0, normalised, or None if it has no points
    /// (a² + bc ≤ 0) or isn't a line at all (a = c = 0).
    pub fn circle(a: i64, b: i64, c: i64) -> Option<Mirror> {
        if (a == 0 && c == 0) || (a as i128) * (a as i128) + (b as i128) * (c as i128) <= 0 {
            return None;
        }
        let g = gcd(gcd(a, b), c);
        let s = if c < 0 || (c == 0 && a < 0) { -g } else { g };
        Some(Mirror::Circle { a: a / s, b: b / s, c: c / s })
    }

    /// max(|a|, |b|, |c|); 0 for the real axis. The smaller, the stronger the line.
    pub fn height(&self) -> i64 {
        match *self {
            Mirror::RealAxis => 0,
            Mirror::Circle { a, b, c } => a.abs().max(b.abs()).max(c),
        }
    }

    /// Simpler first: by height, then by |a| + |b| + |c|.
    pub fn rank(&self) -> (i64, i64) {
        match *self {
            Mirror::RealAxis => (0, 0),
            Mirror::Circle { a, b, c } => (self.height(), a.abs() + b.abs() + c),
        }
    }

    /// The equation, e.g. "|z| = 1", "|z − 1/3|² = 2/9", "Re z = 1/2".
    pub fn label(&self) -> String {
        match *self {
            Mirror::RealAxis => "the real axis".into(),
            Mirror::Circle { a, b, c: 0 } => format!("Re z = {}", fraction(-b, 2 * a)),
            Mirror::Circle { a, b, c } => {
                let centre = match a.signum() {
                    0 => "|z|".to_string(),
                    1 => format!("|z − {}|", fraction(a, c)),
                    _ => format!("|z + {}|", fraction(-a, c)),
                };
                let n = a * a + b * c; // radius² = n / c²
                match exact_sqrt(n) {
                    Some(s) => format!("{centre} = {}", fraction(s, c)),
                    None => format!("{centre}² = {}", fraction(n, c * c)),
                }
            }
        }
    }

    /// Two polynomials whose ratio is real on the line (see the module notes).
    pub fn pencil(&self) -> Pencil {
        match *self {
            Mirror::RealAxis => Pencil { p: vec![0, 1], q: vec![1] },
            Mirror::Circle { a, b, c: 0 } => Pencil { p: vec![b * b, 4 * a * b, 4 * a * a], q: vec![1] },
            Mirror::Circle { a, b, c } => Pencil { p: vec![b, 0, c], q: vec![-a, c] },
        }
    }

    /// How far (x, y) is from the line.
    pub fn distance(&self, x: f64, y: f64) -> f64 {
        match *self {
            Mirror::RealAxis => y.abs(),
            Mirror::Circle { a, b, c: 0 } => (x + b as f64 / (2.0 * a as f64)).abs(),
            Mirror::Circle { a, b, c } => {
                let (x0, r) = (a as f64 / c as f64, ((a as f64).powi(2) + b as f64 * c as f64).sqrt() / c as f64);
                ((x - x0).hypot(y) - r).abs()
            }
        }
    }

    /// Points along the part of the line that can be inside the rectangle centre (cx, cy),
    /// half-sizes (hx, hy), `n + 1` of them. Empty if the line misses it.
    pub fn points_near(&self, cx: f64, cy: f64, hx: f64, hy: f64, n: usize) -> Vec<(f64, f64)> {
        let diag = hx.hypot(hy);
        if self.distance(cx, cy) > diag {
            return Vec::new();
        }
        let n = n.max(2);
        let straight = |a: (f64, f64), b: (f64, f64)| (0..=n).map(|i| i as f64 / n as f64).map(|t| (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))).collect();
        match *self {
            Mirror::RealAxis => straight((cx - 2.0 * hx, 0.0), (cx + 2.0 * hx, 0.0)),
            Mirror::Circle { a, b, c: 0 } => {
                let x = -(b as f64) / (2.0 * a as f64);
                straight((x, cy - 2.0 * hy), (x, cy + 2.0 * hy))
            }
            Mirror::Circle { a, b, c } => {
                let (x0, r) = (a as f64 / c as f64, ((a as f64).powi(2) + b as f64 * c as f64).sqrt() / c as f64);
                // The nearest point of the circle to the centre is at angle tc; a point at
                // angle tc + φ is 2r·sin(φ/2) ≥ 2rφ/π from it, and the rectangle's points
                // on the circle are within dist + diag of it.
                let tc = cy.atan2(cx - x0);
                let span = (std::f64::consts::PI * (self.distance(cx, cy) + diag) / (2.0 * r) * 1.1).min(std::f64::consts::PI);
                (0..=n)
                    .map(|i| {
                        let t = tc - span + 2.0 * span * i as f64 / n as f64;
                        (x0 + r * t.cos(), r * t.sin())
                    })
                    .collect()
            }
        }
    }
}

/// The simplest mirrors crossing the rectangle centre (cx, cy), half-sizes (hx, hy), of
/// height up to `max_height`: at most `limit` of them, simplest first.
pub fn mirrors_in_view(cx: f64, cy: f64, hx: f64, hy: f64, max_height: i64, limit: usize) -> Vec<Mirror> {
    let mut out = Vec::new();
    if (cy - hy..=cy + hy).contains(&0.0) {
        out.push(Mirror::RealAxis);
    }
    let (x_lo, x_hi, y_lo, y_hi) = (cx - hx, cx + hx, cy - hy, cy + hy);
    let corners = [(x_lo, y_lo), (x_lo, y_hi), (x_hi, y_lo), (x_hi, y_hi)];
    for h in 1..=max_height {
        // every line still to come has height ≥ h
        if out.iter().filter(|l: &&Mirror| l.height() < h).count() >= limit {
            break;
        }
        let pairs = (0..=h).flat_map(|c| [(c, h), (c, -h)]).chain((-(h - 1)..=h - 1).map(|a| (h, a)));
        for (c, a) in pairs {
            if c == 0 && a <= 0 {
                continue;
            }
            let (cf, af) = (c as f64, a as f64);
            let f = |x: f64, y: f64| cf * (x * x + y * y) - 2.0 * af * x;
            // f is convex: its least value on the rectangle is at the clamped vertex of
            // the paraboloid (or at an end, for c = 0), its greatest at a corner
            let lo = if c > 0 { f((af / cf).clamp(x_lo, x_hi), 0.0f64.clamp(y_lo, y_hi)) } else { f(x_lo, 0.0).min(f(x_hi, 0.0)) };
            let hi = corners.iter().map(|&(x, y)| f(x, y)).fold(f64::MIN, f64::max);
            let (lo, hi) = (lo.max(-(max_height as f64)).ceil() as i64, hi.min(max_height as f64).floor() as i64);
            for b in lo..=hi {
                if gcd(gcd(a, b), c) != 1 {
                    continue;
                }
                if let Some(l) = Mirror::circle(a, b, c) {
                    out.push(l);
                }
            }
        }
    }
    out.sort_by_key(|l| l.rank());
    out.dedup();
    out.truncate(limit);
    out
}

/// The simplest mirrors through the view (x0..x1, y0..y1, pixel size `px`), traced
/// across it as lines (labelled with their equations, no stars counted): at most `limit`,
/// of height up to `max_height`, simplest first.
pub fn mirror_lines(view: (f64, f64, f64, f64), px: f64, max_height: i64, limit: usize) -> Vec<FoundLine> {
    let (x0, x1, y0, y1) = view;
    let (cx, cy, hx, hy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
    mirrors_in_view(cx, cy, hx, hy, max_height, limit)
        .into_iter()
        .filter_map(|m| {
            let seeds: Vec<(f64, f64)> = m.points_near(cx, cy, hx, hy, 256).into_iter().filter(|z| (x0..=x1).contains(&z.0) && (y0..=y1).contains(&z.1)).collect();
            let mut line = traced(m.pencil(), &seeds, view, px)?;
            line.label = Some(m.label());
            line.height = m.height();
            Some(line)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIT: Mirror = Mirror::Circle { a: 0, b: 1, c: 1 };
    const AROUND_ONE: Mirror = Mirror::Circle { a: 1, b: 0, c: 1 };

    #[test]
    fn labels() {
        assert_eq!(UNIT.label(), "|z| = 1");
        assert_eq!(AROUND_ONE.label(), "|z − 1| = 1");
        assert_eq!(Mirror::circle(1, -1, 0).unwrap().label(), "Re z = 1/2");
        assert_eq!(Mirror::circle(-2, 2, 0).unwrap(), Mirror::circle(1, -1, 0).unwrap());
        assert_eq!(Mirror::circle(1, 1, 3).unwrap().label(), "|z − 1/3| = 2/3");
        assert_eq!(Mirror::circle(-1, 1, 2).unwrap().label(), "|z + 1/2|² = 3/4");
        assert_eq!(Mirror::circle(0, -1, 1), None); // |z|² = -1
    }

    #[test]
    fn mirrors_around_the_lotus() {
        // around e^(iπ/3) = (1 + i√3)/2: on |z| = 1, |z − 1| = 1 and Re z = 1/2
        let found = mirrors_in_view(0.5, 0.8660254037844386, 0.01, 0.01, 30, 12);
        for l in [UNIT, AROUND_ONE, Mirror::circle(1, -1, 0).unwrap()] {
            assert!(found.contains(&l), "{l:?} not in {found:?}");
        }
        assert!(found.windows(2).all(|w| w[0].rank() <= w[1].rank()));
        for l in &found {
            assert!(l.distance(0.5, 0.8660254037844386) < 0.0142, "{l:?}");
        }
        // deep in: only lines through the tiny view
        let deep = mirrors_in_view(0.26031905551702994, 0.9655226512314566, 4e-8, 4e-8, 60, 12);
        assert_eq!(deep.first(), Some(&UNIT));
        assert!(deep.iter().all(|l| l.distance(0.26031905551702994, 0.9655226512314566) < 6e-8));
    }

    /// Traced as the curve of their plane, the mirrors are exactly where they should be,
    /// right across the view, and a stretch of one (for a pan video) stays on it.
    #[test]
    fn traced_mirrors_lie_on_their_lines() {
        let (c, h) = ((0.5, 0.8660254037844386), 0.01);
        let px = 2.0 * h / 400.0;
        let lines = mirror_lines((c.0 - h, c.0 + h, c.1 - h, c.1 + h), px, 30, 12);
        assert!(lines.len() >= 3);
        for l in &lines {
            let label = l.label.clone().unwrap();
            let m = mirrors_in_view(c.0, c.1, h, h, 30, 12).into_iter().find(|m| m.label() == label).unwrap();
            let pts: Vec<_> = l.parts.iter().flat_map(|&(a, b)| &l.drawn[a..=b]).collect();
            assert!(pts.len() > 100, "{label}: {}", pts.len());
            for z in &pts {
                assert!(m.distance(z.0, z.1) < 1e-12, "{label}: {z:?}");
            }
            // from edge to edge (or a closed curve)
            let span = pts.iter().map(|z| (z.0 - c.0).abs().max((z.1 - c.1).abs())).fold(0.0, f64::max);
            assert!(span > 0.95 * h, "{label}: {span}");
        }
        let unit = lines.iter().find(|l| l.label.as_deref() == Some("|z| = 1")).unwrap();
        let k = unit.points.len() / 2;
        let st = unit.stretch(k, true, 0.004).unwrap();
        for f in 0..=10 {
            let z = st.point_at(f as f64 / 10.0);
            assert!((z.0.hypot(z.1) - 1.0).abs() < 1e-12);
        }
    }
}
