//! Flying with the keyboard (🕹 Fly in the explorer).
//!
//! While flying, the plane is rendered as a cache of square tiles on a fixed grid, like a
//! map app's. Tiles already rendered stay; a background thread renders the missing ones,
//! those on screen first, then a ring around the view, nearest first, so there's always
//! picture to move into. The view isn't allowed onto ground that isn't rendered yet, so
//! no black edge shows. Every tile of a zoom *level* has the same sample spacing, max
//! coefficient and colour scale, so tiles join up seamlessly and nothing pops while
//! panning. Zooming far enough starts a new level, which fades in over the old one once it
//! covers the screen.

use super::explore::{auto_search, image_region, Search};
use algfrac::density::Predictor;
use algfrac::colour::{colourise_into, Scale, Stats, Style};
use algfrac::common::View;
use algfrac::engine::{render_axes, Coefs, Plan, Render};
use algfrac::video::reuse::rects;
use eframe::egui::{self, pos2, Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

/// A tile's side, in samples.
pub const TILE: usize = 128;
/// The ring rendered around the view, in frame heights beyond each side...
pub const RING: f64 = 0.5;
/// ... and this much more on the side(s) the flight is heading.
pub const AHEAD: f64 = 0.5;
/// A new level starts when the pixel size the view will have by the time it's rendered
/// is this many times the newest level's (or its inverse).
pub const LEVEL_STEP: f64 = 1.25;
/// At full speed, the zoom while a level renders: each level is rendered for where the
/// zoom will be when it's done, so the one drawn is magnified at most this much before
/// the next replaces it.
pub const ZOOM_STEP: f64 = 1.6;
/// The view may zoom in until the finest level drawn is magnified this many times.
const MAX_BLUR: f64 = 2.0;
/// However fast the rendering, flying is no faster than this many frame heights a
/// second...
pub const MAX_PAN: f64 = 3.0;
/// ... or this much zoom a second, so it stays easy to steer.
pub const MAX_ZOOM: f64 = 16.0;
/// A new level, and the sharp render when the flight stops, fade in over this long.
pub const FADE_SECS: f32 = 0.2;
/// Tiles handed to the graphics card each frame, at most.
const UPLOADS: usize = 12;

/// A tile: (column, row) on the grid of its level, rows counting up the imaginary axis.
pub type TileKey = (i64, i64);

/// What the tiles depend on besides the view: if any of it changes, they're rendered again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FlyKey {
    /// the frame's size in pixels
    pub size: (usize, usize),
    pub style: Style,
    pub auto_order: bool,
    pub auto_max: bool,
    pub target: f64,
    /// the order and coefficients, leaving out whatever auto chooses
    pub order: usize,
    pub coefs: Coefs,
}

/// The sample spacing of a frame `h` pixels high showing `v`.
pub fn spacing(v: View, h: usize) -> f64 {
    2.0 * v.hw / (h.max(2) - 1) as f64
}

/// The plane rectangle (x0, x1, y0, y1) tile `k` covers at spacing `d`: its samples are
/// at the multiples of d, each the centre of a cell d wide.
pub fn tile_rect((tx, ty): TileKey, d: f64) -> (f64, f64, f64, f64) {
    let t = TILE as f64;
    ((tx as f64 * t - 0.5) * d, ((tx + 1) as f64 * t - 0.5) * d, (ty as f64 * t - 0.5) * d, ((ty + 1) as f64 * t - 0.5) * d)
}

/// The tile holding the point (x, y) at spacing `d`.
pub fn tile_at(x: f64, y: f64, d: f64) -> TileKey {
    let t = TILE as f64;
    (((x / d + 0.5) / t).floor() as i64, ((y / d + 0.5) / t).floor() as i64)
}

/// The tiles meeting the rectangle (x0, x1, y0, y1) at spacing `d` (none if there would be
/// absurdly many).
pub fn tiles_over((x0, x1, y0, y1): (f64, f64, f64, f64), d: f64) -> Vec<TileKey> {
    let (a, b) = (tile_at(x0, y0, d), tile_at(x1, y1, d));
    if (b.0 - a.0 + 1).saturating_mul(b.1 - a.1 + 1) > 1 << 14 {
        return Vec::new();
    }
    (a.1..=b.1).flat_map(|ty| (a.0..=b.0).map(move |tx| (tx, ty))).collect()
}

/// The plane rectangle (x0, x1, y0, y1) a `w` x `h` frame of `v` shows.
pub fn frame_rect(v: View, (w, h): (usize, usize)) -> (f64, f64, f64, f64) {
    let r = image_region(v, w, h);
    (r.re.0, r.re.1, r.im.0, r.im.1)
}

/// The sample axes of a block of tiles: columns tx0..tx1, rows ty_top down to ty_bottom.
fn block_axes((tx0, tx1, ty_top, ty_bottom): (i64, i64, i64, i64), d: f64) -> (Vec<f64>, Vec<f64>) {
    let t = TILE as i64;
    let re = (tx0 * t..tx1 * t).map(|g| g as f64 * d).collect();
    let im = (ty_bottom * t..(ty_top + 1) * t).rev().map(|g| g as f64 * d).collect();
    (re, im)
}

/// Groups tiles into a few blocks (tx0, tx1, ty_top, ty_bottom) that cover exactly them,
/// each rendered in one go.
pub fn tile_blocks(keys: &[TileKey]) -> Vec<(i64, i64, i64, i64)> {
    let (Some(x0), Some(y1)) = (keys.iter().map(|k| k.0).min(), keys.iter().map(|k| k.1).max()) else { return Vec::new() };
    let blocks = keys.iter().map(|&(tx, ty)| ((tx - x0) as usize, (y1 - ty) as usize)).collect();
    rects(blocks).into_iter().map(|(i0, i1, j0, j1)| (x0 + i0 as i64, x0 + i1 as i64, y1 - j0 as i64, y1 - (j1 as i64 - 1))).collect()
}

/// What a level searches for: exactly this, or what auto chooses for a view (`base`
/// with auto's choice, for the density `target`, choosing the order if `auto_order`,
/// otherwise the max coefficient).
#[derive(Clone, Copy, Debug)]
pub enum Want {
    Exactly(Search),
    Auto { base: Search, view: View, target: f64, auto_order: bool },
}

/// What a level's worker sends back.
enum Msg {
    /// some finished tiles (and whether they finish a batch), the samples rendered and
    /// how long that took, and the colour scale they're on
    Tiles { tiles: Vec<(TileKey, ColorImage)>, done: bool, samples: usize, secs: f64, scale: Option<Scale> },
    Failed(String),
}

/// One zoom level: tiles at one sample spacing and max coefficient.
struct Level {
    d: f64,
    /// the colour scale its tiles are on, once known
    scale: Option<Scale>,
    tiles: HashMap<TileKey, TextureHandle>,
    /// asked for and not back yet
    pending: HashSet<TileKey>,
    /// rendered and waiting to be handed to the graphics card (a few each frame)
    ready: Vec<(TileKey, ColorImage)>,
    /// batches asked for and not finished
    batches: usize,
    /// since when it's been drawn (fading in): once it first covers the screen
    shown_at: Option<Instant>,
    /// when it was made, and whether the time its first batch (all of its screen) took has
    /// been noted
    born: Instant,
    timed: bool,
    tx: Option<mpsc::Sender<Vec<TileKey>>>,
    rx: mpsc::Receiver<Msg>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Level {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Level {
    /// A level at spacing `d`, with its worker thread waiting for tiles to render. Tiles
    /// are coloured on `base`, or with `measure`, on the mean of `base` and the scale of
    /// the first block it renders (its own, if there's no `base`).
    #[allow(clippy::too_many_arguments)]
    fn new(ctx: &egui::Context, d: f64, want: Want, predictor: &Arc<Mutex<Predictor>>, style: Style, base: Option<Scale>, measure: bool, threads: usize) -> Level {
        let (tx, req) = mpsc::channel::<Vec<TileKey>>();
        let (out, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (c2, ctx2, p2) = (cancel.clone(), ctx.clone(), predictor.clone());
        std::thread::spawn(move || {
            // (auto's choice is worked out here: it can take a while for a new view)
            let search = match want {
                Want::Exactly(s) => s,
                Want::Auto { base, view, target, auto_order } => match p2.lock() {
                    Ok(mut p) => auto_search(&mut p, base, view, target, auto_order).0,
                    Err(_) => base,
                },
            };
            let plan = match Plan::new(search.order, &search.coefs, false) {
                Ok(p) => p,
                Err(e) => {
                    let _ = out.send(Msg::Failed(e));
                    return;
                }
            };
            // a transform is of a whole picture, so tiles show the picture it's taken of
            let style = style.input();
            let (mut scale, mut measure) = (base, measure || base.is_none());
            let rows = AtomicUsize::new(0);
            while let Ok(keys) = req.recv() {
                let blocks = tile_blocks(&keys);
                for (b, &blk) in blocks.iter().enumerate() {
                    let (re, im) = block_axes(blk, d);
                    let t0 = Instant::now();
                    let Some(r) = render_axes(&plan, re, im, threads, &c2, &rows) else { return };
                    let secs = t0.elapsed().as_secs_f64();
                    if measure {
                        let own = Stats::binned(&r).scale(&style);
                        scale = Some(scale.map_or(own, |s| Scale::mix(&[(s, 0.5), (own, 0.5)])));
                        measure = false;
                    }
                    let sc = scale.expect("a scale");
                    let tiles = split_tiles(&r, blk, &style, &sc);
                    if out.send(Msg::Tiles { tiles, done: b + 1 == blocks.len(), samples: r.width * r.height, secs, scale: Some(sc) }).is_err() {
                        return;
                    }
                    super::repaint_now(&ctx2);
                }
                if blocks.is_empty() {
                    let _ = out.send(Msg::Tiles { tiles: Vec::new(), done: true, samples: 0, secs: 0.0, scale: None });
                }
            }
        });
        Level { d, scale: base.filter(|_| !measure), tiles: HashMap::new(), pending: HashSet::new(), ready: Vec::new(), batches: 0, shown_at: None, born: Instant::now(), timed: !measure && base.is_some(), tx: Some(tx), rx, cancel }
    }

    /// How faded in it is (0 to 1).
    fn alpha(&self) -> f32 {
        self.shown_at.map_or(0.0, |t| (t.elapsed().as_secs_f32() / FADE_SECS).min(1.0))
    }

    fn covers(&self, x: f64, y: f64) -> bool {
        self.tiles.contains_key(&tile_at(x, y, self.d))
    }
}

/// Colours a block of tiles' render and cuts it into the tiles' images.
fn split_tiles(r: &Render, (tx0, tx1, ty_top, ty_bottom): (i64, i64, i64, i64), style: &Style, scale: &Scale) -> Vec<(TileKey, ColorImage)> {
    let mut px = vec![Color32::BLACK; r.width * r.height];
    colourise_into(r, &Stats::values(r), style, scale, &mut px, |[r, g, b]| Color32::from_rgb(r, g, b));
    let mut out = Vec::new();
    for ty in (ty_bottom..=ty_top).rev() {
        for tx in tx0..tx1 {
            let (c0, r0) = ((tx - tx0) as usize * TILE, (ty_top - ty) as usize * TILE);
            let pixels = (r0..r0 + TILE).flat_map(|j| px[j * r.width + c0..j * r.width + c0 + TILE].iter().copied()).collect();
            out.push(((tx, ty), ColorImage { size: [TILE, TILE], pixels }));
        }
    }
    out
}

/// A flight: where it is, and the tiles rendered around it.
pub struct Flight {
    pub view: View,
    /// the frame's size in pixels
    pub size: (usize, usize),
    /// whether the view it started from is in the history yet
    pub moved: bool,
    /// what the tiles were rendered with
    key: FlyKey,
    /// tiles of an earlier level first; at most two
    levels: Vec<Level>,
    /// whether the shown render matches the settings (so the first level can use its colours)
    fresh: bool,
    /// samples a second the renders manage (a running average)
    pub rate: f64,
    /// the way it's heading (unit, or zero)
    heading: (f64, f64),
    /// how fast it's zooming in (ln of the zoom a second; negative zooming out)
    pub zoom_rate: f64,
    /// how long a new level takes to render its screen (a running average), once known
    level_secs: Option<f64>,
    /// since when no key has been held
    pub still_since: Option<Instant>,
    /// how far the sharp render of a stopped flight has faded in over the tiles
    pub top_alpha: f32,
    /// the settings of the last sharp render asked for
    pub final_key: Option<FlyKey>,
    pub error: Option<String>,
    /// whether the tiles have been started again from the sharp render since it stopped
    pub rebased: bool,
    /// for auto's choices, made on the levels' threads
    predictor: Arc<Mutex<Predictor>>,
}

impl Flight {
    /// A flight from `view` (rendered with the settings `key`, which took `secs`).
    pub fn new(view: View, key: FlyKey, secs: f64) -> Flight {
        let size = key.size;
        Flight {
            view,
            size,
            moved: false,
            key,
            levels: Vec::new(),
            fresh: true,
            predictor: Arc::default(),
            rate: (size.0 * size.1) as f64 / secs.max(0.02),
            heading: (0.0, 0.0),
            zoom_rate: 0.0,
            level_secs: None,
            still_since: Some(Instant::now()),
            top_alpha: 1.0,
            final_key: Some(key),
            error: None,
            rebased: true,
        }
    }

    /// Settings changed (or the frame's size): the tiles are rendered again.
    pub fn set_key(&mut self, key: FlyKey) {
        if key != self.key {
            self.key = key;
            self.size = key.size;
            self.levels.clear();
            self.fresh = false;
            self.error = None;
        }
    }

    /// Moves to `view` at once (Back, Home, a location): the tiles start again there.
    pub fn jump(&mut self, view: View) {
        self.view = view;
        self.levels.clear();
        self.fresh = false;
    }

    /// Once the flight has stopped and the sharp render of the view is showing: starts
    /// the tiles again from it, at its pixel size, with what it was searched for and on
    /// its colour scale, so that moving off again starts from the same picture. (The
    /// tiles there are stay underneath until the new ones cover the way.)
    pub fn rebase(&mut self, ctx: &egui::Context, search: Search, style: Style, scale: Scale, threads: usize) {
        let d = spacing(self.view, self.size.1);
        if self.levels.last().is_some_and(|l| l.d == d && l.scale == Some(scale)) {
            return;
        }
        let mut l = Level::new(ctx, d, Want::Exactly(search), &self.predictor, style, Some(scale), false, threads);
        l.shown_at = Instant::now().checked_sub(std::time::Duration::from_secs(1)).or(Some(Instant::now()));
        while self.levels.len() > 1 {
            self.levels.remove(0);
        }
        self.levels.push(l);
    }

    /// The fastest speeds the renders keep up with, times `speed` percent: frame heights
    /// a second heading `dir` (up if zero), and ln of the zoom a second: `ZOOM_STEP` in
    /// the time a new level takes, once that's been timed.
    pub fn rates(&self, speed: f64, dir: (f64, f64)) -> (f64, f64) {
        let [pan, mut zoom] = max_rates(self.rate, self.size, dir);
        if let Some(t) = self.level_secs {
            zoom = (ZOOM_STEP.ln() / t.max(1e-3)).min(MAX_ZOOM.ln());
        }
        (pan * speed / 100.0, zoom * speed / 100.0)
    }

    /// How long a new level takes to render its screen: as timed, or until then, a
    /// frame's worth of samples at the rate the tiles render.
    fn level_time(&self) -> f64 {
        self.level_secs.unwrap_or((self.size.0 * self.size.1) as f64 / self.rate.max(1.0))
    }

    /// How many of a grid of points over the frame of `v` nothing drawn covers (the
    /// newest level, the older one, or `shown`, the rectangle of the last render).
    pub fn uncovered(&self, v: View, shown: Option<(f64, f64, f64, f64)>) -> usize {
        let (x0, x1, y0, y1) = frame_rect(v, self.size);
        let (nx, ny) = ((self.size.0 / 64).clamp(2, 64), (self.size.1 / 64).clamp(2, 64));
        let e = 1e-6;
        let at = |k: usize, n: usize, a: f64, b: f64| a + (b - a) * (e + (1.0 - 2.0 * e) * k as f64 / n as f64);
        let drawn: Vec<&Level> = self.levels.iter().filter(|l| l.shown_at.is_some()).collect();
        let mut n = 0;
        for j in 0..=ny {
            let y = at(j, ny, y0, y1);
            for i in 0..=nx {
                let x = at(i, nx, x0, x1);
                let in_shown = shown.is_some_and(|(a, b, c, d)| x >= a && x <= b && y >= c && y <= d);
                if !in_shown && !drawn.iter().any(|l| l.covers(x, y)) {
                    n += 1;
                }
            }
        }
        n
    }

    /// The view to move to instead of `next` from `self.view`, so that no unrendered
    /// ground comes into sight and the picture isn't magnified too far: all of the move,
    /// only its pan or only its zoom, whichever is first allowed, or none of it. `shown`
    /// is the last render's rectangle and `shown_d` its spacing.
    pub fn guard(&self, next: View, shown: Option<(f64, f64, f64, f64)>, shown_d: f64) -> View {
        let v = self.view;
        let finest = self.levels.iter().filter(|l| l.shown_at.is_some()).map(|l| l.d).fold(shown_d, f64::min);
        let here = self.uncovered(v, shown);
        let ok = |w: View| {
            let sharp = w.hw >= v.hw || spacing(w, self.size.1) * MAX_BLUR >= finest;
            let n = self.uncovered(w, shown);
            sharp && (n == 0 || n < here)
        };
        [next, View { hw: v.hw, ..next }, View { cr: v.cr, ci: v.ci, ..next }].into_iter().find(|&w| ok(w)).unwrap_or(v)
    }

    /// Notes which way it's heading (`x`, `y` as the keys give them).
    pub fn head(&mut self, x: f64, y: f64) {
        let n = x.hypot(y);
        self.heading = if n > 0.0 { (x / n, y / n) } else { (0.0, 0.0) };
    }

    /// Where the zoom will have got to by the time a level's screen is rendered, at the
    /// rate it's zooming now (no further than `MAX_BLUR` either way). Zooming out, it's
    /// twice as far: a level has to cover the screen until the next one is done, too.
    pub fn lead_view(&self) -> View {
        let secs = self.level_time() * if self.zoom_rate < 0.0 { 2.0 } else { 1.0 };
        let ahead = (self.zoom_rate * secs).clamp(-MAX_BLUR.ln(), MAX_BLUR.ln());
        View { hw: self.view.hw * (-ahead).exp(), ..self.view }
    }

    /// Picks up finished tiles. Returns whether some are still waiting to be drawn.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut any = false;
        for l in &mut self.levels {
            while let Ok(m) = l.rx.try_recv() {
                match m {
                    Msg::Tiles { tiles, done, samples, secs, scale } => {
                        l.ready.extend(tiles);
                        if scale.is_some() {
                            l.scale = scale;
                        }
                        if samples > 0 && secs > 1e-4 {
                            // (over about the last second of rendering)
                            let k = 1.0 - (-secs).exp();
                            self.rate += k * (samples as f64 / secs - self.rate);
                        }
                        if done && !l.timed {
                            l.timed = true;
                            let t = l.born.elapsed().as_secs_f64();
                            self.level_secs = Some(self.level_secs.map_or(t, |x| 0.5 * (x + t)));
                        }
                        if done {
                            l.batches = l.batches.saturating_sub(1);
                        }
                    }
                    Msg::Failed(e) => {
                        self.error = Some(e);
                        l.batches = 0;
                    }
                }
            }
        }
        // a few tiles a frame, so a whole screen of them arriving at once doesn't stall it
        let mut budget = UPLOADS;
        for l in self.levels.iter_mut().rev() {
            let n = l.ready.len().min(budget);
            for (k, img) in l.ready.drain(..n) {
                l.pending.remove(&k);
                l.tiles.insert(k, ctx.load_texture("fly tile", img, TextureOptions::LINEAR));
            }
            budget -= n;
            any |= !l.ready.is_empty();
        }
        any
    }

    /// Starts a new level when the pixel size the view will have once it's rendered (see
    /// `lead_view`) is `LEVEL_STEP` from the newest level's (once that level covers the
    /// screen), and fades in a level that has just come to cover it. `want(view)` is what
    /// to search for in a view; `shown` is the last render's colour scale and what it was
    /// searched for.
    pub fn update_levels(&mut self, ctx: &egui::Context, want: impl Fn(View) -> Want, style: Style, shown: Option<(Scale, Search)>, threads: usize) {
        let v = self.view;
        let s = spacing(v, self.size.1);
        if let Some(top) = self.levels.last_mut() {
            if top.shown_at.is_none() && tiles_over(frame_rect(v, self.size), top.d).iter().all(|k| top.tiles.contains_key(k)) {
                top.shown_at = Some(Instant::now());
            }
        }
        match self.levels.last() {
            None => {
                // the first: drawn at once, over the last render (much the same picture)
                let (base, w) = match shown.filter(|_| self.fresh) {
                    Some((scale, sr)) => (Some(scale), Want::Exactly(sr)),
                    None => (None, want(v)),
                };
                let mut l = Level::new(ctx, s, w, &self.predictor, style, base, base.is_none(), threads);
                l.shown_at = Some(Instant::now().checked_sub(std::time::Duration::from_secs(1)).unwrap_or_else(Instant::now));
                self.levels.push(l);
            }
            Some(top) => {
                // rendered for where the zoom will be when it's done
                let at = self.lead_view();
                let d = spacing(at, self.size.1);
                let ratio = top.d / d;
                if top.shown_at.is_some() && (ratio > LEVEL_STEP || ratio < 1.0 / LEVEL_STEP) {
                    let base = top.scale;
                    let l = Level::new(ctx, d, want(at), &self.predictor, style, base, true, threads);
                    while self.levels.len() > 1 {
                        self.levels.remove(0);
                    }
                    self.levels.push(l);
                }
            }
        }
    }

    /// The newest level's missing tiles around the view, most needed first: those on
    /// screen, then the ring (further ahead the way it's heading), nearest the point
    /// ahead first. Tiles inside `shown`, the last render (its rectangle and spacing), are
    /// left out when they'd be at its spacing: it's drawn under them anyway.
    fn wanted(&self, l: &Level, shown: Option<((f64, f64, f64, f64), f64)>) -> Vec<TileKey> {
        let inside = shown.filter(|s| (s.1 - l.d).abs() <= 1e-9 * l.d).map(|s| s.0);
        let v = self.view;
        let (x0, x1, y0, y1) = frame_rect(v, self.size);
        let lead = frame_rect(self.lead_view(), self.size);
        let (x0, x1, y0, y1) = (x0.min(lead.0), x1.max(lead.1), y0.min(lead.2), y1.max(lead.3));
        let (r, a) = (RING * 2.0 * v.hw, AHEAD * 2.0 * v.hw);
        let (ux, uy) = self.heading;
        let area = (x0 - r - a * (-ux).max(0.0), x1 + r + a * ux.max(0.0), y0 - r - a * (-uy).max(0.0), y1 + r + a * uy.max(0.0));
        // the point ahead: beyond the frame's leading edge (the centre when still)
        let (cx, cy) = (v.cr + ux * ((x1 - x0) / 2.0 + a), v.ci + uy * ((y1 - y0) / 2.0 + a));
        let on_screen: HashSet<TileKey> = tiles_over(lead, l.d).into_iter().collect();
        let mut keys: Vec<(bool, f64, TileKey)> = tiles_over(area, l.d)
            .into_iter()
            .filter(|k| !l.tiles.contains_key(k) && !l.pending.contains(k))
            .filter(|&k| {
                let (a, b, c, d) = tile_rect(k, l.d);
                !inside.is_some_and(|(x0, x1, y0, y1)| a >= x0 && b <= x1 && c >= y0 && d <= y1)
            })
            .map(|k| {
                let (a, b, c, d) = tile_rect(k, l.d);
                (!on_screen.contains(&k), ((a + b) / 2.0 - cx).hypot((c + d) / 2.0 - cy), k)
            })
            .collect();
        keys.sort_by(|p, q| (p.0, p.1).partial_cmp(&(q.0, q.1)).unwrap_or(std::cmp::Ordering::Equal));
        keys.into_iter().map(|k| k.2).collect()
    }

    /// Asks the newest level's worker for its next batch of tiles, keeping one batch
    /// queued behind the one rendering so it's never idle.
    pub fn request(&mut self, shown: Option<((f64, f64, f64, f64), f64)>) {
        let Some(i) = self.levels.len().checked_sub(1) else { return };
        if self.levels[i].batches >= 2 || self.error.is_some() {
            return;
        }
        let per = ((self.size.0 * self.size.1) / (4 * TILE * TILE)).max(2);
        let mut keys = self.wanted(&self.levels[i], shown);
        // a new level's first batch is all of the screen, in one go: its colour scale is
        // measured on it
        if self.levels[i].scale.is_some() {
            keys.truncate(per);
        } else {
            let (l, on) = (&self.levels[i], tiles_over(frame_rect(self.lead_view(), self.size), self.levels[i].d));
            keys.retain(|k| on.contains(k) && !l.tiles.contains_key(k));
        }
        if keys.is_empty() {
            return;
        }
        let l = &mut self.levels[i];
        if l.tx.as_ref().is_some_and(|tx| tx.send(keys.clone()).is_ok()) {
            l.pending.extend(keys);
            l.batches += 1;
        }
    }

    /// Drops tiles well away from the view.
    pub fn prune(&mut self) {
        let v = self.view;
        let (x0, x1, y0, y1) = frame_rect(v, self.size);
        let m = (RING + AHEAD) * 2.0 * v.hw;
        for l in &mut self.levels {
            l.tiles.retain(|&k, _| {
                let (a, b, c, d) = tile_rect(k, l.d);
                b > x0 - m && a < x1 + m && d > y0 - m && c < y1 + m
            });
        }
    }

    /// Whether a level is still fading in.
    pub fn fading(&self) -> bool {
        self.levels.iter().any(|l| l.shown_at.is_some() && l.alpha() < 1.0)
    }

    /// Draws the levels' tiles (the older first), `to_screen` taking plane points to the
    /// screen.
    pub fn draw(&self, painter: &Painter, to_screen: impl Fn(f64, f64) -> Pos2) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let clip = painter.clip_rect();
        for l in &self.levels {
            let alpha = l.alpha();
            if alpha <= 0.0 {
                continue;
            }
            let tint = Color32::WHITE.gamma_multiply(alpha);
            for (&k, tex) in &l.tiles {
                let (a, b, c, d) = tile_rect(k, l.d);
                let r = Rect::from_two_pos(to_screen(a, d), to_screen(b, c));
                if r.intersects(clip) {
                    painter.image(tex.id(), r, uv, tint);
                }
            }
        }
    }
}

/// The fastest speeds rendering at `rate` samples a second keeps up with, for a `w` x `h`
/// frame: frame heights a second heading `dir` (up if zero), when each frame height
/// moved brings a strip of new ground the width of the frame and its ring; and ln of the
/// zoom a second, when each `ZOOM_STEP` of zoom needs a frame's worth of new samples;
/// at most `MAX_PAN` and `MAX_ZOOM`.
pub fn max_rates(rate: f64, (w, h): (usize, usize), dir: (f64, f64)) -> [f64; 2] {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let n = dir.0.hypot(dir.1);
    let (ux, uy) = if n > 0.0 { (dir.0 / n, dir.1 / n) } else { (0.0, 1.0) };
    let ring = 2.0 * RING * h;
    let per_height = h * (ux.abs() * (h + ring) + uy.abs() * (w + ring));
    [(rate / per_height).min(MAX_PAN), (ZOOM_STEP.ln() * rate / (w * h)).min(MAX_ZOOM.ln())]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tiles sit on the lattice of multiples of the spacing: each holds its own samples,
    /// neighbours meet exactly, and blocks of tiles are rendered at the tiles' samples.
    #[test]
    fn tiles_on_the_lattice() {
        let d = 0.01;
        let t = TILE as f64;
        // the sample at 3d lies in tile (0, 0); the one at -d in tile (-1, -1)
        assert_eq!(tile_at(3.0 * d, 3.0 * d, d), (0, 0));
        assert_eq!(tile_at(-d, -d, d), (-1, -1));
        assert_eq!(tile_at(t * d, 0.0, d), (1, 0));
        let (a, b, c, e) = tile_rect((2, -1), d);
        assert!((b - a - t * d).abs() < 1e-12 && (e - c - t * d).abs() < 1e-12);
        assert!((tile_rect((3, -1), d).0 - b).abs() < 1e-12, "neighbours meet");
        // a 2 x 2 block: its axes run over the tiles' samples, top row first
        let keys = [(0, 0), (1, 0), (0, 1), (1, 1)];
        let blocks = tile_blocks(&keys);
        assert_eq!(blocks, vec![(0, 2, 1, 0)]);
        let (re, im) = block_axes(blocks[0], d);
        assert_eq!((re.len(), im.len()), (2 * TILE, 2 * TILE));
        assert!((re[0] - 0.0).abs() < 1e-15 && (re[2 * TILE - 1] - (2.0 * t - 1.0) * d).abs() < 1e-12);
        assert!((im[0] - (2.0 * t - 1.0) * d).abs() < 1e-12 && im[2 * TILE - 1].abs() < 1e-15);
        // each sample lies inside its tile's rectangle
        for (i, &x) in re.iter().enumerate() {
            let (a, b, _, _) = tile_rect(((i / TILE) as i64, 0), d);
            assert!(x > a && x < b);
        }
        // scattered tiles are still covered exactly
        let ring = [(-2, 3), (-1, 3), (0, 3), (-2, 2), (0, 2), (-2, 1), (-1, 1), (0, 1)];
        let mut got: Vec<TileKey> = tile_blocks(&ring).iter().flat_map(|&(x0, x1, top, bottom)| (bottom..=top).flat_map(move |y| (x0..x1).map(move |x| (x, y)))).collect();
        got.sort();
        let mut want = ring.to_vec();
        want.sort();
        assert_eq!(got, want);
    }

    fn flight(view: View) -> Flight {
        let key = FlyKey { size: (512, 256), style: Style::default(), auto_order: false, auto_max: false, target: 4.0, order: 2, coefs: Coefs::ints(3) };
        Flight::new(view, key, 0.1)
    }

    fn search() -> Search {
        Search { order: 2, coefs: Coefs::ints(3), width: 512, height: 256 }
    }

    /// Tiles come on screen first, then the ring, nearest the point ahead first; the view
    /// can't move onto ground nothing covers, but can once tiles are there, and can always
    /// move back; and the levels change every LEVEL_STEP of zoom, not before.
    #[test]
    fn tiles_ahead_guard_and_levels() {
        let ctx = egui::Context::default();
        let v = View { cr: 0.3, ci: 0.6, hw: 0.05 };
        let mut f = flight(v);
        f.update_levels(&ctx, |_| Want::Exactly(search()), Style::default(), None, 1);
        assert_eq!(f.levels.len(), 1);
        let d = f.levels[0].d;
        assert!((d - spacing(v, 256)).abs() < 1e-15);

        // heading right: the tiles on screen, then those to the right before those to the left
        f.head(1.0, 0.0);
        let want = f.wanted(&f.levels[0], None);
        let (x0, x1, y0, y1) = frame_rect(v, f.size);
        let on: HashSet<TileKey> = tiles_over((x0, x1, y0, y1), d).into_iter().collect();
        assert!(want[..on.len()].iter().all(|k| on.contains(k)));
        let next = tile_rect(want[on.len()], d);
        assert!(next.0 > x1 - 1e-12, "the first off screen is ahead: {next:?}");
        let ring = (RING * 2.0 * v.hw / (TILE as f64 * d)).ceil() as usize;
        assert!(want.len() > on.len() + 2 * ring);

        // nothing beyond the last render yet: moving right is held, moving back isn't
        let shown = Some(frame_rect(v, f.size));
        let right = View { cr: v.cr + 0.01, ..v };
        assert_eq!(f.guard(right, shown, d), v);
        f.view = right;
        assert_eq!(f.guard(v, shown, d), v, "back onto the last render");
        f.view = v;
        // ... nor too far in, though out a little is still allowed while it's covered
        let deep = View { hw: v.hw / 2.5, ..v };
        assert_eq!(f.guard(deep, shown, d), v);
        // with the tiles to the right rendered, it can move right
        let img = || ColorImage::new([TILE, TILE], Color32::RED);
        for k in tiles_over(frame_rect(right, f.size), d) {
            let tex = ctx.load_texture("t", img(), TextureOptions::LINEAR);
            f.levels[0].tiles.insert(k, tex);
        }
        assert_eq!(f.guard(right, shown, d), right);
        assert_eq!(f.uncovered(right, None), 0);

        // standing still, zooming in 1.2 times keeps the level; 1.3 times starts one there
        f.view = View { hw: v.hw / 1.2, ..v };
        f.update_levels(&ctx, |_| Want::Exactly(search()), Style::default(), None, 1);
        assert_eq!(f.levels.len(), 1);
        f.view = View { hw: v.hw / 1.3, ..v };
        f.update_levels(&ctx, |_| Want::Exactly(search()), Style::default(), None, 1);
        assert_eq!(f.levels.len(), 2);
        let s = spacing(f.view, 256);
        assert!((f.levels[1].d - s).abs() < 1e-12 * s);
        assert!(f.levels[1].shown_at.is_none(), "drawn once it covers the screen");

        // while zooming, a level is made for where the zoom will be once it's rendered: at
        // a 1.5 times zoom per frame's render time, 1.5 times further in, so one starts
        // although the view itself has only zoomed 1.1 times; and its screen comes first
        let mut g = flight(v);
        g.update_levels(&ctx, |_| Want::Exactly(search()), Style::default(), None, 1);
        g.view = View { hw: v.hw / 1.1, ..v };
        g.zoom_rate = 1.5f64.ln() * g.rate / (512.0 * 256.0);
        let lead = g.lead_view();
        assert!((lead.hw - g.view.hw / 1.5).abs() < 1e-12);
        g.update_levels(&ctx, |_| Want::Exactly(search()), Style::default(), None, 1);
        assert_eq!(g.levels.len(), 2);
        let d = spacing(lead, 256);
        assert!((g.levels[1].d - d).abs() < 1e-12 * d);
        let want = g.wanted(&g.levels[1], None);
        let on = tiles_over(frame_rect(lead, g.size), d);
        assert!(want[..on.len()].iter().all(|k| on.contains(k)));
        // zooming out, it's made further out, never more than MAX_BLUR
        g.zoom_rate = -100.0;
        assert!((g.lead_view().hw - g.view.hw * MAX_BLUR).abs() < 1e-12);
    }

    /// The pan speed is what the renders keep up with: each frame height moved needs a
    /// strip the frame's width plus its ring, so moving sideways across a wide frame is
    /// quicker than moving up it. Zooming by ZOOM_STEP takes a frame's worth of samples.
    #[test]
    fn speeds_follow_the_render_rate() {
        let [up, zoom] = max_rates(1e6, (1000, 500), (0.0, 1.0));
        assert!((up - 1e6 / (500.0 * 1500.0)).abs() < 1e-9);
        assert!((zoom - ZOOM_STEP.ln() * 1e6 / 5e5).abs() < 1e-9);
        let [side, _] = max_rates(1e6, (1000, 500), (-1.0, 0.0));
        assert!((side - 1e6 / (500.0 * 1000.0)).abs() < 1e-9 && side > up);
        // twice the rate, twice the speed
        assert!((max_rates(2e6, (1000, 500), (0.0, 1.0))[0] - 2.0 * up).abs() < 1e-9);
    }
}
