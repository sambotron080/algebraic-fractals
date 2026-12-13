//! Sphere decoding: a search over all the coefficients at once, whose cost depends on
//! the order and on how many polynomials it finds, but not on the max coefficient.
//!
//! Every polynomial c (a vector of n+1 integers) is a point of the lattice spanned by
//!
//! ```text
//!     b_i = ( s_i e_i ,  Re X^i / R ,  Im X^i / R )      in R^(n+3),   s_i = sqrt(w / (n+1)) / M_i
//! ```
//!
//! and |Σ c_i b_i|² = w Σ (c_i / M_i)² / (n+1) + |p(X)|² / R². So every allowed c with
//! |p(X)| <= R lies in the ball of squared radius w + 1. The basis is LLL-reduced, and
//! the lattice points in the ball are listed by Schnorr–Euchner enumeration; each is
//! then checked against the coefficient box and the allowed sets, and evaluated.
//!
//! The p parts of the basis vectors are computed from their integer coefficients in
//! double-double arithmetic, so the lattice is exact to f64 rounding even where
//! |p(X)| is far smaller than its terms. The reduction is done in stages of R (each a
//! million times smaller than the last), so that f64 never has to hold the whole
//! range from 1/R down to s_i in one vector.

use super::{squarefree, Plan, C64};

/// The most terms (order 16).
pub(super) const MAXD: usize = 17;
const MAXM: usize = MAXD + 2;
/// Setup arithmetic (see Sphere::setup) that takes as long as one enumeration node.
const SETUP_PER_NODE: u64 = 8;
/// The ball for |p(X)| <= r is flat (see Sphere::flat) when Im p(X) ranges over the
/// box no more than this many times r.
const FLAT: f64 = 4.0;

// ---------------------------------------------------------------- double-double

#[derive(Clone, Copy, Default)]
struct Dd(f64, f64);

#[inline]
fn two_sum(a: f64, b: f64) -> Dd {
    let s = a + b;
    let bb = s - a;
    Dd(s, (a - (s - bb)) + (b - bb))
}

#[inline]
fn split(a: f64) -> (f64, f64) {
    let c = 134_217_729.0 * a;
    let hi = c - (c - a);
    (hi, a - hi)
}

#[inline]
fn two_prod(a: f64, b: f64) -> Dd {
    let p = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    Dd(p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

impl Dd {
    #[inline]
    fn add(self, o: Dd) -> Dd {
        let s = two_sum(self.0, o.0);
        let e = s.1 + self.1 + o.1;
        let hi = s.0 + e;
        Dd(hi, e - (hi - s.0))
    }
    #[inline]
    fn mul_f(self, f: f64) -> Dd {
        let p = two_prod(self.0, f);
        let e = p.1 + self.1 * f;
        let hi = p.0 + e;
        Dd(hi, e - (hi - p.0))
    }
    fn f(self) -> f64 {
        self.0 + self.1
    }
}

// ---------------------------------------------------------------- the search

pub(super) struct Sphere {
    /// number of terms (the lattice's dimension)
    d: usize,
    /// X^i in double-double, (re, im), and in f64 as the other searches compute it
    pw: [(Dd, Dd); MAXD],
    base: [C64; MAXD],
    /// the box part's scale for each power
    s: [f64; MAXD],
    inv_r: f64,
    /// the basis: integer coefficients u and vectors b (box part, then Re p / R, Im p / R)
    u: [[i64; MAXD]; MAXD],
    b: [[f64; MAXM]; MAXD],
    /// Gram–Schmidt: orthogonal vectors, coefficients and squared lengths
    bs: [[f64; MAXM]; MAXD],
    mu: [[f64; MAXD]; MAXD],
    bn: [f64; MAXD],
    /// weight of the box part
    w: f64,
    /// enumeration nodes visited
    pub nodes: u64,
    /// arithmetic done setting up the lattice (vector and Gram–Schmidt updates)
    pub setup: u64,
    /// the enumeration stops after this many nodes (and reports giving up)
    pub budget: u64,
    /// the budget where the ball is flat (see `flat`): there the other searches fall
    /// back to the direct one, which costs far more, so sphere decoding is given longer
    pub patience: u64,
    /// the budget of the enumeration under way
    limit: u64,
    /// sum of max|ci| |Im Xⁱ|: how far Im p(X) can range over the box
    im_span: f64,
    /// the radius the basis u was last reduced for, if that worked: a nearby X and
    /// radius start from it, since it is then almost reduced already
    reduced_for: Option<f64>,
}

/// What a leaf found: the coefficients and |p(X)|. The callback returns the new limit
/// on |p(X)| (or a negative one to stop).
type Leaf<'f> = &'f mut dyn FnMut(&[i64], f64) -> f64;

impl Sphere {
    pub fn new() -> Sphere {
        Sphere {
            d: 0,
            pw: [(Dd::default(), Dd::default()); MAXD],
            base: [C64::ZERO; MAXD],
            s: [0.0; MAXD],
            inv_r: 0.0,
            u: [[0; MAXD]; MAXD],
            b: [[0.0; MAXM]; MAXD],
            bs: [[0.0; MAXM]; MAXD],
            mu: [[0.0; MAXD]; MAXD],
            bn: [0.0; MAXD],
            w: 1.0,
            nodes: 0,
            setup: 0,
            reduced_for: None,
            budget: u64::MAX,
            patience: u64::MAX,
            limit: u64::MAX,
            im_span: 0.0,
        }
    }

    /// Sets X (not 0) and the coefficient scales. Returns the tie tolerance, as Solver::set_x.
    fn set_x(&mut self, plan: &Plan, x: C64) -> f64 {
        let d = plan.nterms;
        assert!(d <= MAXD && !plan.legacy);
        if d != self.d {
            self.reduced_for = None; // (only a basis of the same dimension is one)
        }
        self.d = d;
        // the box weight that makes the ball smallest around the box and the disc
        self.w = ((d as f64 - 2.0) / 2.0).max(1.0);
        let (mut re, mut im) = (Dd(1.0, 0.0), Dd(0.0, 0.0));
        let mut pw = C64::ONE;
        let mut mags = 0.0;
        self.im_span = 0.0;
        for i in 0..d {
            self.pw[i] = (re, im);
            self.base[i] = pw;
            self.s[i] = (self.w / d as f64).sqrt() / plan.max_abs[i];
            mags += plan.max_abs[i] * pw.norm2().sqrt();
            self.im_span += plan.max_abs[i] * pw.im.abs();
            (re, im) = (re.mul_f(x.re).add(im.mul_f(-x.im)), re.mul_f(x.im).add(im.mul_f(x.re)));
            pw = pw * x;
        }
        64.0 * f64::EPSILON * mags
    }

    /// Whether the ball for |p(X)| <= r is flat: Im p(X) ranges over the box little
    /// more than r, so the ball holds whole slabs of the box. That happens on and right
    /// next to the real axis, where many polynomials tie within rounding.
    fn flat(&self, r: f64) -> bool {
        self.im_span <= FLAT * r
    }

    /// Sets the budget of the next enumerations, for radius r.
    fn limit_for(&mut self, r: f64) {
        self.limit = if self.flat(r) { self.patience.max(self.budget) } else { self.budget };
    }

    /// Recomputes basis vector k from its integer coefficients.
    fn vector(&mut self, k: usize) {
        let d = self.d;
        let (mut re, mut im) = (Dd(0.0, 0.0), Dd(0.0, 0.0));
        for i in 0..d {
            let c = self.u[k][i];
            self.b[k][i] = c as f64 * self.s[i];
            if c != 0 {
                re = re.add(self.pw[i].0.mul_f(c as f64));
                im = im.add(self.pw[i].1.mul_f(c as f64));
            }
        }
        self.b[k][d] = re.f() * self.inv_r;
        self.b[k][d + 1] = im.f() * self.inv_r;
        self.setup += 8 * d as u64;
    }

    /// Gram–Schmidt row k (rows below k must be up to date).
    fn gs_row(&mut self, k: usize) {
        let m = self.d + 2;
        let mut v = self.b[k];
        for j in 0..k {
            let mu = (0..m).map(|i| v[i] * self.bs[j][i]).sum::<f64>() / self.bn[j];
            self.mu[k][j] = mu;
            for i in 0..m {
                v[i] -= mu * self.bs[j][i];
            }
        }
        self.bn[k] = (0..m).map(|i| v[i] * v[i]).sum();
        self.bs[k] = v;
        self.setup += ((k + 1) * m) as u64;
    }

    /// All the work done so far (nodes, and setup in the same units), for Solver::work.
    pub fn work(&self) -> u64 {
        self.nodes + self.setup / SETUP_PER_NODE
    }

    /// LLL reduction (δ = 0.99) of the current basis. False if the numbers went wrong
    /// (a coefficient too large to hold exactly, or a degenerate basis).
    fn lll(&mut self) -> bool {
        let d = self.d;
        self.gs_row(0);
        let mut k = 1;
        let mut steps = 0u32;
        while k < d {
            steps += 1;
            if steps > 100_000 {
                return false;
            }
            // size reduction, repeated until the coefficients are small (rounding)
            for _ in 0..8 {
                self.gs_row(k);
                if (0..k).all(|j| self.mu[k][j].abs() <= 0.51) {
                    break;
                }
                for j in (0..k).rev() {
                    let q = self.mu[k][j].round();
                    if q != 0.0 {
                        if q.abs() > 1e9 {
                            return false;
                        }
                        let qi = q as i64;
                        for i in 0..d {
                            self.u[k][i] -= qi * self.u[j][i];
                            if self.u[k][i].unsigned_abs() > 1 << 40 {
                                return false;
                            }
                        }
                        for i in 0..j {
                            self.mu[k][i] -= q * self.mu[j][i];
                        }
                        self.mu[k][j] -= q;
                    }
                }
                self.vector(k);
            }
            let (m, bk) = (self.mu[k][k - 1], self.bn[k]);
            if !(bk > 0.0 && bk.is_finite()) {
                return false;
            }
            if bk < (0.99 - m * m) * self.bn[k - 1] {
                self.u.swap(k, k - 1);
                self.b.swap(k, k - 1);
                if k == 1 {
                    self.gs_row(0);
                } else {
                    k -= 1;
                }
            } else {
                k += 1;
            }
        }
        true
    }

    /// Forgets the last reduced basis, so that what follows doesn't depend on what came
    /// before (each row or tile of a render starts afresh).
    pub fn forget(&mut self) {
        self.reduced_for = None;
    }

    /// Sets up the lattice for |p(X)| <= r and reduces it. False if that failed.
    /// Starts from the last reduced basis if its radius was within 1000 times of r
    /// (the previous pixel's, or the same X's), and from scratch otherwise.
    fn setup(&mut self, r: f64) -> bool {
        if !(r > 0.0 && r.is_finite()) {
            self.reduced_for = None;
            return false;
        }
        if let Some(prev) = self.reduced_for {
            if r < prev * 1e3 && r > prev * 1e-3 && self.reduce_from(r, r) {
                self.reduced_for = Some(r);
                return true;
            }
        }
        let d = self.d;
        for k in 0..d {
            self.u[k] = [0; MAXD];
            self.u[k][k] = 1;
        }
        // in stages, so that one vector never spans more than about 10^6 in scale
        let big = (0..d).map(|i| self.base[i].norm2().sqrt()).fold(0.0, f64::max);
        let small = (0..d).map(|i| self.s[i]).fold(f64::INFINITY, f64::min);
        let ok = self.reduce_from((big / (small * 1e6)).max(r), r);
        self.reduced_for = ok.then_some(r);
        ok
    }

    /// LLL-reduces the basis u for radius `rs`, then for radii a million times smaller
    /// in turn down to r, and works out the Gram–Schmidt data for enumeration.
    fn reduce_from(&mut self, mut rs: f64, r: f64) -> bool {
        let d = self.d;
        loop {
            self.inv_r = 1.0 / rs;
            for k in 0..d {
                self.vector(k);
            }
            if !self.lll() {
                return false;
            }
            if rs <= r {
                break;
            }
            rs = (rs * 1e-6).max(r);
        }
        // the Gram–Schmidt data for enumeration, fresh
        for k in 0..d {
            self.gs_row(k);
            if !(self.bn[k] > 0.0 && self.bn[k].is_finite()) {
                return false;
            }
        }
        true
    }

    /// The squared radius that holds every allowed polynomial with |p(X)| <= lim,
    /// with the lattice set up for radius 1 / inv_r.
    fn bound(&self, lim: f64) -> f64 {
        let p = lim * self.inv_r;
        (self.w + p * p) * (1.0 + 1e-9) + 1e-12
    }

    /// Lists the lattice points within the ball for `lim`, calling `leaf` for each
    /// allowed polynomial with |p(X)| <= lim (one of p and -p). The callback returns
    /// the new limit (never larger), or a negative number to stop.
    /// Returns false if it ran out of budget.
    fn enumerate(&mut self, plan: &Plan, lim: f64, leaf: Leaf) -> bool {
        let d = self.d;
        let mut en = En {
            sp: self,
            plan,
            z: [0; MAXD],
            cpart: [[0; MAXD]; MAXD + 1],
            lim,
            bound: 0.0,
            nodes: 0,
            stop: false,
            over: false,
            leaf,
        };
        en.bound = en.sp.bound(lim);
        en.level(d - 1, 0.0, true);
        let (nodes, over) = (en.nodes, en.over);
        self.nodes += nodes;
        !over
    }

    /// Every allowed polynomial with |p(X)| <= r + tol, appended to `hits` as [c0..cn]
    /// (only one of p and -p). Some(false) if there are more than `cap`, None if the
    /// budget ran out.
    pub fn collect(&mut self, plan: &Plan, x: C64, r: f64, cap: usize, hits: &mut Vec<i32>) -> Option<bool> {
        let tol = self.set_x(plan, x);
        if !self.setup(r + 2.0 * tol) {
            return None;
        }
        let lim = r + tol;
        // (the long budget everywhere: a collect is shared by a whole tile, and the
        // other searches' collect, if this gives up, costs far more than their search)
        self.limit = self.patience.max(self.budget);
        let mut n = 0usize;
        let mut over = false;
        let ok = self.enumerate(plan, lim, &mut |c, _| {
            hits.extend(c.iter().map(|&v| v as i32));
            n += 1;
            if n > cap {
                over = true;
                return -1.0;
            }
            lim
        });
        if !ok {
            return None;
        }
        Some(!over)
    }

    /// The best polynomial (as Solver::solve), starting from `warm` (which must be an
    /// allowed polynomial, without a repeated root if those are hidden). None if the
    /// budget ran out or the lattice couldn't be set up; the caller then searches
    /// another way.
    pub fn solve(&mut self, plan: &Plan, x: C64, warm: &[i32], out: &mut [i32]) -> Option<f64> {
        let tol = self.set_x(plan, x);
        let d = self.d;
        let mut win: [i64; MAXD] = [0; MAXD];
        for i in 0..d {
            win[i] = warm[i] as i64;
        }
        let mut win_d = win[..d].iter().zip(&self.base).fold(C64::ZERO, |acc, (&c, &b)| acc + b.scale(c as f64)).norm2().sqrt();
        let mut win_l1: u64 = win[..d].iter().map(|c| c.unsigned_abs()).sum();
        let mut looked_closer = false;
        loop {
            if !self.setup(win_d + 2.0 * tol) {
                return None;
            }
            self.limit_for(win_d + tol);
            let start_d = win_d;
            let restart = std::cell::Cell::new(false);
            let ok = self.enumerate(plan, win_d + tol, &mut |c, dist| {
                let l1: u64 = c.iter().map(|v| v.unsigned_abs()).sum();
                if dist + tol < win_d || l1 < win_l1 || (l1 == win_l1 && dist < win_d) {
                    if plan.no_orbs {
                        let mut p = [0i32; MAXD];
                        for i in 0..d {
                            p[i] = c[i] as i32;
                        }
                        if !squarefree(&p[..d]) {
                            return win_d + tol;
                        }
                    }
                    win_d = dist;
                    win_l1 = l1;
                    win[..d].copy_from_slice(c);
                    if win_d * 16.0 < start_d {
                        // far better than the lattice was reduced for: start again
                        restart.set(true);
                        return -1.0;
                    }
                }
                win_d + tol
            });
            if !ok {
                // Too many points in the ball. Where it is flat, the start is likely far
                // worse than the answer (on the real axis |p(X)| holds only one
                // direction, so a ball that big is vast): find a start close to the
                // answer, once, and go on from it. Elsewhere give up, since the other
                // searches cost no more there.
                if looked_closer || !self.flat(win_d + tol) {
                    return None;
                }
                match self.closer_start(plan, tol, win_d) {
                    Some((c, dist)) if dist < win_d => {
                        looked_closer = true;
                        win[..d].copy_from_slice(&c[..d]);
                        win_d = dist;
                        win_l1 = c[..d].iter().map(|v| v.unsigned_abs()).sum();
                        continue;
                    }
                    _ => return None,
                }
            }
            if !restart.get() {
                break;
            }
        }
        for i in 0..d {
            out[i] = win[i] as i32;
        }
        super::normalise_sign(out);
        Some(win_d)
    }

    /// Some allowed polynomial with |p(X)| at most 16 times the smallest, found by
    /// halving the radius on a log scale between the tie tolerance and `hi`: each
    /// probe stops at the first polynomial it finds, and a probe that runs out of
    /// budget counts as too big. None if none was found.
    fn closer_start(&mut self, plan: &Plan, tol: f64, hi: f64) -> Option<([i64; MAXD], f64)> {
        let d = self.d;
        let (mut lo, mut hi) = (tol, hi);
        let mut found = None;
        while hi > 16.0 * lo {
            let mid = (lo * hi).sqrt();
            self.limit_for(mid + tol);
            if !self.setup(mid + 2.0 * tol) {
                return found;
            }
            let mut got: Option<([i64; MAXD], f64)> = None;
            let ok = self.enumerate(plan, mid + tol, &mut |c, dist| {
                if plan.no_orbs {
                    let mut p = [0i32; MAXD];
                    for i in 0..d {
                        p[i] = c[i] as i32;
                    }
                    if !squarefree(&p[..d]) {
                        return mid + tol;
                    }
                }
                let mut k = [0i64; MAXD];
                k[..d].copy_from_slice(c);
                got = Some((k, dist));
                -1.0
            });
            match got {
                Some(g) => {
                    hi = g.1.max(lo);
                    found = Some(g);
                }
                None if ok => lo = mid, // none that close
                None => hi = mid,       // too many to look through: look closer
            }
        }
        found
    }
}

struct En<'a, 'f> {
    sp: &'a Sphere,
    plan: &'a Plan,
    z: [i64; MAXD],
    /// cpart[k] = Σ_{j >= k} z_j u_j
    cpart: [[i64; MAXD]; MAXD + 1],
    lim: f64,
    bound: f64,
    nodes: u64,
    stop: bool,
    over: bool,
    leaf: Leaf<'f>,
}

impl En<'_, '_> {
    /// Visits level k, with z above k fixed giving squared length `len`. `top`: all of
    /// them are 0, so z_k >= 0 (one of p and -p).
    fn level(&mut self, k: usize, len: f64, top: bool) {
        let sp = self.sp;
        let d = sp.d;
        let mut ctr = 0.0;
        for j in k + 1..d {
            ctr -= sp.mu[j][k] * self.z[j] as f64;
        }
        let bn = sp.bn[k];
        // two cursors, upwards from ceil(ctr) and downwards from below it, nearest first
        let mut up = ctr.ceil() as i64;
        let mut dn = up - 1;
        let (mut up_ok, mut dn_ok) = (true, !top);
        if top {
            up = 0;
        }
        while up_ok || dn_ok {
            if self.nodes >= sp.limit {
                self.over = true;
                self.stop = true;
                return;
            }
            let pick_up = up_ok && (!dn_ok || (up as f64 - ctr) <= (ctr - dn as f64));
            let zk = if pick_up { up } else { dn };
            self.nodes += 1;
            let dz = zk as f64 - ctr;
            let l = len + dz * dz * bn;
            if l > self.bound {
                if pick_up {
                    up_ok = false;
                } else {
                    dn_ok = false;
                }
                continue;
            }
            if pick_up {
                up += 1;
            } else {
                dn -= 1;
            }
            self.z[k] = zk;
            for i in 0..d {
                self.cpart[k][i] = self.cpart[k + 1][i] + zk * sp.u[k][i];
            }
            if k == 0 {
                if !(top && zk == 0) {
                    self.leaf_at();
                }
            } else {
                self.level(k - 1, l, top && zk == 0);
            }
            if self.stop {
                return;
            }
        }
    }

    fn leaf_at(&mut self) {
        let sp = self.sp;
        let d = sp.d;
        let c = &self.cpart[0][..d];
        for i in 0..d {
            if c[i].unsigned_abs() as f64 > self.plan.max_abs[i] || self.plan.lists[i].binary_search(&(c[i] as i32)).is_err() {
                return;
            }
        }
        let v = c.iter().zip(&sp.base[..d]).fold(C64::ZERO, |acc, (&c, &b)| acc + b.scale(c as f64));
        let dist = v.norm2().sqrt();
        if dist <= self.lim {
            let c: [i64; MAXD] = self.cpart[0];
            let lim = (self.leaf)(&c[..d], dist);
            if lim < 0.0 {
                self.stop = true;
            } else if lim < self.lim {
                self.lim = lim;
                self.bound = sp.bound(lim);
            }
        }
    }
}
