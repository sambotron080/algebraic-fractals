//! Whole-image transforms of the picture's brightness: its Fourier spectrum, its
//! autocorrelation, its Radon transform and a log-polar view of it. They're shown
//! instead of the picture (Colour by in the colour settings), coloured by the colormap
//! as usual.

use std::f64::consts::PI;
use std::ops::{Add, Mul, Sub};

/// The transforms, applied to the 1/residual^n brightness of each pixel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transform {
    /// ln |F|: how much of each spatial frequency (each direction and spacing of stripes)
    /// the picture has, with frequency 0 at the centre. The fainter half is all black:
    /// it's the speckle's dark spots, which tell nothing
    Spectrum,
    /// the picture compared with itself shifted by each offset (the centre is no shift):
    /// bright where a shifted copy lines up with the picture
    Autocorr,
    /// the sum along every straight line: direction across, distance from the centre
    /// down. Each point becomes a sine wave, and points in a line make theirs cross
    Radon,
    /// around the centre of the view: angle across (from the positive real direction,
    /// anticlockwise) and log distance down (far at the top), so circles become
    /// horizontal lines, rays vertical ones and zooming in a shift upwards
    LogPolar,
}

/// A transform's result, one value per pixel of the picture, which goes through its
/// percentiles (min % and max %) to the colormap.
pub struct Transformed {
    pub v: Vec<f32>,
    /// up to 65 536 of `v`, sorted, for its percentiles
    pub sorted: Vec<f32>,
}

impl Transformed {
    fn new(v: Vec<f32>) -> Transformed {
        const MAX: usize = 1 << 16;
        let mut sorted: Vec<f32> = if v.len() <= MAX {
            v.clone()
        } else {
            // evenly spread over the picture
            (0..MAX).map(|i| v[i * v.len() / MAX]).collect()
        };
        sorted.retain(|x| x.is_finite());
        sorted.sort_unstable_by(|a, b| a.total_cmp(b));
        Transformed { v, sorted }
    }

    /// Everything below the median raised to it.
    fn floor_at_median(mut self) -> Transformed {
        let m = self.pct(0.5);
        self.v.iter_mut().for_each(|v| *v = v.max(m));
        self.sorted.iter_mut().for_each(|v| *v = v.max(m));
        self
    }

    /// The value at percentile q in [0, 1].
    pub fn pct(&self, q: f64) -> f32 {
        match self.sorted.len() {
            0 => 0.0,
            n => self.sorted[((n - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize],
        }
    }
}

/// Transform `t` of the w x h picture `g` (row-major, top row first).
pub fn apply(t: Transform, g: &[f32], w: usize, h: usize) -> Transformed {
    assert_eq!(g.len(), w * h, "one value per pixel");
    match t {
        Transform::Spectrum => {
            let f = centred_spectrum(&prepared(g, w, h), w, h);
            Transformed::new(f.iter().map(|c| (0.5 * (c.norm2() + 1e-300).ln()) as f32).collect()).floor_at_median()
        }
        Transform::Autocorr => Transformed::new(autocorr(g, w, h)),
        Transform::Radon => Transformed::new(radon(g, w, h)),
        Transform::LogPolar => Transformed::new(log_polar(g, w, h)),
    }
}

/// The Radon transform (sinogram): column x is the direction at angle pi x / w from
/// the real axis (a half turn across, as the other half repeats it upside down), row y
/// the signed distance from the centre, from half the diagonal at the top to minus it at
/// the bottom. The value is the sum of the picture along the line through that point at
/// right angles to the direction.
///
/// Each line is walked a pixel at a time along whichever of across and down it's more
/// nearly along (its major axis), reading the two pixels either side of it in the other
/// direction and interpolating; each step is weighted by the length of line it covers.
/// The picture is padded with a row of zeros either side in the minor direction, so
/// the walk needs no checks, and it's walked in a copy laid out along its major axis.
fn radon(g: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let reach = (cx * cx + cy * cy).sqrt();
    // the picture with rows of zeros above and below (along x), and its transpose with
    // columns of zeros either side (along y): entry (minor + 1) * major_len + major
    let mut along_x = vec![0f32; (h + 2) * w];
    along_x[w..(h + 1) * w].copy_from_slice(g);
    let mut along_y = vec![0f32; (w + 2) * h];
    for j in 0..h {
        for i in 0..w {
            along_y[(i + 1) * h + j] = g[j * w + i];
        }
    }
    // the sum along minor = f0 + s k for major k = 0..major_len, weighted by `weight`
    let walk = |a: &[f32], major_len: usize, minor_len: usize, f0: f64, s: f64, weight: f64| -> f32 {
        // where the minor coordinate is within (-1, minor_len), so it touches the picture
        let (lo, hi) = if s.abs() < 1e-12 {
            if f0 > -1.0 && f0 < minor_len as f64 { (0.0, (major_len - 1) as f64) } else { (1.0, 0.0) }
        } else {
            let (p, q) = ((-1.0 - f0) / s, (minor_len as f64 - f0) / s);
            (p.min(q).ceil().max(0.0), p.max(q).floor().min((major_len - 1) as f64))
        };
        if lo > hi {
            return 0.0;
        }
        let (k0, k1) = (lo as usize, hi as usize);
        let top = minor_len as f64 - 1.0;
        let mut sum = 0.0f64;
        let mut f = f0 + s * k0 as f64;
        for k in k0..=k1 {
            let fl = f.floor().clamp(-1.0, top);
            let t = (f - fl) as f32;
            let m = (fl + 1.0) as usize;
            let (u, v) = (a[m * major_len + k], a[(m + 1) * major_len + k]);
            sum += (u + (v - u) * t) as f64;
            f += s;
        }
        (sum * weight) as f32
    };
    // column-major (one direction per job), then transposed
    let mut cols = vec![0f32; w * h];
    par_rows(&mut cols, h, |x, col, _| {
        let a = PI * (x as f64 + 0.5) / w as f64;
        // the direction (as the picture's y runs down) and the line's direction
        let (nx, ny) = (a.cos(), -a.sin());
        let (lx, ly) = (-ny, nx);
        for (y, o) in col.iter_mut().enumerate() {
            let d = reach * (1.0 - 2.0 * (y as f64 + 0.5) / h as f64);
            let (px, py) = (cx + d * nx, cy + d * ny);
            // pixel (i, j) is centred at (i + 0.5, j + 0.5)
            *o = if lx.abs() >= ly.abs() {
                // column i is at t = (i + 0.5 - px) / lx, at row y - 0.5
                let s = ly / lx;
                walk(&along_x, w, h, py + (0.5 - px) * s - 0.5, s, 1.0 / lx.abs())
            } else {
                let s = lx / ly;
                walk(&along_y, h, w, px + (0.5 - py) * s - 0.5, s, 1.0 / ly.abs())
            };
        }
    });
    let mut out = vec![0f32; w * h];
    for x in 0..w {
        for y in 0..h {
            out[y * w + x] = cols[x * h + y];
        }
    }
    out
}

/// The picture less its mean, faded to 0 at the edges (a Hann window across and down),
/// so that its edges don't add a bright cross to its spectrum.
fn prepared(g: &[f32], w: usize, h: usize) -> Vec<f64> {
    let mean = g.iter().map(|&v| v as f64).sum::<f64>() / g.len().max(1) as f64;
    let (wx, wy): (Vec<f64>, Vec<f64>) = ((0..w).map(|k| hann(k, w)).collect(), (0..h).map(|k| hann(k, h)).collect());
    (0..w * h).map(|i| (g[i] as f64 - mean) * wx[i % w] * wy[i / w]).collect()
}

/// The 2D Fourier transform of the w x h picture `p`, at the w x h frequencies nearest
/// 0, which is at (w/2, h/2) (row-major). The picture is laid on an S x S grid,
/// S = max(w, h), with its centre at the origin, so the frequencies are equally spaced
/// across and down (a round pattern stays round) and the phases are about the centre.
fn centred_spectrum(p: &[f64], w: usize, h: usize) -> Vec<C> {
    let s = w.max(h);
    let dft = Dft::new(s);
    let wrap = |i: usize, half: usize| (i + s - half) % s;
    // across: each row of the picture -> its w frequencies nearest 0
    let mut rows = vec![C::ZERO; w * h];
    par_rows(&mut rows, w, |y, out, scratch| {
        let mut buf = vec![C::ZERO; s];
        for x in 0..w {
            buf[wrap(x, w / 2)] = C { re: p[y * w + x], im: 0.0 };
        }
        dft.run(&mut buf, false, scratch);
        for (u, o) in out.iter_mut().enumerate() {
            *o = buf[wrap(u, w / 2)];
        }
    });
    // down: each column of that -> its h frequencies nearest 0 (column-major)
    let mut cols = vec![C::ZERO; w * h];
    par_rows(&mut cols, h, |u, out, scratch| {
        let mut buf = vec![C::ZERO; s];
        for y in 0..h {
            buf[wrap(y, h / 2)] = rows[y * w + u];
        }
        dft.run(&mut buf, false, scratch);
        for (v, o) in out.iter_mut().enumerate() {
            *o = buf[wrap(v, h / 2)];
        }
    });
    transpose(&cols, h, w)
}

/// The autocorrelation of the picture (less its mean, windowed), at every offset of up
/// to half the picture each way: the inverse transform of |F|^2. No offset, at the
/// centre, is 1. It's divided by the window's own autocorrelation, so that the larger
/// offsets, where less of the picture overlaps, aren't faded out.
fn autocorr(g: &[f32], w: usize, h: usize) -> Vec<f32> {
    let ac = |p: Vec<f64>| -> Vec<f64> {
        let mut d: Vec<C> = p.into_iter().map(|re| C { re, im: 0.0 }).collect();
        dft2(&mut d, w, h, false);
        d.iter_mut().for_each(|c| *c = C { re: c.norm2(), im: 0.0 });
        dft2(&mut d, w, h, true);
        // offset 0 to the centre
        (0..w * h).map(|i| d[((i / w + h - h / 2) % h) * w + (i % w + w - w / 2) % w].re).collect()
    };
    let pic = ac(prepared(g, w, h));
    // the window's (circular) autocorrelation, centred like the picture's: it's the
    // product of its rows' and columns', which are quick to sum directly
    let ac1 = |n: usize| -> Vec<f64> {
        let v: Vec<f64> = (0..n).map(|k| hann(k, n)).collect();
        let full: Vec<f64> = (0..n).map(|d| (0..n).map(|k| v[k] * v[(k + d) % n]).sum()).collect();
        (0..n).map(|i| full[(i + n - n / 2) % n]).collect()
    };
    let (wx, wy) = (ac1(w), ac1(h));
    let zero = pic[(h / 2) * w + w / 2].max(1e-300);
    let wzero = (wx[w / 2] * wy[h / 2]).max(1e-300);
    pic.iter()
        .enumerate()
        .map(|(i, &a)| {
            // where the windows barely overlap the ratio is just noise: fade it out
            let overlap = wx[i % w] * wy[i / w] / wzero;
            (a / zero / overlap.max(1e-3) * (overlap / 0.02).min(1.0)) as f32
        })
        .collect()
}

/// The Hann window over n samples, at sample k.
fn hann(k: usize, n: usize) -> f64 {
    0.5 - 0.5 * (2.0 * PI * (k as f64 + 0.5) / n as f64).cos()
}

/// The picture in log-polar coordinates about its centre: angle across, from 0 at the
/// left edge to a full turn at the right, and distance down on a log scale, from the
/// edge of the largest circle in the picture at the top. Each row steps down as far in
/// ln(distance) as each column steps round in angle (in radians), so small shapes keep
/// their shape (it's conformal); a w x h picture reaches in by a factor of
/// e^(2 pi h / w), about 34 for 16:9. But it stops 3 pixels from the centre, where
/// there's no more detail to see, squashing the rows together for squarer pictures.
fn log_polar(g: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let far = cx.min(cy).max(0.5).ln();
    let near = (far - 2.0 * PI * h as f64 / w as f64).max(far.min(3f64.ln()));
    let at = |x: f64, y: f64| -> f64 {
        // bilinear, between pixel centres
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let px = |i: f64, j: f64| -> f64 {
            if i < 0.0 || j < 0.0 || i >= w as f64 || j >= h as f64 { 0.0 } else { g[j as usize * w + i as usize] as f64 }
        };
        (px(x0, y0) * (1.0 - tx) + px(x0 + 1.0, y0) * tx) * (1.0 - ty) + (px(x0, y0 + 1.0) * (1.0 - tx) + px(x0 + 1.0, y0 + 1.0) * tx) * ty
    };
    let mut out = vec![0f32; w * h];
    par_rows(&mut out, w, |y, row, _| {
        let r = (far + (near - far) * (y as f64 + 0.5) / h as f64).exp();
        for (x, o) in row.iter_mut().enumerate() {
            let a = 2.0 * PI * (x as f64 + 0.5) / w as f64;
            *o = at(cx + r * a.cos(), cy - r * a.sin()) as f32;
        }
    });
    out
}

// ---- the discrete Fourier transform ----

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct C {
    pub re: f64,
    pub im: f64,
}

impl C {
    const ZERO: C = C { re: 0.0, im: 0.0 };

    fn cis(t: f64) -> C {
        C { re: t.cos(), im: t.sin() }
    }

    fn conj(self) -> C {
        C { re: self.re, im: -self.im }
    }

    fn norm2(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    fn scale(self, s: f64) -> C {
        C { re: self.re * s, im: self.im * s }
    }
}

impl Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C { re: self.re + o.re, im: self.im + o.im }
    }
}

impl Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C { re: self.re - o.re, im: self.im - o.im }
    }
}

impl Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
}

/// The radix-2 FFT of one power-of-two length.
struct Radix2 {
    /// e^(-2 pi i k / n), k < n / 2, and their conjugates (for the inverse)
    tw: Vec<C>,
    tw_inv: Vec<C>,
    /// the bit-reversal swaps (i, j), i < j
    swaps: Vec<(u32, u32)>,
}

impl Radix2 {
    fn new(n: usize) -> Radix2 {
        let tw: Vec<C> = (0..n / 2).map(|k| C::cis(-2.0 * PI * k as f64 / n as f64)).collect();
        let bits = n.trailing_zeros();
        let swaps = if n <= 1 {
            Vec::new()
        } else {
            (0..n).filter_map(|i| {
                let j = i.reverse_bits() >> (usize::BITS - bits);
                (j > i).then_some((i as u32, j as u32))
            })
            .collect()
        };
        Radix2 { tw_inv: tw.iter().map(|t| t.conj()).collect(), tw, swaps }
    }

    fn run(&self, a: &mut [C], inverse: bool) {
        let n = a.len();
        if n <= 1 {
            return;
        }
        for &(i, j) in &self.swaps {
            a.swap(i as usize, j as usize);
        }
        let tw = if inverse { &self.tw_inv } else { &self.tw };
        let mut len = 2;
        while len <= n {
            let (half, step) = (len / 2, n / len);
            for block in a.chunks_exact_mut(len) {
                let (lo, hi) = block.split_at_mut(half);
                for ((u, v), &t) in lo.iter_mut().zip(hi.iter_mut()).zip(tw.iter().step_by(step)) {
                    let x = *v * t;
                    let y = *u;
                    *u = y + x;
                    *v = y - x;
                }
            }
            len <<= 1;
        }
    }
}

/// The DFT of one length, any length: radix 2 for powers of two, otherwise Bluestein's
/// chirp: jk = (j^2 + k^2 - (k - j)^2) / 2 turns the DFT into a convolution, which is
/// done with power-of-two FFTs at least 2n - 1 long.
pub struct Dft {
    n: usize,
    way: Way,
}

enum Way {
    Radix2(Radix2),
    Chirp { r: Radix2, m: usize, chirp: Vec<C>, b: Vec<C> },
}

impl Dft {
    pub fn new(n: usize) -> Dft {
        let n = n.max(1);
        if n.is_power_of_two() {
            return Dft { n, way: Way::Radix2(Radix2::new(n)) };
        }
        let m = (2 * n - 1).next_power_of_two();
        let r = Radix2::new(m);
        // e^(-pi i k^2 / n), with k^2 reduced mod 2n so the angle stays exact
        let chirp: Vec<C> = (0..n).map(|k| C::cis(-PI * ((k as u64 * k as u64) % (2 * n as u64)) as f64 / n as f64)).collect();
        let mut b = vec![C::ZERO; m];
        b[0] = chirp[0].conj();
        for k in 1..n {
            b[k] = chirp[k].conj();
            b[m - k] = chirp[k].conj();
        }
        r.run(&mut b, false);
        Dft { n, way: Way::Chirp { r, m, chirp, b } }
    }

    /// x (n long) in place: X_k = sum_j x_j e^(-+ 2 pi i j k / n), - forward and +
    /// inverse, unnormalised. `scratch` is reused between calls.
    pub fn run(&self, x: &mut [C], inverse: bool, scratch: &mut Vec<C>) {
        assert_eq!(x.len(), self.n);
        match &self.way {
            Way::Radix2(r) => r.run(x, inverse),
            Way::Chirp { r, m, chirp, b } => {
                // the inverse is the conjugate of the forward transform of the conjugate
                let cj = |c: C| if inverse { c.conj() } else { c };
                scratch.clear();
                scratch.resize(*m, C::ZERO);
                for k in 0..self.n {
                    scratch[k] = cj(x[k]) * chirp[k];
                }
                r.run(scratch, false);
                for (a, &bk) in scratch.iter_mut().zip(b) {
                    *a = *a * bk;
                }
                r.run(scratch, true);
                let s = 1.0 / *m as f64;
                for k in 0..self.n {
                    x[k] = cj((scratch[k] * chirp[k]).scale(s));
                }
            }
        }
    }
}

/// The 2D DFT of the w x h array `d` (row-major), in place.
fn dft2(d: &mut Vec<C>, w: usize, h: usize, inverse: bool) {
    let across = Dft::new(w);
    par_rows(d, w, |_, row, scratch| across.run(row, inverse, scratch));
    let mut t = transpose(d, w, h);
    let down = Dft::new(h);
    par_rows(&mut t, h, |_, col, scratch| down.run(col, inverse, scratch));
    *d = transpose(&t, h, w);
}

/// The transpose of `d`, `h` rows of `w`.
fn transpose(d: &[C], w: usize, h: usize) -> Vec<C> {
    let mut t = vec![C::ZERO; w * h];
    const B: usize = 32; // in blocks, for the cache
    for y0 in (0..h).step_by(B) {
        for x0 in (0..w).step_by(B) {
            for y in y0..(y0 + B).min(h) {
                for x in x0..(x0 + B).min(w) {
                    t[x * h + y] = d[y * w + x];
                }
            }
        }
    }
    t
}

/// f(row index, row, scratch) for each `len`-long row of `data`, on all cores.
fn par_rows<T: Send>(data: &mut [T], len: usize, f: impl Fn(usize, &mut [T], &mut Vec<C>) + Sync) {
    if len == 0 || data.is_empty() {
        return;
    }
    let rows = data.len() / len;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let per = rows.div_ceil(threads).max(1);
    let f = &f;
    std::thread::scope(|s| {
        for (c, part) in data.chunks_mut(per * len).enumerate() {
            s.spawn(move || {
                let mut scratch = Vec::new();
                for (j, row) in part.chunks_mut(len).enumerate() {
                    f(c * per + j, row, &mut scratch);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive(x: &[C], inverse: bool) -> Vec<C> {
        let n = x.len();
        let sign = if inverse { 1.0 } else { -1.0 };
        (0..n).map(|k| x.iter().enumerate().fold(C::ZERO, |acc, (j, &v)| acc + v * C::cis(sign * 2.0 * PI * ((j * k) % n) as f64 / n as f64))).collect()
    }

    #[test]
    fn dft_matches_the_sum() {
        let mut seed = 7u64;
        let mut rnd = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let mut scratch = Vec::new();
        for n in [1, 2, 3, 5, 8, 12, 17, 64, 100, 720, 1280] {
            let x: Vec<C> = (0..n).map(|_| C { re: rnd(), im: rnd() }).collect();
            let d = Dft::new(n);
            for inverse in [false, true] {
                let mut y = x.clone();
                d.run(&mut y, inverse, &mut scratch);
                let want = naive(&x, inverse);
                let err = y.iter().zip(&want).map(|(a, b)| (*a - *b).norm2().sqrt()).fold(0.0, f64::max);
                assert!(err < 1e-9 * n as f64, "n = {n}, inverse {inverse}: off by {err}");
            }
        }
    }

    /// Stripes going across show up as two points either side of the centre, on the
    /// horizontal line through it, at their frequency.
    #[test]
    fn stripes_make_two_points() {
        let (w, h) = (96, 60);
        // 12 stripes across the picture's width: frequency 12 / 96 cycles per pixel
        let g: Vec<f32> = (0..w * h).map(|i| (1.0 + (2.0 * PI * 12.0 * (i % w) as f64 / w as f64).cos()) as f32).collect();
        let t = apply(Transform::Spectrum, &g, w, h);
        let best = (0..w * h).max_by(|&a, &b| t.v[a].total_cmp(&t.v[b])).unwrap();
        let (x, y) = (best % w, best / w);
        assert_eq!(y, h / 2);
        assert_eq!((x as i64 - (w / 2) as i64).abs(), 12, "at x = {x}");
    }

    /// The autocorrelation is 1 with no shift, and a picture repeating every 8 pixels
    /// lines up with itself again 8 pixels along.
    #[test]
    fn autocorr_finds_the_repeat() {
        let (w, h) = (64, 48);
        let g: Vec<f32> = (0..w * h).map(|i| if i % w % 8 == 0 { 1.0 } else { 0.0 }).collect();
        let a = apply(Transform::Autocorr, &g, w, h).v;
        let at = |dx: i64| a[(h / 2) * w + (w as i64 / 2 + dx) as usize];
        assert!((at(0) - 1.0).abs() < 1e-4, "{}", at(0));
        assert!(at(8) > 0.8 && at(4) < 0.0, "{} {}", at(8), at(4));
    }

    /// A single bright pixel's Radon transform is a sine wave: brightest, in each
    /// direction, at the pixel's distance from the centre along it.
    #[test]
    fn radon_point_is_a_sine_wave() {
        let (w, h) = (80, 60);
        let (px, py) = (60usize, 15usize); // right of and above the centre
        let mut g = vec![0f32; w * h];
        g[py * w + px] = 1.0;
        let r = apply(Transform::Radon, &g, w, h).v;
        let reach = ((40.0f64).powi(2) + 30.0f64.powi(2)).sqrt();
        for x in [0, 13, 40, 61, 79] {
            let a = PI * (x as f64 + 0.5) / w as f64;
            // the point's coordinates about the centre, y up
            let d = (px as f64 + 0.5 - 40.0) * a.cos() + (30.0 - (py as f64 + 0.5)) * a.sin();
            let want = (reach - d) / (2.0 * reach) * h as f64 - 0.5;
            let best = (0..h).max_by(|&i, &j| r[i * w + x].total_cmp(&r[j * w + x])).unwrap();
            assert!((best as f64 - want).abs() <= 1.0, "column {x}: row {best}, want {want:.1}");
        }
    }

    /// cargo test --release --lib transform_speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn transform_speed() {
        for (w, h) in [(1280, 720), (1920, 1080)] {
            let g: Vec<f32> = (0..w * h).map(|i| ((i * 2654435761usize) % 1000) as f32 / 1000.0).collect();
            for t in [Transform::Spectrum, Transform::Autocorr, Transform::Radon, Transform::LogPolar] {
                let s = std::time::Instant::now();
                apply(t, &g, w, h);
                eprintln!("{w}x{h} {t:?}: {:.0} ms", s.elapsed().as_secs_f64() * 1000.0);
            }
        }
    }

    #[test]
    fn every_transform_fills_the_picture() {
        for (w, h) in [(1, 1), (7, 3), (40, 90), (90, 40)] {
            let g: Vec<f32> = (0..w * h).map(|i| ((i * 37) % 11) as f32 / 10.0).collect();
            for t in [Transform::Spectrum, Transform::Autocorr, Transform::Radon, Transform::LogPolar] {
                let r = apply(t, &g, w, h);
                assert_eq!(r.v.len(), w * h);
                assert!(r.v.iter().all(|v| v.is_finite()), "{t:?} {w}x{h}");
            }
        }
    }
}
