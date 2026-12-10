//! Times the first frames of a video project with reuse, to measure how much rendering
//! the patches costs (for example, before and after a change to video::reuse).
//!
//!   cargo run --release --example pan_bench -- <project.afvideo> [frames] [height] [hold|-]
//!   ... <frames> <height> <hold|-> png <folder>     also writes the frames as PNGs
//!   ... <frames> <height> <hold|-> profile          times each step of making frame 0
//!
//! `height` overrides the project's frame height; `hold` gives every waypoint the first
//! waypoint's max coefficient. Otherwise nothing is written: the frames are only rendered.

use algfrac::video::make::{make_video, VideoSettings};
use algfrac::video::project::VideoProject;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[1]).expect("can't read the project");
    let mut p = VideoProject::from_text(&text, "").expect("not a video project");
    let frames: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(60);
    if let Some(h) = args.get(3).and_then(|a| a.parse().ok()) {
        p.frames.height = h;
    }
    if args.get(4).is_some_and(|a| a == "hold") {
        let m = p.frames.maxes[0];
        p.frames.maxes.iter_mut().for_each(|x| *x = m);
    }
    let f = &p.frames;
    let ladder = f.ladder();
    if let Some(pp) = f.reuse.then(|| f.patch_plan(&ladder)) {
        let used: Vec<usize> = (0..frames.min(f.count())).flat_map(|k| pp.uses[k].iter().map(|u| u.0)).collect();
        let mut ids = used.clone();
        ids.sort_unstable();
        ids.dedup();
        let px: usize = ids.iter().map(|&i| pp.patches[i].pixels()).sum();
        let frame_px = f.width() * f.height * f.aa * f.aa;
        println!(
            "{} frames of {}, {} x {} (smoothing {}), maxes {:?}: {} patches, {:.2} frames of pixels in them",
            frames,
            f.count(),
            f.width(),
            f.height,
            f.aa,
            f.maxes,
            ids.len(),
            px as f64 / frame_px as f64
        );
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    if args.get(5).is_some_and(|a| a == "profile") {
        profile(&p, threads);
        return;
    }
    let v = VideoSettings::of(&p, threads);
    let cancel = AtomicBool::new(false);
    let (rows, total) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let t = Instant::now();
    let mut slowest = 0f64;
    let mut each = Vec::new();
    // ... [hold] png <folder>: also writes the frames there
    let pngs = (args.get(5).is_some_and(|a| a == "png")).then(|| std::path::PathBuf::from(&args[6]));
    make_video(&v, None, pngs.as_deref(), 0, &cancel, (&rows, &total), &mut |d| {
        slowest = slowest.max(d.secs);
        each.push(d.secs);
        if d.k + 1 >= frames {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .expect("video failed");
    let s = t.elapsed().as_secs_f64();
    each.sort_by(f64::total_cmp);
    let est: f64 = v.frames.frame_secs(1e-9, v.colouring.needs_levels(&v.frames.path)).iter().take(frames).sum();
    println!(
        "{:.2} s ({:.3} s per frame, median {:.3} s, slowest {:.2} s); estimated at 1 ns per unit of work: {:.1} s",
        s,
        s / frames as f64,
        each[each.len() / 2],
        slowest,
        est
    );
}

/// The time each step of making frame 0 takes, after its render.
fn profile(p: &VideoProject, threads: usize) {
    use algfrac::colour::colourise_with;
    use algfrac::engine::{render_axes, Plan};
    use algfrac::video::reuse;
    let f = &p.frames;
    let ladder = f.ladder();
    let pp = f.patch_plan(&ladder);
    let (max, re, im, _) = f.jobs(&ladder, Some(&pp), 0).remove(0);
    let plan = Plan::new(f.order, &f.coefs_for(max), false).unwrap();
    let t = Instant::now();
    let r = render_axes(&plan, re, im, threads, &Default::default(), &Default::default()).unwrap();
    println!("render of the window {} x {}: {:.3} s", r.width, r.height, t.elapsed().as_secs_f64());
    let time = |name: &str, f: &mut dyn FnMut()| {
        let t = Instant::now();
        for _ in 0..5 {
            f();
        }
        println!("{name}: {:.1} ms", t.elapsed().as_secs_f64() * 200.0);
    };
    time("crop (clone)", &mut || drop(r.clone()));
    let mut st = None;
    time("stats", &mut || st = Some(f.stats(&r)));
    let st = st.unwrap();
    let style = p.colouring.style;
    let scale = p.colouring.scale(&f.path, &[], 0, &st);
    time("colour", &mut || drop(colourise_with(&r, &st, &style, &scale)));
    let g = f.geom(0);
    time("colour + average down", &mut || {
        let mut lin = vec![0f32; g.w * g.h * 3];
        reuse::add_frame(&r, &st, &g, &style, &scale, 1.0, &mut lin);
    });
    let lin = vec![0.5f32; g.w * g.h * 3];
    time("to rgb", &mut || drop(reuse::to_rgb(&lin)));
}
