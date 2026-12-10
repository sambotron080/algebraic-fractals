//! Rendering a whole video: every frame searched, coloured and written to an .mp4 file,
//! a folder of PNG frames, or both. The app and the command line both use `make_video`,
//! which reports each frame through a callback, through `VideoJob`, which remembers a
//! paused video so that it can be carried on later.

use super::frames::{duration_text, Colouring, Frames, WaypointLevels, QUALITY};
use super::project::{projects_dir, Format, VideoProject};
use super::reuse::{self, BlockKey};
use super::Mp4Out;
use crate::common::{file_safe, unused_stem};
use crate::engine::{render_axes, Plan, Render};
use crate::png::write_png_compressed;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

/// What a video is made from.
#[derive(Clone)]
pub struct VideoSettings {
    pub frames: Frames,
    pub colouring: Colouring,
    /// the waypoints' levels already measured, where they are (the rest are rendered
    /// first, if the colouring needs them)
    pub levels: Vec<Option<WaypointLevels>>,
    pub fps: u32,
    pub qp: u8,
    pub threads: usize,
}

impl VideoSettings {
    pub fn of(p: &VideoProject, threads: usize) -> VideoSettings {
        VideoSettings {
            frames: p.frames.clone(),
            colouring: p.colouring,
            levels: Vec::new(),
            fps: p.output.fps,
            qp: QUALITY[p.output.quality].1,
            threads,
        }
    }
}

/// A finished frame, as reported while the video renders.
pub struct FrameDone {
    pub k: usize,
    /// its pixels (packed RGB) and size
    pub rgb: Vec<u8>,
    pub w: usize,
    pub h: usize,
    pub max: f64,
    pub secs: f64,
    /// bytes written so far
    pub bytes: usize,
}

/// Where a video goes: the .mp4 file and/or the folder of PNG frames, named after `file`
/// in `folder`, with _2, _3, ... added so that nothing is overwritten.
pub fn output_paths(folder: &str, file: &str, format: Format) -> (Option<PathBuf>, Option<PathBuf>) {
    let dir = PathBuf::from(folder.trim());
    let name = file.trim().trim_end_matches(".mp4");
    let name = if name.is_empty() { "zoom" } else { name };
    let stem = unused_stem(name, |s| dir.join(format!("{s}.mp4")).exists() || dir.join(format!("{s}_frames")).exists());
    (format.mp4().then(|| dir.join(format!("{stem}.mp4"))), format.png().then(|| dir.join(format!("{stem}_frames"))))
}

/// A paused video's file: `projects/<name>.afpaused` in the settings folder.
pub const PAUSED_EXTENSION: &str = "afpaused";

/// A video to make: the project, where it goes, and how many frames are done (0 for a
/// new video). A video paused part way is kept in the project's .afpaused file until it
/// is finished or started again, and carries on with the settings it was started with,
/// whatever has happened to the project since.
#[derive(Clone, PartialEq, Debug)]
pub struct VideoJob {
    pub project: VideoProject,
    pub done: usize,
    pub mp4: Option<PathBuf>,
    pub pngs: Option<PathBuf>,
}

impl VideoJob {
    /// A new video of `p`, into new files in `folder`.
    pub fn new(p: &VideoProject, folder: &str) -> VideoJob {
        let (mp4, pngs) = output_paths(folder, &p.output.file, p.output.format);
        VideoJob { project: p.clone(), done: 0, mp4, pngs }
    }

    pub fn paused_file(name: &str) -> PathBuf {
        projects_dir().join(format!("{}.{PAUSED_EXTENSION}", file_safe(name)))
    }

    /// The paused video of the project called `name`, if there is one.
    pub fn paused(name: &str) -> Option<Result<VideoJob, String>> {
        let text = std::fs::read_to_string(VideoJob::paused_file(name)).ok()?;
        Some(VideoJob::from_text(&text))
    }

    /// Forgets the paused video of the project called `name` (its frames stay).
    pub fn forget_paused(name: &str) {
        let _ = std::fs::remove_file(VideoJob::paused_file(name));
    }

    /// The project file's lines, with `done`, `mp4` and `pngs` lines added.
    fn to_text(&self) -> String {
        let path = |p: &Option<PathBuf>| p.as_ref().map_or(String::new(), |p| p.display().to_string());
        format!("{}done\t{}\nmp4\t{}\npngs\t{}\n", self.project.to_text(), self.done, path(&self.mp4), path(&self.pngs))
    }

    fn from_text(text: &str) -> Result<VideoJob, String> {
        let project = VideoProject::from_text(text, "")?;
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('\t'));
        let path = |k: &str| get(k).filter(|p| !p.trim().is_empty()).map(PathBuf::from);
        let done = get("done").and_then(|d| d.trim().parse().ok()).ok_or("the paused video's file is damaged")?;
        Ok(VideoJob { project, done, mp4: path("mp4"), pngs: path("pngs") })
    }

    /// The frames to make, out of how many.
    pub fn progress(&self) -> (usize, usize) {
        (self.done, self.project.frames.count())
    }

    /// Makes the video with `v` (the project's settings, from `VideoSettings::of`), from
    /// frame `done` on (see `make_video`). Starting a new video forgets the project's
    /// paused one. Stopping part way keeps this one as the paused video; finishing it
    /// forgets it.
    pub fn make(
        &self,
        v: &VideoSettings,
        cancel: &AtomicBool,
        rows: (&AtomicUsize, &AtomicUsize),
        on_frame: &mut dyn FnMut(FrameDone),
    ) -> Result<String, String> {
        let name = &self.project.name;
        if self.done == 0 {
            VideoJob::forget_paused(name);
        }
        let (msg, done) = make_video(v, self.mp4.as_deref(), self.pngs.as_deref(), self.done, cancel, rows, on_frame)?;
        if done == v.frames.count() {
            VideoJob::forget_paused(name);
        } else if done > self.done {
            let paused = VideoJob { done, ..self.clone() };
            let saved = std::fs::create_dir_all(projects_dir()).and_then(|_| std::fs::write(VideoJob::paused_file(name), paused.to_text()));
            if let Err(e) = saved {
                return Ok(format!("{msg} (it can't be resumed: could not save where it stopped: {e})"));
            }
        }
        Ok(msg)
    }
}

/// The bytes of the files in `dir`.
fn folder_bytes(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.filter_map(|e| e.ok()?.metadata().ok()).map(|m| m.len() as usize).sum())
}

/// Renders every frame from frame `start` on, writes it into `mp4` and/or as a PNG into
/// `pngs`, and calls `on_frame` with it. With `start` > 0, the first `start` frames are
/// already in `mp4` (a finished file) and `pngs`. `rows` and `rows_total` follow the
/// render in progress. Stopping early (`cancel`) still finishes the file, with the
/// frames done so far. Returns the message to show and the number of frames done.
pub fn make_video(
    v: &VideoSettings,
    mp4: Option<&Path>,
    pngs: Option<&Path>,
    start: usize,
    cancel: &AtomicBool,
    (rows, rows_total): (&AtomicUsize, &AtomicUsize),
    on_frame: &mut dyn FnMut(FrameDone),
) -> Result<(String, usize), String> {
    let f = &v.frames;
    let n = f.count();
    let (w, h) = (f.width(), f.height);
    for dir in mp4.and_then(|p| p.parent()).into_iter().chain(pngs) {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    let mut enc = match mp4 {
        Some(out) if start > 0 => {
            let enc = Mp4Out::resume(out, w, h, v.fps, v.qp)?;
            if enc.frames != start {
                return Err(format!("{} has {} frames, not the {start} it was paused at", out.display(), enc.frames));
            }
            Some(enc)
        }
        Some(out) => Some(Mp4Out::new(out, w, h, v.fps, v.qp)?),
        None => None,
    };
    let started = Instant::now();
    let ladder = f.ladder();
    let pp = f.reuse.then(|| f.patch_plan(&ladder));
    // with reuse: the rendered blocks of patches that the frame needs, and along a run of
    // pans (which starts at waypoint `colour_run`), their colours
    let mut blocks: HashMap<BlockKey, Render> = HashMap::new();
    let mut colours: HashMap<BlockKey, Vec<u8>> = HashMap::new();
    let mut colour_run: Option<usize> = None;
    let run = |re: Vec<f64>, im: Vec<f64>, max: i32| -> Result<Option<Render>, String> {
        let plan = Plan::new(f.order, &f.coefs_for(max), false)?;
        rows.store(0, Ordering::Relaxed);
        rows_total.store(im.len(), Ordering::Relaxed);
        Ok(render_axes(&plan, re, im, v.threads, cancel, rows))
    };
    // the waypoints' levels, if the colouring needs them, measuring those not known yet
    let mut levels: Vec<WaypointLevels> = Vec::new();
    if v.colouring.needs_levels(&f.path) {
        for i in 0..f.path.stops.len() {
            if let Some(Some(l)) = v.levels.get(i) {
                levels.push(l.clone());
                continue;
            }
            let mut l = Vec::new();
            for (max, re, im, weight) in f.levels_key(&ladder, i).2 {
                let Some(r) = run(re, im, max)? else { break };
                l.push((f.stats(&r).levels(), weight));
            }
            levels.push(l);
        }
    }
    let (mut done, mut png_bytes) = (start, if start > 0 { pngs.map_or(0, folder_bytes) } else { 0 });
    'frames: for k in start..n {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let t = Instant::now();
        let mut renders = Vec::new();
        // a pan's frame: its renders coloured and averaged down
        let mut images = Vec::new();
        let style = &v.colouring.style;
        let pan = match (&pp, style.by.transform()) {
            (Some(_), None) => v.colouring.pan_scale(&f.path, &levels, k).zip(f.path.pan_run(k)),
            _ => None,
        };
        match &pp {
            Some(pp) => {
                let g = f.geom(k);
                // colours last for one run of pans
                if pan.map(|p| p.1 .0) != colour_run {
                    colours.clear();
                    colour_run = pan.map(|p| p.1 .0);
                }
                for &(id, weight) in &pp.uses[k] {
                    let p = &pp.patches[id];
                    let win = p.window(&g);
                    if !reuse::fill_blocks(p, id, win, &mut blocks, |re, im| run(re, im, p.max))? {
                        break 'frames;
                    }
                    match pan {
                        Some((scale, _)) => {
                            reuse::colour_blocks(p, id, win, &blocks, &mut colours, style, &scale);
                            let (re, im) = p.axes(win);
                            let mut lin = vec![0f32; g.w * g.h * 3];
                            reuse::average_down(&reuse::gather_rgb(p, id, win, &colours), &re, &im, &g, 1.0, &mut lin);
                            images.push((reuse::to_rgb(&lin), weight));
                        }
                        None => {
                            let r = reuse::gather(p, id, win, &blocks);
                            let st = f.stats(&r);
                            renders.push((r, st, weight));
                        }
                    }
                }
                // keep only the blocks the next frame needs
                let keep: HashSet<BlockKey> = match k + 1 < n {
                    true => {
                        let g = f.geom(k + 1);
                        pp.uses[k + 1].iter().flat_map(|&(id, _)| pp.patches[id].block_keys(id, pp.patches[id].window(&g))).collect()
                    }
                    false => HashSet::new(),
                };
                reuse::drop_blocks(&mut blocks, &keep);
                reuse::drop_blocks(&mut colours, &keep);
            }
            None => {
                for (max, re, im, weight) in f.jobs(&ladder, None, k) {
                    let Some(r) = run(re, im, max)? else { break 'frames };
                    let st = f.stats(&r);
                    renders.push((r, st, weight));
                }
            }
        }
        let rgb = match pan {
            Some(_) => v.colouring.frame_from(f, k, images),
            None => v.colouring.frame(f, k, &renders, &levels),
        };
        if let Some(enc) = &mut enc {
            enc.push(&rgb)?;
        }
        if let Some(dir) = pngs {
            let p = dir.join(format!("frame_{k:05}.png"));
            write_png_compressed(&p, w, h, &rgb).map_err(|e| format!("could not write {}: {e}", p.display()))?;
            png_bytes += std::fs::metadata(&p).map_or(0, |m| m.len() as usize);
        }
        done = k + 1;
        let bytes = enc.as_ref().map_or(0, |e| e.bytes) + png_bytes;
        on_frame(FrameDone { k, rgb, w, h, max: f.max(k), secs: t.elapsed().as_secs_f64(), bytes });
        if cancel.load(Ordering::Relaxed) {
            break;
        }
    }
    let bytes = enc.as_ref().map_or(0, |e| e.bytes) + pngs.map_or(0, folder_bytes);
    if let Some(enc) = enc {
        enc.finish()?;
    }
    let took = duration_text(started.elapsed().as_secs_f64());
    let size = format!("{:.0} MB", bytes as f64 / 1e6);
    let what = mp4.or(pngs).map_or(String::new(), |p| p.display().to_string());
    let msg = if done == 0 {
        if let Some(out) = mp4 {
            let _ = std::fs::remove_file(out);
        }
        if let Some(dir) = pngs {
            let _ = std::fs::remove_dir(dir); // only if empty
        }
        "Stopped before the first frame was finished".into()
    } else if done < n {
        format!("Paused after {done} of {n} frames ({took}); saved the video so far ({size}): {what}")
    } else {
        format!("Done in {took} ({size}): {what}")
    };
    Ok((msg, done))
}

#[cfg(test)]
mod tests {
    use super::super::frames::{auto_maxes, AutoInputs, Job, LhScale, Shape};
    use super::super::{encoder_config, ZoomPath};
    use super::*;
    use crate::colour::{ColourBy, Style};
    use crate::common::View;
    use crate::density::Predictor;
    use crate::engine::Coefs;

    /// Decodes an .mp4 file's frames from frame `from` (counting from 1) on, starting at
    /// the keyframe before it, and calls `f` with each one's number, RGB, width and height
    /// until it returns false. Returns the frame size.
    fn decode_mp4(path: &Path, from: u32, mut f: impl FnMut(u32, &[u8], usize, usize) -> bool) -> (usize, usize) {
        let file = std::fs::File::open(path).unwrap();
        let size = file.metadata().unwrap().len();
        let mut r = mp4::Mp4Reader::read_header(std::io::BufReader::new(file), size).unwrap();
        let track = r.tracks().get(&1).unwrap();
        let (n, w, h) = (track.sample_count(), track.width() as usize, track.height() as usize);
        let mut head = Vec::new();
        for ps in [track.sequence_parameter_set().unwrap(), track.picture_parameter_set().unwrap()] {
            head.extend_from_slice(&[0, 0, 0, 1]);
            head.extend_from_slice(ps);
        }
        let start = (1..=from.min(n)).rev().find(|&k| r.read_sample(1, k).unwrap().unwrap().is_sync).unwrap_or(1);
        let mut dec = openh264::decoder::Decoder::new().unwrap();
        let mut rgb = vec![0u8; w * h * 3];
        for k in start..=n {
            let sample = r.read_sample(1, k).unwrap().unwrap();
            let mut annexb = if k == start { head.clone() } else { Vec::new() };
            let mut b = &sample.bytes[..];
            while b.len() >= 4 {
                let len = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
                annexb.extend_from_slice(&[0, 0, 0, 1]);
                annexb.extend_from_slice(&b[4..4 + len]);
                b = &b[4 + len..];
            }
            let Some(yuv) = dec.decode(&annexb).unwrap() else { continue };
            yuv.write_rgb8(&mut rgb);
            if k >= from && !f(k, &rgb, w, h) {
                break;
            }
        }
        (w, h)
    }

    fn luma(rgb: &[u8]) -> Vec<f32> {
        rgb.chunks(3).map(|c| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32).collect()
    }

    /// The worst 16 x 16 block's mean |luma error| when `frames` (w x h RGB) are encoded
    /// with `config` and decoded again.
    fn worst_block(frames: &[Vec<u8>], w: usize, h: usize, config: openh264::encoder::EncoderConfig, name: &str) -> f32 {
        let out = std::env::temp_dir().join(format!("algfrac_blocks_{name}.mp4"));
        let mut enc = Mp4Out::with_config(&out, w, h, 30, config).unwrap();
        for f in frames {
            enc.push(f).unwrap();
        }
        enc.finish().unwrap();
        let (mut worst, mut k) = (0f32, 0);
        decode_mp4(&out, 1, |_, rgb, _, _| {
            let (a, b) = (luma(&frames[k]), luma(rgb));
            for by in 0..h / 16 {
                for bx in 0..w / 16 {
                    let e: f32 = (by * 16..by * 16 + 16).flat_map(|y| (bx * 16..bx * 16 + 16).map(move |x| y * w + x)).map(|i| (a[i] - b[i]).abs()).sum();
                    worst = worst.max(e / 256.0);
                }
            }
            k += 1;
            k < frames.len()
        });
        let _ = std::fs::remove_file(out);
        assert_eq!(k, frames.len());
        worst
    }

    /// Faint, regular rows of stars zoomed into come through the encoder in their places.
    /// (The encoder's background detection used to leave blocks of them behind.)
    #[test]
    fn faint_rows_of_stars_survive_encoding() {
        let (w, h, n) = (320, 192, 40);
        let frames: Vec<Vec<u8>> = (0..n)
            .map(|k| {
                let s = 1.01f64.powi(k);
                let mut rgb = vec![0u8; w * h * 3];
                for y in 0..h {
                    for x in 0..w {
                        // rows of stars 3 apart, the rows 11 apart, gently curved
                        let (u, v) = ((x as f64 - w as f64 / 2.0) / s, (y as f64 - h as f64 / 2.0) / s);
                        let v = v + 0.002 * u * u;
                        let (du, dv) = (u - (u / 3.0).round() * 3.0, v - (v / 11.0).round() * 11.0);
                        let b = 60.0 * (-(du * du + dv * dv) * s * s / 0.7).exp();
                        rgb[3 * (y * w + x)..3 * (y * w + x) + 3].copy_from_slice(&[b as u8, (b * 0.3) as u8, (b * 0.9) as u8]);
                    }
                }
                rgb
            })
            .collect();
        let now = worst_block(&frames, w, h, encoder_config(30, 20), "now");
        assert!(now < 3.0, "{now}");
    }

    #[test]
    fn short_zoom_video_reusing() {
        short_zoom_video(true);
    }

    #[test]
    fn short_zoom_video_frame_by_frame() {
        short_zoom_video(false);
    }

    /// A short zoom through a waypoint renders with a rising max coefficient (chosen by
    /// auto at the waypoints, fading between whole values), writes the MP4 and the PNG
    /// frames, and its first frame decodes back to (nearly) what was rendered.
    fn short_zoom_video(reuse: bool) {
        let mid = View { cr: 0.3, ci: 0.45, hw: 0.6 };
        let end = View { cr: 1.0 / 3.0, ci: 2f64.sqrt() / 3.0, hw: 0.2 };
        let mut frames = Frames {
            path: ZoomPath { pan: vec![0.2, 0.2], ..ZoomPath::new(vec![View::HOME, mid, end], 1.5) },
            maxes: vec![4; 3],
            order: 3,
            coefs: Coefs { zero_root: true, ..Coefs::ints(4) },
            fade: true,
            reuse,
            step: 1,
            height: 144,
            shape: Shape::Wide,
            aa: 2,
        };
        let inputs = AutoInputs {
            stops: frames.path.stops.clone(),
            auto: vec![true; 3],
            manual: vec![0; 3],
            flower: vec![false; 2],
            order: 3,
            coefs: frames.coefs,
            target: 4.0,
            height: 144,
            shape: Shape::Wide,
        };
        (frames.maxes, _) = auto_maxes(&inputs, &frames.maxes, &mut Predictor::new());
        let m = frames.maxes.clone();
        assert!(m[0] <= m[1] && m[1] <= m[2] && m[0] < m[2], "{m:?}");
        let n = frames.count();
        assert_eq!(n, frames.path.steps(0) + frames.path.steps(1) + 1);
        // steady brightness and the waypoints' length range in one of the two runs
        let colouring = if reuse {
            Colouring { style: Style { by: ColourBy::Length, ..Style::default() }, steady: true, lh: LhScale::Waypoints, number_line: false }
        } else {
            Colouring::default()
        };
        let dir = std::env::temp_dir().join(format!("algfrac_video_e2e_{reuse}"));
        let _ = std::fs::remove_dir_all(&dir);
        let (out, pngs) = (dir.join("z.mp4"), dir.join("frames"));
        let v = VideoSettings { frames, colouring, levels: Vec::new(), fps: 30, qp: 20, threads: 4 };
        let rows = (&AtomicUsize::new(0), &AtomicUsize::new(0));
        let mut rendered: Vec<(Vec<u8>, f64)> = Vec::new();
        let msg = make_video(&v, Some(&out), Some(&pngs), 0, &AtomicBool::new(false), rows, &mut |f| rendered.push((f.rgb, f.max))).unwrap().0;
        assert!(msg.starts_with("Done"), "{msg}");
        let maxes: Vec<f64> = rendered.iter().map(|f| f.1).collect();
        assert_eq!(maxes.len(), n);
        assert!(maxes.windows(2).all(|w| w[1] >= w[0]), "{maxes:?}");
        assert_eq!((maxes[0], maxes[n - 1]), (m[0] as f64, m[2] as f64));
        assert_eq!(std::fs::read_dir(&pngs).unwrap().count(), n);

        // the first decoded frame is (nearly) what was rendered
        let mut first = None;
        let (w, h) = decode_mp4(&out, 1, |_, rgb, _, _| {
            first = Some(rgb.to_vec());
            false
        });
        assert_eq!((w, h), (256, 144));
        let (a, b) = (luma(&rendered[0].0), luma(&first.unwrap()));
        let mean = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
        assert!(mean < 3.0, "{mean}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A pan's frames, made from samples coloured once, are the frames the preview makes
    /// (each frame's windows rendered and coloured on the pan's fixed scale), and so is
    /// the zoom after it; and a video stopped part way along the pan carries on with the
    /// same frames.
    #[test]
    fn pan_frames_match_the_preview() {
        let a = View { cr: 0.3, ci: 0.45, hw: 0.08 };
        let b = View { cr: 0.38, ci: 0.42, ..a };
        let stops = vec![a, b, View { cr: 0.4, ci: 0.42, hw: 0.05 }];
        let frames = Frames {
            path: ZoomPath { pan: vec![0.05, 0.05], ..ZoomPath::new(stops, 1.05) },
            maxes: vec![5, 6, 7],
            order: 3,
            coefs: Coefs::ints(5),
            fade: true,
            reuse: true,
            step: 1,
            height: 72,
            shape: Shape::Wide,
            aa: 2,
        };
        let n = frames.count();
        let pans = (0..n).filter(|&k| frames.path.pan_run(k).is_some()).count();
        assert!(pans > 10 && pans < n, "{pans} of {n}");
        let style = Style { by: ColourBy::Length, shade: true, smooth: true, ..Style::default() };
        let colouring = Colouring { style, steady: false, lh: LhScale::Each, number_line: false };
        assert!(colouring.needs_levels(&frames.path));
        let v = VideoSettings { frames, colouring, levels: Vec::new(), fps: 30, qp: 20, threads: 4 };
        let rows = (&AtomicUsize::new(0), &AtomicUsize::new(0));
        let mut made = Vec::new();
        make_video(&v, None, None, 0, &AtomicBool::new(false), rows, &mut |d| made.push(d.rgb)).unwrap();
        assert_eq!(made.len(), n);

        // the preview's way
        let f = &v.frames;
        let ladder = f.ladder();
        let pp = f.patch_plan(&ladder);
        let render = |(m, re, im, w): Job| {
            let plan = Plan::new(f.order, &f.coefs_for(m), false).unwrap();
            let r = render_axes(&plan, re, im, 4, &AtomicBool::new(false), &AtomicUsize::new(0)).unwrap();
            let st = f.stats(&r);
            (r, st, w)
        };
        let levels: Vec<WaypointLevels> =
            (0..f.path.stops.len()).map(|i| f.levels_key(&ladder, i).2.into_iter().map(render).map(|(_, st, w)| (st.levels(), w)).collect()).collect();
        for k in 0..n {
            let renders: Vec<_> = f.jobs(&ladder, Some(&pp), k).into_iter().map(render).collect();
            let want = v.colouring.frame(f, k, &renders, &levels);
            let worst = want.iter().zip(&made[k]).map(|(&x, &y)| (x as i32 - y as i32).abs()).max().unwrap();
            assert!(worst <= 1, "frame {k}: {worst}");
        }

        // stopped in the pan and carried on
        let stop = pans / 2;
        let cancel = AtomicBool::new(false);
        let (_, done) = make_video(&v, None, None, 0, &cancel, rows, &mut |d| cancel.store(d.k + 1 == stop, Ordering::Relaxed)).unwrap();
        assert_eq!(done, stop);
        let mut rest = Vec::new();
        make_video(&v, None, None, stop, &AtomicBool::new(false), rows, &mut |d| rest.push(d.rgb)).unwrap();
        assert!(rest == made[stop..], "carrying on changed the frames");
    }

    /// Stopping before the first frame leaves no file behind.
    #[test]
    fn stopped_before_the_first_frame() {
        let frames = Frames {
            path: ZoomPath::new(vec![View::HOME, View { hw: 0.5, ..View::HOME }], 1.5),
            maxes: vec![4, 4],
            order: 3,
            coefs: Coefs::ints(4),
            fade: false,
            reuse: false,
            step: 1,
            height: 144,
            shape: Shape::Square,
            aa: 1,
        };
        let dir = std::env::temp_dir().join("algfrac_video_stopped");
        let _ = std::fs::remove_dir_all(&dir);
        let (mp4, pngs) = output_paths(&dir.display().to_string(), "z", Format::Both);
        let v = VideoSettings { frames, colouring: Colouring::default(), levels: Vec::new(), fps: 30, qp: 20, threads: 2 };
        let rows = (&AtomicUsize::new(0), &AtomicUsize::new(0));
        let msg = make_video(&v, mp4.as_deref(), pngs.as_deref(), 0, &AtomicBool::new(true), rows, &mut |_| {}).unwrap().0;
        assert_eq!(msg, "Stopped before the first frame was finished");
        assert!(!mp4.unwrap().exists() && !pngs.unwrap().exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video paused part way (twice, the second time before a new frame) and carried
    /// on is the video made in one go: the same PNG frames, and an .mp4 with every frame,
    /// decoding to them through the join, with no .part file left behind.
    #[test]
    fn paused_video_carries_on() {
        let frames = Frames {
            path: ZoomPath::new(vec![View::HOME, View { hw: 0.3, ..View::HOME }], 1.15),
            maxes: vec![4, 6],
            order: 3,
            coefs: Coefs::ints(4),
            fade: true,
            reuse: true,
            step: 1,
            height: 144,
            shape: Shape::Wide,
            aa: 1,
        };
        let n = frames.count();
        assert!(n >= 6, "{n}");
        let v = VideoSettings { frames, colouring: Colouring::default(), levels: Vec::new(), fps: 30, qp: 20, threads: 4 };
        let rows = (&AtomicUsize::new(0), &AtomicUsize::new(0));
        let dir = std::env::temp_dir().join("algfrac_video_paused");
        let _ = std::fs::remove_dir_all(&dir);
        let (one, two) = (dir.join("one"), dir.join("two"));

        let mut rendered = Vec::new();
        let go = AtomicBool::new(false);
        let (msg, _) = make_video(&v, Some(&one.join("z.mp4")), Some(&one.join("frames")), 0, &go, rows, &mut |f| rendered.push(f.rgb)).unwrap();
        assert!(msg.starts_with("Done"), "{msg}");

        let (mp4, pngs) = (two.join("z.mp4"), two.join("frames"));
        let cancel = AtomicBool::new(false);
        let (_, done) = make_video(&v, Some(&mp4), Some(&pngs), 0, &cancel, rows, &mut |f| cancel.store(f.k == 2, Ordering::Relaxed)).unwrap();
        assert_eq!(done, 3);
        let (msg, done) = make_video(&v, Some(&mp4), Some(&pngs), 3, &AtomicBool::new(true), rows, &mut |_| {}).unwrap();
        assert_eq!(done, 3);
        assert!(msg.starts_with(&format!("Paused after 3 of {n} frames")), "{msg}");
        let mut first = None;
        let (msg, done) = make_video(&v, Some(&mp4), Some(&pngs), 3, &go, rows, &mut |f| {
            first.get_or_insert(f.k);
        })
        .unwrap();
        assert_eq!((done, first), (n, Some(3)), "{msg}");
        assert!(!two.join("z.mp4.part").exists());

        for k in 0..n {
            let name = format!("frame_{k:05}.png");
            assert!(std::fs::read(one.join("frames").join(&name)).unwrap() == std::fs::read(pngs.join(&name)).unwrap(), "{name}");
        }
        let mut count = 0;
        decode_mp4(&mp4, 1, |k, rgb, _, _| {
            let (a, b) = (luma(&rendered[k as usize - 1]), luma(rgb));
            let mean = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
            assert!(mean < 3.0, "frame {k}: {mean}");
            count += 1;
            true
        });
        assert_eq!(count, n);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A paused video's file reads back.
    #[test]
    fn paused_video_file_round_trip() {
        let p = VideoProject::new("deep dive", vec![("a".into(), View::HOME), ("b".into(), View { hw: 1e-5, ..View::HOME })], 3, Coefs::ints(9), 4.0, Style::default(), "C:\\v");
        let job = VideoJob { project: p, done: 412, mp4: Some(PathBuf::from("D:\\my videos\\deep dive_2.mp4")), pngs: None };
        assert_eq!(VideoJob::from_text(&job.to_text()).unwrap(), job);
        let pngs = VideoJob { mp4: None, pngs: Some(PathBuf::from("D:\\v\\x_frames")), ..job.clone() };
        assert_eq!(VideoJob::from_text(&pngs.to_text()).unwrap(), pngs);
        assert!(VideoJob::from_text(&job.project.to_text()).is_err());
    }
}
