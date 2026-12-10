//! A video project: every setting of one video (the path, the max coefficients, the
//! colouring and the output), its file (`projects/<name>.afvideo` in the settings
//! folder), the edits made to its waypoints, and bringing in the old video maker's paths.

use super::frames::{auto_maxes, AutoInputs, Colouring, Frames, LhScale, Shape, COEF_STEPS, FPS, QUALITY};
use super::{simplest_quadratic, ZoomPath, DEFAULT_PAN};
use crate::colour::{ColourBy, Colormap, Style};
use crate::common::{complex_text, file_safe, quadratic_text, settings_dir, OldPlace, View, MAX_COEF};
use crate::density::Predictor;
use crate::engine::{CoefSet, Coefs, Plan, Region};
use crate::lines::{find_lines, stars_of, LocusPath};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const EXTENSION: &str = "afvideo";
/// "Follow line" looks for lines in a square render FOLLOW_AREA frame heights across
/// around the first waypoint (2.5 times that if it finds none), at the frame's pixel
/// size but at most FOLLOW_PIXELS across, that pass within FOLLOW_NEAR of a frame
/// height of both waypoints.
pub const FOLLOW_AREA: f64 = 1.0;
pub const FOLLOW_PIXELS: usize = 1200;
pub const FOLLOW_NEAR: f64 = 0.1;
/// The project kept when the program closes with unsaved changes.
pub const LAST_SESSION: &str = "(last session)";

/// What a video is written as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Mp4,
    Png,
    Both,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Mp4, Format::Png, Format::Both];

    pub fn name(self) -> &'static str {
        match self {
            Format::Mp4 => "MP4 video",
            Format::Png => "PNG frames",
            Format::Both => "MP4 and PNG frames",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::Png => "png",
            Format::Both => "both",
        }
    }

    pub fn mp4(self) -> bool {
        self != Format::Png
    }

    pub fn png(self) -> bool {
        self != Format::Mp4
    }
}

/// Where and how the video is written (its size and shape are in `Frames`).
#[derive(Clone, PartialEq, Debug)]
pub struct Output {
    pub format: Format,
    pub fps: u32,
    /// index into QUALITY
    pub quality: usize,
    pub folder: String,
    /// the file name, without .mp4
    pub file: String,
}

/// Every setting of one video.
#[derive(Clone, PartialEq, Debug)]
pub struct VideoProject {
    pub name: String,
    pub frames: Frames,
    /// each waypoint's label (parallel to frames.path.stops)
    pub names: Vec<String>,
    /// whether each waypoint's max coefficient is chosen automatically
    pub auto: Vec<bool>,
    /// algebraic numbers per 100 px² (of the video) that auto aims for
    pub target: f64,
    pub colouring: Colouring,
    pub output: Output,
}

impl VideoProject {
    /// A new project through `stops` (at least two), every max coefficient on auto, with
    /// the default path, rendering and output settings.
    pub fn new(name: &str, stops: Vec<(String, View)>, order: usize, coefs: Coefs, target: f64, style: Style, folder: &str) -> VideoProject {
        let n = stops.len();
        let coefs = Coefs { zero: true, ..coefs }; // 0 is always an allowed coefficient
        let (names, views): (Vec<String>, Vec<View>) = stops.into_iter().unzip();
        VideoProject {
            name: name.to_string(),
            frames: Frames {
                path: ZoomPath::new(views, 1.01),
                maxes: vec![coefs.max.clamp(1, MAX_COEF); n],
                order,
                coefs,
                fade: true,
                reuse: true,
                step: 1,
                height: 720,
                shape: Shape::Wide,
                aa: 1,
            },
            names,
            auto: vec![true; n],
            target,
            colouring: Colouring { style, ..Colouring::default() },
            output: Output { format: Format::Mp4, fps: 30, quality: 1, folder: folder.to_string(), file: name.to_string() },
        }
    }

    pub fn len(&self) -> usize {
        self.frames.path.stops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// "Start", "Finish", or the waypoint's own name.
    pub fn label(&self, i: usize) -> String {
        match i {
            0 => "Start".into(),
            _ if i + 1 == self.len() => "Finish".into(),
            _ => self.names[i].clone(),
        }
    }

    /// What the automatic max coefficients depend on.
    pub fn auto_inputs(&self) -> AutoInputs {
        let f = &self.frames;
        AutoInputs {
            stops: f.path.stops.clone(),
            auto: self.auto.clone(),
            manual: f.maxes.iter().zip(&self.auto).map(|(&m, &a)| if a { 0 } else { m }).collect(),
            flower: (0..self.len().saturating_sub(1)).map(|i| f.path.keeps_flower(i)).collect(),
            order: f.order,
            coefs: Coefs { max: 1, ..f.coefs },
            target: self.target,
            height: f.height,
            shape: f.shape,
        }
    }

    /// Sets the max coefficients of the waypoints with auto on (and those kept by the
    /// flower size); returns auto's notes.
    pub fn refresh_auto(&mut self, p: &mut Predictor) -> Vec<String> {
        let notes;
        (self.frames.maxes, notes) = auto_maxes(&self.auto_inputs(), &self.frames.maxes, p);
        notes
    }

    /// Makes the per-segment lists one shorter than the waypoints.
    fn fix_segments(&mut self) {
        let n = self.len().saturating_sub(1);
        let p = &mut self.frames.path;
        p.pan.resize(n, DEFAULT_PAN);
        p.flower.resize(n, false);
        p.line.resize(n, None);
    }

    /// Inserts a waypoint at `i` (0 < i), with its own settings, and the segment from it
    /// to the next at `pan` and `flower`, following `line`.
    #[allow(clippy::too_many_arguments)]
    fn insert(&mut self, i: usize, name: String, view: View, max: i32, auto: bool, pan: f64, flower: bool, line: Option<LocusPath>) {
        self.fix_segments();
        let f = &mut self.frames;
        f.path.stops.insert(i, view);
        // segment i - 1 keeps its speed (now to the new waypoint); the new one goes on to the next
        if i < f.path.stops.len() - 1 {
            f.path.pan.insert(i, pan);
            f.path.flower.insert(i, flower);
            f.path.line.insert(i, line);
        } else {
            f.path.pan.push(pan);
            f.path.flower.push(flower);
            f.path.line.push(line);
        }
        f.maxes.insert(i, max);
        self.names.insert(i, name);
        self.auto.insert(i, auto);
    }

    /// Adds a waypoint with `view` after waypoint `i`, with an automatic max coefficient
    /// and the default pan speed. Returns its index.
    pub fn add_after(&mut self, i: usize, name: &str, view: View) -> usize {
        let i = i.min(self.len() - 1);
        let max = self.frames.maxes[i];
        self.insert(i + 1, name.to_string(), view, max, true, DEFAULT_PAN, false, None);
        i + 1
    }

    /// Adds a waypoint in the middle of the segment after waypoint `i` (or before it, for
    /// the finish), where the video already passes: the video doesn't change until it's
    /// moved. Returns its index. A followed line is split between the two halves.
    pub fn insert_halfway(&mut self, i: usize) -> usize {
        self.fix_segments();
        let i = i.min(self.len() - 2); // segment i .. i + 1
        let p = &self.frames.path;
        let k = p.stop_frame(i) + p.steps(i) / 2;
        let (mut view, pan, flower) = (p.view(k), p.pan_speed(i), p.keeps_flower(i));
        let halves = p.follows(i).and_then(|l| l.split(p.along(k).1));
        if let Some((first, _)) = &halves {
            // exactly where the first half ends, at the line's half-width
            let (cr, ci) = first.end();
            view = View { cr, ci, hw: p.stops[i].hw };
        }
        let max = self.frames.max(k).round() as i32;
        let auto = self.auto[i] && self.auto[i + 1];
        let (first, second) = match halves {
            Some((a, b)) => (Some(a), Some(b)),
            None => (None, None),
        };
        self.frames.path.line[i] = first;
        self.insert(i + 1, format!("waypoint {}", i + 2), view, max, auto, pan, flower, second);
        i + 1
    }

    /// Removes waypoint `i` (keeping at least two). The segments either side merge, with
    /// the earlier one's pan speed and flower setting, and still follow their line if
    /// both followed the same one.
    pub fn delete(&mut self, i: usize) {
        let n = self.len();
        if n <= 2 || i >= n {
            return;
        }
        self.fix_segments();
        let f = &mut self.frames;
        if i > 0 && i < n - 1 {
            let joined = match (f.path.follows(i - 1), f.path.follows(i)) {
                (Some(a), Some(b)) => a.join(b),
                _ => None,
            };
            f.path.line[i - 1] = joined;
        }
        f.path.stops.remove(i);
        f.path.pan.remove(i.min(n - 2));
        f.path.flower.remove(i.min(n - 2));
        f.path.line.remove(i.min(n - 2));
        f.maxes.remove(i);
        self.names.remove(i);
        self.auto.remove(i);
    }

    /// Swaps waypoints `i` and `i + 1` (their views, names and max coefficients; the
    /// segments stay where they are). The segment between them runs its line backwards;
    /// the ones either side go straight.
    pub fn swap(&mut self, i: usize) {
        if i + 1 >= self.len() {
            return;
        }
        self.fix_segments();
        let f = &mut self.frames;
        f.path.stops.swap(i, i + 1);
        f.path.line[i] = f.path.line[i].as_ref().and_then(|l| l.reversed());
        for j in [i.checked_sub(1), Some(i + 1)].into_iter().flatten() {
            if let Some(l) = f.path.line.get_mut(j) {
                *l = None;
            }
        }
        f.maxes.swap(i, i + 1);
        self.names.swap(i, i + 1);
        self.auto.swap(i, i + 1);
    }

    /// Runs the whole path backwards.
    pub fn reverse(&mut self) {
        self.fix_segments();
        let f = &mut self.frames;
        f.path.stops.reverse();
        f.path.pan.reverse();
        f.path.flower.reverse();
        f.path.line.reverse();
        for l in f.path.line.iter_mut() {
            *l = l.as_ref().and_then(|l| l.reversed());
        }
        f.maxes.reverse();
        self.names.reverse();
        self.auto.reverse();
    }

    /// Replaces the waypoints with `stops` (at least two), every max coefficient on auto.
    pub fn replace_waypoints(&mut self, stops: Vec<(String, View)>) {
        let n = stops.len();
        let (names, views): (Vec<String>, Vec<View>) = stops.into_iter().unzip();
        let rate = self.frames.path.rate;
        self.frames.path = ZoomPath::new(views, rate);
        self.frames.maxes = vec![self.frames.maxes[0]; n];
        self.names = names;
        self.auto = vec![true; n];
    }

    /// Moves waypoint `i`'s centre exactly onto the simplest quadratic number within half
    /// its frame height: the centre of the largest flower there. Returns the status message.
    pub fn centre_on_flower(&mut self, i: usize) -> String {
        let v = self.frames.path.stops[i];
        match simplest_quadratic(v.cr, v.ci, v.hw / 2.0, 1_000_000) {
            Some((abc, re, im)) => {
                self.frames.path.stops[i] = View { cr: re, ci: im, ..v };
                format!("Waypoint {} centred on {}, a root of {}", i + 1, complex_text(re, im), quadratic_text(abc))
            }
            None => format!("No quadratic number near waypoint {} (it's too close to the real axis?)", i + 1),
        }
    }

    /// The line of stars for segment i (from waypoint i) to follow: of the lines found in
    /// a render around waypoint i (a square FOLLOW_AREA frame heights across, at its max
    /// coefficient) that pass within FOLLOW_NEAR of a frame height of it, the nearest one
    /// heading most nearly along `heading` (a direction on the plane), followed for
    /// `length` (see `line_length`). About as slow as rendering one frame, so the app runs
    /// it in the background; `cancel` stops it.
    pub fn find_follow(&self, i: usize, heading: (f64, f64), length: f64, threads: usize, cancel: &AtomicBool) -> Result<LocusPath, String> {
        let f = &self.frames;
        if i + 1 >= self.len() {
            return Err("no segment there".into());
        }
        let a = f.path.stops[i];
        let plan = Plan::new(f.order, &Coefs { max: f.maxes[i].clamp(1, MAX_COEF), ..f.coefs }, false)?;
        let tol = 2.0 * FOLLOW_NEAR * a.hw;
        let hl = heading.0.hypot(heading.1);
        // At the frame's own pixel size, which the max coefficient suits: lines show where
        // there are a few stars per hundred pixels. A wider patch if a small one doesn't
        // hold enough stars to show the line.
        let px = 2.0 * a.hw / f.height.max(16) as f64;
        for grow in [1.0, 2.5] {
            let r = grow * FOLLOW_AREA * a.hw; // FOLLOW_AREA frame heights across, grown
            let w = ((2.0 * r / px).round() as usize).clamp(64, FOLLOW_PIXELS);
            let render = crate::engine::render(&plan, &Region::square(a.cr, a.ci, r, w), threads, cancel, &AtomicUsize::new(0)).ok_or("stopped")?;
            let px = 2.0 * r / (w - 1) as f64;
            let view = (a.cr - r, a.cr + r, a.ci - r, a.ci + r);
            let lines = find_lines(&stars_of(&render), view, px, 0.75, 3.0, 8, 24);
            // (score, line, sample, which way): near, and heading the way asked
            let mut best: Option<(f64, usize, usize, bool)> = None;
            for (n, l) in lines.iter().enumerate() {
                let Some((k, d)) = l.nearest_sample((a.cr, a.ci)) else { continue };
                if d > tol {
                    continue;
                }
                let h = l.heading(k);
                let cos = if hl > 0.0 { (h.0 * heading.0 + h.1 * heading.1) / (h.0.hypot(h.1) * hl).max(f64::MIN_POSITIVE) } else { 1.0 };
                for (up, c) in [(true, cos), (false, -cos)] {
                    let score = c - 2.0 * d / tol;
                    if best.is_none_or(|b| score > b.0) {
                        best = Some((score, n, k, up));
                    }
                }
            }
            if let Some((_, n, k, up)) = best {
                return lines[n].stretch(k, up, length).ok_or_else(|| format!("The line of stars at waypoint {} can't be followed from there", i + 1));
            }
        }
        Err(format!("No line of stars passes through waypoint {} (put it on one: in the explorer, 📐 Lines, then right-click → Centre on the line here)", i + 1))
    }

    /// Segment i's length in seconds.
    pub fn seconds(&self, i: usize) -> f64 {
        self.frames.path.steps(i) as f64 / self.output.fps.max(1) as f64
    }

    /// How far along a line (on the plane) a pan from waypoint i goes in `seconds`, at
    /// segment i's speed and waypoint i's half-width.
    pub fn line_length(&self, i: usize, seconds: f64) -> f64 {
        let p = &self.frames.path;
        let steps = (seconds * self.output.fps.max(1) as f64).round().max(1.0);
        // (half a frame short: the segment takes the whole number of frames above, so it
        // comes out as asked whatever the rounding)
        (steps - 0.5) * p.pan_speed(i) * 2.0 * p.stops[i].hw
    }

    /// Makes segment i, which follows a line, `seconds` long at its speed: waypoint i + 1
    /// moves along the line to where that ends. False (and nothing changed) if it can't.
    pub fn set_line_seconds(&mut self, i: usize, seconds: f64) -> bool {
        let length = self.line_length(i, seconds);
        match self.frames.path.follows(i).and_then(|l| l.with_length(length)) {
            Some(l) => {
                self.set_follow(i, Some(l));
                true
            }
            None => false,
        }
    }

    /// Makes segment i follow `line` (from `find_follow`): waypoint i moves exactly onto
    /// its start (unless the line before placed it), and waypoint i + 1 is where it ends,
    /// at waypoint i's half-width (the video pans along the line without zooming). With
    /// None, it goes straight again. Returns the status message.
    pub fn set_follow(&mut self, i: usize, line: Option<LocusPath>) -> String {
        self.fix_segments();
        if i + 1 >= self.len() {
            return String::new();
        }
        let placed = self.placed_by_line(i);
        let p = &mut self.frames.path;
        let Some(l) = line else {
            p.line[i] = None;
            return format!("The pan from waypoint {} to {} goes straight", i + 1, i + 2);
        };
        let ((a, b), (c, d)) = (l.start(), l.end());
        let hw = p.stops[i].hw;
        if !placed {
            p.stops[i] = View { cr: a, ci: b, hw };
        }
        p.stops[i + 1] = View { cr: c, ci: d, hw };
        let msg = format!("The pan from waypoint {} follows a line of stars (the roots of {})", i + 1, l.pencil.text());
        p.line[i] = Some(l);
        msg
    }

    /// Whether waypoint i is placed by the line the pan to it follows.
    pub fn placed_by_line(&self, i: usize) -> bool {
        i > 0 && self.frames.path.follows(i - 1).is_some()
    }

    /// Makes segment i carry on along the line segment i − 1 follows, the same way, for
    /// `seconds`. False (and nothing changed) if segment i − 1 follows no line or it
    /// can't be followed further.
    pub fn continue_line(&mut self, i: usize, seconds: f64) -> bool {
        let length = self.line_length(i, seconds);
        match i.checked_sub(1).and_then(|j| self.frames.path.follows(j)).and_then(|l| l.continued(length)) {
            Some(l) => {
                self.set_follow(i, Some(l));
                true
            }
            None => false,
        }
    }

    /// Puts the waypoints back at the ends of the lines followed, after an edit. A run of
    /// segments following lines is one line carried on: each after the first starts where
    /// the one before ends. `before` is each segment's length in seconds before the edit,
    /// which each keeps. Returns the first segment whose start (the start of a run) has
    /// moved off its line, which needs `find_follow` from there, and notes on any that
    /// had to go straight.
    pub fn tidy_lines(&mut self, before: &[f64]) -> (Option<usize>, Vec<String>) {
        self.fix_segments();
        let mut notes = Vec::new();
        for i in 0..self.len().saturating_sub(1) {
            let Some(l) = self.frames.path.follows(i).cloned() else { continue };
            let a = self.frames.path.stops[i];
            let secs = before.get(i).copied().unwrap_or_else(|| self.seconds(i));
            // (allowing for rounding: the same root, found twice)
            let tol = 1e-9 * a.hw + 1e-14 * a.cr.hypot(a.ci);
            match i.checked_sub(1).and_then(|j| self.frames.path.follows(j)).cloned() {
                Some(prev) => {
                    if !prev.carries_on(&l, tol) {
                        if !self.continue_line(i, secs) {
                            self.set_follow(i, None);
                            notes.push(format!("The line can't be followed on from waypoint {}: the pan from it goes straight", i + 1));
                        }
                        continue;
                    }
                }
                None => {
                    let s = l.start();
                    if (a.cr - s.0).hypot(a.ci - s.1) > tol {
                        return (Some(i), notes);
                    }
                }
            }
            let (b, e) = (self.frames.path.stops[i + 1], l.end());
            if (b.hw != a.hw || (b.cr - e.0).hypot(b.ci - e.1) > tol) && !self.set_line_seconds(i, secs) {
                self.set_follow(i, None);
                notes.push(format!("The line can't be followed on from waypoint {}: the pan from it goes straight", i + 1));
            }
        }
        (None, notes)
    }

    /// How far waypoint j is from the ends of the lines it starts or ends a segment on,
    /// in frame heights (the larger, if two); 0 if none.
    pub fn off_line(&self, j: usize) -> f64 {
        let p = &self.frames.path;
        let v = p.stops[j];
        let gap = |z: (f64, f64)| (v.cr - z.0).hypot(v.ci - z.1) / (2.0 * v.hw);
        let before = j.checked_sub(1).and_then(|i| p.follows(i)).map_or(0.0, |l| gap(l.end()));
        let after = p.follows(j).map_or(0.0, |l| gap(l.start()));
        before.max(after)
    }

    /// The settings as `key<tab>value` lines, a `wp` line per waypoint.
    pub fn to_text(&self) -> String {
        let (f, s, o) = (&self.frames, &self.colouring.style, &self.output);
        let mut t = String::from("# Algebraic Fractals video project\nversion\t1\n");
        let mut kv = |k: &str, v: String| t += &format!("{k}\t{v}\n");
        kv("name", one_line(&self.name));
        kv("rate", f.path.rate.to_string());
        let mut wps = String::new();
        for i in 0..self.len() {
            let v = f.path.stops[i];
            wps += &format!(
                "wp\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                one_line(&self.names[i]),
                v.cr,
                v.ci,
                v.hw,
                f.maxes[i],
                self.auto[i] as u8,
                f.path.pan_speed(i),
                f.path.keeps_flower(i) as u8,
                f.path.follows(i).map_or(String::new(), |l| l.to_text())
            );
        }
        kv("order", f.order.to_string());
        kv("set", f.coefs.set.name().into());
        kv("zero", (f.coefs.zero as u8).to_string());
        kv("zero_root", (f.coefs.zero_root as u8).to_string());
        kv("no_orbs", (f.coefs.no_orbs as u8).to_string());
        kv("target", self.target.to_string());
        kv("reuse", (f.reuse as u8).to_string());
        kv("step", f.step.to_string());
        kv("fade", (f.fade as u8).to_string());
        kv("colour_by", s.by.short().into());
        kv("colormap", s.cmap.name().into());
        for (k, v) in [
            ("n", s.n),
            ("high", s.high),
            ("low", s.low),
            ("gamma", s.gamma),
            ("cycles", s.cycles),
            ("shift", s.shift),
            ("brightness", s.brightness),
            ("contrast", s.contrast),
            ("saturation", s.saturation),
        ] {
            kv(k, v.to_string());
        }
        for (k, v) in [("invert", s.invert), ("shade", s.shade), ("log_poly", s.log_poly), ("smooth", s.smooth), ("steady", self.colouring.steady), ("number_line", self.colouring.number_line)] {
            kv(k, (v as u8).to_string());
        }
        kv(
            "lh_scale",
            match self.colouring.lh {
                LhScale::Each => "each".into(),
                LhScale::Waypoints => "waypoints".into(),
                LhScale::Fixed(lo, hi) => format!("{lo},{hi}"),
            },
        );
        kv("format", o.format.short().into());
        kv("shape", f.shape.short().into());
        kv("height", f.height.to_string());
        kv("smoothing", f.aa.to_string());
        kv("fps", o.fps.to_string());
        kv("quality", QUALITY[o.quality].0.into());
        kv("folder", one_line(&o.folder));
        kv("file", one_line(&o.file));
        t + &wps
    }

    /// Reads a project file. Unknown keys are ignored, and missing ones take the defaults
    /// (with the videos folder `folder`).
    pub fn from_text(text: &str, folder: &str) -> Result<VideoProject, String> {
        let (mut wps, mut kv) = (Vec::new(), HashMap::new());
        for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            match line.split_once('\t') {
                Some(("wp", rest)) => {
                    let f: Vec<&str> = rest.split('\t').collect();
                    let num = |i: usize| f.get(i).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite());
                    let view = match (num(1), num(2), num(3)) {
                        (Some(cr), Some(ci), Some(hw)) if hw > 0.0 => View { cr, ci, hw },
                        _ => return Err("a waypoint line couldn't be read".into()),
                    };
                    let max = num(4).map_or(12, |m| (m as i32).clamp(1, MAX_COEF));
                    let auto = num(5).is_none_or(|a| a != 0.0);
                    let pan = num(6).filter(|p| *p > 0.0).map_or(DEFAULT_PAN, |p| p.clamp(1e-4, 0.5));
                    let flower = num(7).is_some_and(|v| v != 0.0);
                    let line = f.get(8).and_then(|t| LocusPath::from_text(t));
                    wps.push((f[0].to_string(), view, max, auto, pan, flower, line));
                }
                Some((key, value)) => {
                    kv.insert(key.trim().to_string(), value.trim().to_string());
                }
                None => {}
            }
        }
        if wps.len() < 2 {
            return Err("a video needs at least two waypoints".into());
        }
        let get = |k: &str| kv.get(k).map(String::as_str);
        let num = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let flag = |k: &str, d: bool| num(k).map_or(d, |v| v != 0.0);
        let d = Style::default();
        let style = Style {
            by: get("colour_by").and_then(|t| ColourBy::ALL.into_iter().find(|b| b.short() == t)).unwrap_or(d.by),
            cmap: get("colormap").and_then(|t| Colormap::ALL.into_iter().find(|c| c.name() == t)).unwrap_or(d.cmap),
            n: num("n").map_or(d.n, |v| v.clamp(0.05, 5.0)),
            high: num("high").map_or(d.high, |v| v.clamp(90.0, 100.0)),
            low: num("low").map_or(d.low, |v| v.clamp(0.0, 100.0)),
            gamma: num("gamma").map_or(d.gamma, |v| v.clamp(0.1, 10.0)),
            cycles: num("cycles").map_or(d.cycles, |v| v.clamp(1.0, 50.0)),
            shift: num("shift").map_or(d.shift, |v| v.clamp(0.0, 1.0)),
            brightness: num("brightness").map_or(d.brightness, |v| v.clamp(-0.5, 0.5)),
            contrast: num("contrast").map_or(d.contrast, |v| v.clamp(0.0, 4.0)),
            saturation: num("saturation").map_or(d.saturation, |v| v.clamp(0.0, 3.0)),
            invert: flag("invert", d.invert),
            shade: flag("shade", d.shade),
            log_poly: flag("log_poly", d.log_poly),
            smooth: flag("smooth", d.smooth),
        };
        let lh = match get("lh_scale") {
            Some("each") => LhScale::Each,
            Some(v) => match v.split_once(',').map(|(a, b)| (a.trim().parse::<f64>(), b.trim().parse::<f64>())) {
                Some((Ok(lo), Ok(hi))) if lo.is_finite() && hi.is_finite() => LhScale::Fixed(lo, hi),
                _ => LhScale::Waypoints,
            },
            None => LhScale::Waypoints,
        };
        let name = get("name").unwrap_or("my zoom").to_string();
        let n = wps.len();
        let path = ZoomPath {
            stops: wps.iter().map(|w| w.1).collect(),
            rate: num("rate").map_or(1.01, |r| r.clamp(1.001, 4.0)),
            pan: wps[..n - 1].iter().map(|w| w.4).collect(),
            flower: wps[..n - 1].iter().map(|w| w.5).collect(),
            line: wps[..n - 1].iter().map(|w| w.6.clone()).collect(),
        };
        let aa = num("smoothing").map_or(1, |v| (v as usize).clamp(1, 3));
        let shape = get("shape").and_then(|t| Shape::ALL.into_iter().find(|s| s.short() == t)).unwrap_or(Shape::Wide);
        Ok(VideoProject {
            frames: Frames {
                path,
                maxes: wps.iter().map(|w| w.2).collect(),
                order: num("order").map_or(3, |o| (o as usize).clamp(1, 16)),
                coefs: Coefs {
                    set: get("set").and_then(|t| CoefSet::ALL.into_iter().find(|s| s.name() == t)).unwrap_or(CoefSet::Ints),
                    max: wps[0].2,
                    zero: true, // (always allowed now; older files may say otherwise)
                    zero_root: flag("zero_root", true),
                    no_orbs: flag("no_orbs", false),
                },
                fade: flag("fade", true),
                reuse: flag("reuse", true),
                step: num("step").map_or(1, |v| (v.max(0.0) as usize).min(COEF_STEPS.len() - 1)),
                height: shape.fit(num("height").map_or(720, |h| h as usize)),
                shape,
                aa,
            },
            names: wps.iter().map(|w| w.0.clone()).collect(),
            auto: wps.iter().map(|w| w.3).collect(),
            target: num("target").map_or(4.0, |t| t.clamp(0.01, 1000.0)),
            colouring: Colouring { style, steady: flag("steady", false), lh, number_line: flag("number_line", false) },
            output: Output {
                format: get("format").and_then(|t| Format::ALL.into_iter().find(|f| f.short() == t)).unwrap_or(Format::Mp4),
                fps: num("fps").map(|f| f as u32).filter(|f| FPS.contains(f)).unwrap_or(30),
                quality: get("quality").and_then(|t| QUALITY.iter().position(|q| q.0 == t)).unwrap_or(1),
                folder: get("folder").filter(|f| !f.is_empty()).unwrap_or(folder).to_string(),
                file: get("file").filter(|f| !f.is_empty()).unwrap_or(&name).to_string(),
            },
            name,
        })
    }

    /// A project from the old video maker's saved path (a .path file), named `name`: the
    /// waypoints and the path's settings, the start's colouring for the whole video, and
    /// the default output.
    pub fn from_old_path(text: &str, name: &str, folder: &str) -> Result<VideoProject, String> {
        let (mut wps, mut kv) = (Vec::new(), HashMap::new());
        for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            match line.split_once('\t') {
                Some(("wp", rest)) => {
                    let mut parts = rest.splitn(3, '\t');
                    let (auto, pan, place) = (parts.next(), parts.next(), parts.next());
                    let place = place.and_then(OldPlace::from_line).ok_or("a waypoint line couldn't be read")?;
                    let pan = pan.and_then(|p| p.trim().parse::<f64>().ok()).filter(|p| *p > 0.0).unwrap_or(DEFAULT_PAN);
                    wps.push((auto.map(str::trim) == Some("1"), pan, place));
                }
                Some((key, value)) => {
                    kv.insert(key.trim().to_string(), value.trim().to_string());
                }
                None => {}
            }
        }
        if wps.len() < 2 {
            return Err("a path needs at least two waypoints".into());
        }
        let num = |k: &str| kv.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let mut flower: Vec<bool> = kv.get("flower").map_or(Vec::new(), |v| v.split(',').map(|f| f.trim() == "1").collect());
        flower.resize(wps.len() - 1, false);
        let first = &wps[0].2;
        let stops = wps.iter().enumerate().map(|(i, w)| (format!("waypoint {}", i + 1), w.2.view)).collect();
        let mut p = VideoProject::new(name, stops, first.order, first.coefs, num("target").map_or(4.0, |t| t.clamp(0.01, 1000.0)), first.style, folder);
        let f = &mut p.frames;
        f.path.rate = num("rate").map_or(1.01, |r| r.clamp(1.001, 4.0));
        f.path.pan = wps[..wps.len() - 1].iter().map(|w| w.1).collect();
        f.path.flower = flower;
        f.maxes = wps.iter().map(|w| w.2.coefs.max).collect();
        f.fade = num("fade").is_none_or(|v| v != 0.0);
        f.reuse = num("reuse").is_none_or(|v| v != 0.0);
        f.step = num("step").map_or(1, |v| (v.max(0.0) as usize).min(COEF_STEPS.len() - 1));
        p.auto = wps.iter().map(|w| w.0).collect();
        p.colouring.steady = num("hold").is_some_and(|v| v != 0.0);
        Ok(p)
    }
}

fn one_line(s: &str) -> String {
    s.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect()
}

/// Saved projects live in a "projects" folder in the settings folder.
pub fn projects_dir() -> PathBuf {
    settings_dir().join("projects")
}

pub fn project_file(name: &str) -> PathBuf {
    projects_dir().join(format!("{}.{EXTENSION}", file_safe(name)))
}

/// The old video maker's saved paths.
pub fn old_paths_dir() -> PathBuf {
    settings_dir().join("paths")
}

/// The names (file stems) of the files in `dir` with extension `ext`, alphabetically.
fn names_in(dir: PathBuf, ext: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == ext))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// The saved projects, alphabetically, with the last session's first.
pub fn saved_projects() -> Vec<String> {
    let mut names = names_in(projects_dir(), EXTENSION);
    if let Some(i) = names.iter().position(|n| n == LAST_SESSION) {
        let last = names.remove(i);
        names.insert(0, last);
    }
    names
}

/// The old video maker's saved paths, alphabetically.
pub fn old_paths() -> Vec<String> {
    names_in(old_paths_dir(), "path")
}

pub fn save_project(p: &VideoProject, as_name: &str) -> Result<PathBuf, String> {
    let file = project_file(as_name);
    let named = VideoProject { name: as_name.to_string(), ..p.clone() };
    std::fs::create_dir_all(projects_dir())
        .and_then(|_| std::fs::write(&file, named.to_text()))
        .map_err(|e| format!("could not save {}: {e}", file.display()))?;
    Ok(file)
}

/// Opens a saved project by name, or a project file by its path.
pub fn open_project(name_or_file: &str, folder: &str) -> Result<VideoProject, String> {
    let file = if name_or_file.ends_with(&format!(".{EXTENSION}")) { PathBuf::from(name_or_file) } else { project_file(name_or_file) };
    let text = std::fs::read_to_string(&file).map_err(|e| format!("could not open {}: {e}", file.display()))?;
    VideoProject::from_text(&text, folder)
}

pub fn open_old_path(name: &str, folder: &str) -> Result<VideoProject, String> {
    let file = old_paths_dir().join(format!("{name}.path"));
    let text = std::fs::read_to_string(&file).map_err(|e| format!("could not open {}: {e}", file.display()))?;
    VideoProject::from_old_path(&text, name, folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> VideoProject {
        let stops = vec![
            ("start".to_string(), View::HOME),
            ("arm".to_string(), View { cr: 0.1, ci: -0.3, hw: 1e-5 }),
            ("finish".to_string(), View { cr: 1.0 / 3.0, ci: 2f64.sqrt() / 3.0, hw: 0.002 }),
        ];
        let coefs = Coefs { set: CoefSet::Primes, max: 6, zero: true, zero_root: false, no_orbs: true };
        let mut p = VideoProject::new("dive", stops, 4, coefs, 3.5, Style::default(), "C:\\videos");
        p.frames.path.rate = 1.015;
        p.frames.path.pan = vec![0.02, 0.005];
        p.frames.path.flower = vec![false, true];
        let th = std::f64::consts::TAU / 5.0;
        let circle = crate::lines::Pencil { p: vec![1, 1, 1, 1, 1], q: vec![1, 0, 0, 0, 1] };
        p.frames.path.line = vec![None, LocusPath::new(circle, 0.0, (th.cos(), th.sin()), 0.3)];
        p.frames.maxes = vec![6, 40, 155];
        p.auto = vec![true, false, true];
        (p.frames.fade, p.frames.step, p.frames.height, p.frames.shape, p.frames.aa) = (false, 2, 1080, Shape::Square, 2);
        p.colouring = Colouring {
            style: Style { by: ColourBy::Height, cmap: Colormap::Magma, n: 2.5, gamma: 1.7, low: 20.0, high: 99.0, log_poly: true, smooth: false, ..Style::default() },
            steady: true,
            lh: LhScale::Fixed(3.0, 1840.0),
            number_line: true,
        };
        p.output = Output { format: Format::Both, fps: 60, quality: 3, folder: "D:\\out".into(), file: "deep dive".into() };
        p
    }

    /// A project reads back exactly, with every setting changed from its default.
    #[test]
    fn project_file_round_trip() {
        let p = sample();
        let text = p.to_text();
        assert_eq!(VideoProject::from_text(&text, "x").unwrap(), p, "{text}");
        assert!(VideoProject::from_text("rate\t1.02\n", "x").is_err());
        // missing settings take their defaults; unknown ones are ignored
        let bare = "wp\ta\t0\t0\t2\t6\t1\t0.01\t0\nwp\tb\t0.3\t0.4\t0.01\t40\t1\t0.01\t0\nsomething\tnew\n";
        let q = VideoProject::from_text(bare, "C:\\videos").unwrap();
        assert_eq!((q.frames.order, q.frames.height, q.output.fps, q.output.folder.as_str()), (3, 720, 30, "C:\\videos"));
        assert_eq!(q.colouring, Colouring::default());
    }

    /// The old video maker's paths come in with their settings and the start's colouring.
    #[test]
    fn old_paths_come_in() {
        let place = |name: &str, v: View, max: i32, by: &str| {
            format!("{name}\t{}\t{}\t{}\t4\tprimes\t1\t{max}\t0\t{by}\t2\t99\tinferno\t0\t1\t1", v.cr, v.ci, v.hw)
        };
        let (a, b) = (View::HOME, View { cr: 0.3, ci: 0.4, hw: 1e-4 });
        let text = format!(
            "# old\nrate\t1.02\ntarget\t6\nfade\t0\nreuse\t1\nstep\t2\nhold\t1\nwork\t20000\nflower\t1\nwp\t0\t0.03\t{}\nwp\t1\t0.01\t{}\n",
            place("waypoint 1", a, 8, "log"),
            place("waypoint 2", b, 90, "pow")
        );
        let p = VideoProject::from_old_path(&text, "old one", "C:\\v").unwrap();
        assert_eq!(p.frames.path.stops, vec![a, b]);
        assert_eq!((p.frames.path.rate, p.frames.path.pan.clone(), p.frames.path.flower.clone()), (1.02, vec![0.03], vec![true]));
        assert_eq!((p.frames.maxes.clone(), p.auto.clone(), p.frames.order, p.frames.coefs.set), (vec![8, 90], vec![false, true], 4, CoefSet::Primes));
        assert_eq!((p.target, p.frames.fade, p.frames.step, p.colouring.steady), (6.0, false, 2, true));
        assert_eq!((p.colouring.style.by, p.colouring.style.cmap), (ColourBy::Log, Colormap::Inferno), "the start's colouring");
        assert_eq!((p.name.as_str(), p.output.file.as_str()), ("old one", "old one"));
    }

    /// A .path file written by the old video maker opens.
    #[test]
    fn old_path_file() {
        let p = VideoProject::from_old_path(include_str!("../../tests/data/old.path"), "old", "C:\\v").unwrap();
        assert_eq!((p.len(), p.frames.maxes.clone(), p.colouring.style.cmap), (2, vec![6, 120], Colormap::Magma));
        assert_eq!(p.frames.path.stops[1].hw, 0.002);
    }

    /// "Follow line" finds a field line of the user's "lines not following" flower (a
    /// root of 12x² − 7x + 5) through two waypoints on it, puts both exactly on it, and
    /// the video then stays on it; halving the segment splits the line and deleting the
    /// middle waypoint joins it again.
    #[test]
    fn follows_lines() {
        use crate::lines::find_lines;
        let beta = (7.0 / 24.0, (5.0f64 / 12.0 - 49.0 / 576.0).sqrt());
        let (hw, m) = (1.25e-3, 40);
        // a line near the flower, and two points along it
        let plan = Plan::new(4, &Coefs::ints(m), false).unwrap();
        let r = crate::engine::render(&plan, &Region::square(beta.0, beta.1, 5e-4, 200), 4, &AtomicBool::new(false), &AtomicUsize::new(0)).unwrap();
        let px = 1e-3 / 199.0;
        let lines = find_lines(&stars_of(&r), (beta.0 - 5e-4, beta.0 + 5e-4, beta.1 - 5e-4, beta.1 + 5e-4), px, 0.75, 3.0, 8, 24);
        let (s, e) = lines[0].parts[0];
        let (a, b) = (lines[0].points[s + (e - s) * 2 / 5].1, lines[0].points[s + (e - s) * 3 / 5].1);
        let stops = vec![
            ("a".to_string(), View { cr: a.0 + 1e-5, ci: a.1, hw }),
            ("b".to_string(), View { cr: b.0, ci: b.1 - 1e-5, hw }),
        ];
        let mut p = VideoProject::new("field line", stops, 4, Coefs::ints(m), 4.0, Style::default(), "C:\\videos");
        p.frames.maxes = vec![m, m];
        // from the start, heading towards the finish, for as long as the straight pan took
        let (s0, s1) = (p.frames.path.stops[0], p.frames.path.stops[1]);
        let length = p.line_length(0, p.seconds(0));
        let path = p.find_follow(0, (s1.cr - s0.cr, s1.ci - s0.ci), length, 4, &AtomicBool::new(false)).unwrap();
        assert!((path.length() - length).abs() < 1e-3 * length, "{} {length}", path.length());
        assert!((path.start().0 - a.0).hypot(path.start().1 - a.1) < 0.25 * hw);
        let msg = p.set_follow(0, Some(path.clone()));
        assert!(msg.contains("follows a line of stars"), "{msg}");
        assert_eq!(p.frames.path.stops[0].cr, path.start().0);
        assert_eq!(p.frames.path.stops[1].ci, path.end().1);
        assert_eq!(p.off_line(0), 0.0);
        // the finish heads the way of the old one
        let (e, f) = (p.frames.path.stops[1], path.start());
        assert!((e.cr - f.0) * (b.0 - a.0) + (e.ci - f.1) * (b.1 - a.1) > 0.0);
        // as long as asked: the finish moves along the line, at the start's half-width
        let mut q = p.clone();
        assert!(q.set_line_seconds(0, 2.0));
        assert_eq!(q.frames.path.steps(0), 2 * q.output.fps as usize);
        assert_eq!(q.frames.path.stops[1].hw, q.frames.path.stops[0].hw);
        assert_eq!(q.frames.path.stops[0], p.frames.path.stops[0]);
        let l = q.frames.path.follows(0).unwrap();
        assert_eq!((q.frames.path.stops[1].cr, q.frames.path.stops[1].ci), l.end());
        // Waypoints inserted along it (to see where the video goes): the halves are one
        // line carried on, and putting the waypoints back on the lines changes nothing (it
        // used to move the middle one back and forth for ever).
        let seconds = |p: &VideoProject| (0..p.len() - 1).map(|j| p.seconds(j)).collect::<Vec<f64>>();
        assert_eq!(q.insert_halfway(0), 1);
        let settled = q.clone();
        assert_eq!(q.tidy_lines(&seconds(&q)), (None, vec![]));
        assert_eq!(q, settled);
        let (h0, h1) = (q.frames.path.follows(0).unwrap(), q.frames.path.follows(1).unwrap());
        assert!(h0.carries_on(h1, 1e-12));
        assert_eq!((q.frames.path.stops[1].cr, q.frames.path.stops[1].ci), h0.end());
        // lengthening the first half moves the middle waypoint along, and the second half
        // carries on from it, keeping its own length
        let before = seconds(&q);
        assert!(q.set_line_seconds(0, 3.0));
        assert_eq!(q.tidy_lines(&before), (None, vec![]));
        assert_eq!(q.frames.path.steps(0), 3 * q.output.fps as usize);
        assert_eq!(q.seconds(1), before[1]);
        let (h0, h1) = (q.frames.path.follows(0).unwrap(), q.frames.path.follows(1).unwrap());
        assert!(h0.carries_on(h1, 1e-12));
        let end = q.frames.path.stops[2];
        assert_eq!((end.cr, end.ci), h1.end());
        let settled = q.clone();
        assert_eq!(q.tidy_lines(&seconds(&q)), (None, vec![]));
        assert_eq!(q, settled);
        // ticking follow line after the end of a line carries it on, without a render
        q.add_after(2, "on", View { cr: end.cr + 3.0 * hw, ..end });
        assert!(q.continue_line(2, 1.0));
        assert!(q.frames.path.follows(1).unwrap().carries_on(q.frames.path.follows(2).unwrap(), 1e-12));
        assert_eq!(q.frames.path.steps(2), q.output.fps as usize);
        // moving the start of the run: it has to look for the line again from there
        q.frames.path.stops[0].cr += 0.01 * hw;
        assert_eq!(q.tidy_lines(&seconds(&q)).0, Some(0));
        // every frame's centre is on the line
        for k in 0..p.frames.count() {
            let v = p.frames.path.view(k);
            let q = path.project((v.cr, v.ci));
            assert!((v.cr - q.0).hypot(v.ci - q.1) < 1e-4 * hw, "frame {k}"); // (a 20th of a pixel at 1080p)
        }
        let frames = p.frames.count();
        let i = p.insert_halfway(0);
        assert!(p.frames.path.line.iter().all(|l| l.is_some()) && i == 1);
        assert!(p.frames.count().abs_diff(frames) <= 2);
        p.delete(1);
        assert_eq!(p.frames.path.line, vec![Some(path.clone())]);
        // reversed, it runs the other way along the same curve
        p.reverse();
        let back = p.frames.path.follows(0).unwrap();
        assert!((back.start().0 - path.end().0).abs() < 1e-15 && (back.end().1 - path.start().1).abs() < 1e-15);
        p.reverse();
        // moved off the line afterwards: the path still ends at the waypoint
        p.frames.path.stops[1].ci += 0.5 * hw;
        assert!((p.off_line(1) - 0.25).abs() < 1e-9, "{}", p.off_line(1));
        let end = p.frames.path.view(p.frames.count() - 1);
        assert_eq!(end.ci, p.frames.path.stops[1].ci);
        // straight again; and a waypoint in the flower's empty middle is on no line
        p.set_follow(0, None);
        assert_eq!(p.frames.path.follows(0), None);
        p.frames.path.stops[0] = View { cr: beta.0, ci: beta.1 + 2e-6, hw: 2e-6 };
        assert!(p.find_follow(0, (1.0, 0.0), 1e-6, 4, &AtomicBool::new(false)).is_err());
    }

    /// Waypoint edits keep the parallel lists in step.
    #[test]
    fn waypoint_edits() {
        let mut p = sample();
        let frames = p.frames.count();
        // halfway along the first segment: the video doesn't change
        let i = p.insert_halfway(0);
        assert_eq!((i, p.len(), p.frames.path.pan.len(), p.frames.path.flower.len()), (1, 4, 3, 3));
        assert!(p.frames.count().abs_diff(frames) <= 2, "{} vs {frames}", p.frames.count());
        let v = View { cr: 0.5, ci: 0.5, hw: 0.1 };
        let j = p.add_after(3, "new finish", v);
        assert_eq!((j, p.len(), p.label(4), p.frames.path.pan.len()), (4, 5, "Finish".to_string(), 4));
        assert_eq!(p.frames.path.stops[4], v);
        p.delete(1);
        assert_eq!((p.len(), p.names.len(), p.auto.len(), p.frames.maxes.len(), p.frames.path.pan.len()), (4, 4, 4, 4, 3));
        assert_eq!(p.names, ["start", "arm", "finish", "new finish"]);
        p.swap(1);
        assert_eq!(p.names, ["start", "finish", "arm", "new finish"]);
        p.reverse();
        assert_eq!((p.frames.path.stops[0], p.names[0].as_str()), (v, "new finish"));
        p.replace_waypoints(vec![("a".into(), View::HOME), ("b".into(), v)]);
        assert_eq!((p.len(), p.auto.clone(), p.frames.path.pan.len()), (2, vec![true, true], 1));
        p.delete(0);
        assert_eq!(p.len(), 2, "never fewer than two");
    }
}
