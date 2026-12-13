# Algebraic Fractals: developer guide

How the program is built, how its source is laid out, how the search works, and how videos are made. The user guide is [USER-GUIDE.md](USER-GUIDE.md); the full specification is [SPEC.md](../SPEC.md).

For every pixel `X` of a region of the complex plane the engine finds

```
residual(X) = min |c0 + c1·X + c2·X² + … + cn·Xⁿ|
```

over integer coefficients `|ci| ≤ M` with `c0 ≠ 0`, together with the coefficients that achieve it. Small residuals mark points close to an algebraic number of degree ≤ n. Several other coefficient sets are available:
- sparser sets, with 0 and ± the members up to `M`: 1 and the primes, Fibonacci numbers, odd numbers, triangular numbers, squares, cubes, or powers of 2;
- no zero coefficients;
- 0 counted as a root (`zero_root`). Polynomials with `c0 = 0`, `x·q(x)`, are never searched: near `q`'s roots inside the unit circle `|X·q(X)| < |q(X)|`, so they'd beat the simpler `q` and pixels would show a spare factor of x. Instead the polynomial `x` (residual `|X|`) is tried at every pixel after the search, and wins ties (`add_root_zero` in engine.rs). Other reducible polynomials can still win, e.g. `(x + 1)·q` near `q`'s roots within 1 of −1.

For why the images look the way they do, see [the README](../README.md#why-the-patterns-look-the-way-they-do).

The package builds two programs from one library (`algfrac`):

| program | what it is |
|---|---|
| `Algebraic Fractals.exe` (Cargo binary `algebraic-fractals`) | the app: the explorer, and the video window |
| `algfrac.exe` | command line: render one region to a PNG (and a raw data file), or render a saved video project ([below](#command-line)) |

---

## Building

From the repository's folder, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

This builds both programs into `target\release\`, copies them into **`dist\`** (the app renamed to `Algebraic Fractals.exe`) with `USER-GUIDE.md`, and zips them as `dist\AlgebraicFractals-<version>-windows-x64.zip`. The first build downloads the GUI library (`eframe`) and compiles the OpenH264 video encoder from its C++ source, which takes a minute or two. Later builds take seconds.

**Requirements:**

| tool | why | install |
|---|---|---|
| Rust, GNU toolchain | compiler | `rustup-init.exe -y --default-host x86_64-pc-windows-gnu --profile minimal` from [rustup.rs](https://rustup.rs) |
| MinGW-w64 (WinLibs) | the GUI's Windows dependencies need MinGW's `dlltool` and assembler, and OpenH264 needs its C++ compiler; the minimal Rust GNU toolchain has neither | `winget install BrechtSanders.WinLibs.POSIX.MSVCRT --scope user` |

`build.ps1` adds both to PATH for the build, so they don't need to be on PATH permanently. It looks for Rust in `%USERPROFILE%\.cargo\bin` and for WinLibs in winget's package folder. If you installed them elsewhere, put them on PATH yourself or edit the top of `build.ps1`. To work with `cargo` directly (e.g. `cargo check`), set PATH the same way.

**Portability.** [.cargo/config.toml](../.cargo/config.toml) sets two things, for the Windows GNU target only:
- **CPU target:** it targets `x86-64-v2`, which covers any x86-64 CPU from about 2009 onwards. In testing this was as fast as `target-cpu=native`, and unlike `native` the `.exe`s run on other PCs.
- **C++ runtime:** OpenH264 is C++, and MinGW would normally link it against `libstdc++-6.dll`, which other PCs don't have. `CXXSTDLIB_x86_64_pc_windows_gnu = ""` stops the `cc` crate from linking that DLL, and the link arguments add the static `libstdc++`, `libwinpthread` and `libgcc` instead.

So both programs link only against DLLs that ship with Windows, and each `.exe` is a single self-contained file. (Check with `objdump -p "dist\Algebraic Fractals.exe" | findstr "DLL Name"`.) The release profile uses thin LTO, one codegen unit and `panic = "abort"`.

### macOS

macOS programs have to be built on a Mac: Apple's SDK and linker are needed, and Apple's licence only allows them on Apple hardware. On a Mac with Rust ([rustup.rs](https://rustup.rs)) and Apple's command line tools (`xcode-select --install`), run:

```sh
bash build-mac.sh
```

The script builds for both Apple silicon and Intel (`aarch64-apple-darwin` and `x86_64-apple-darwin`) and joins each program's two builds into one universal binary with `lipo`. It wraps the app as `Algebraic Fractals.app`, signs everything ad hoc with `codesign --sign -`, and zips it all in **`dist-mac/`** with the user guide and [MAC.md](MAC.md). The minimum macOS version is 11. `MACOSX_DEPLOYMENT_TARGET` also applies to the C++ encoder. The Mac build uses the system `libc++`, which every Mac has, so nothing needs linking statically.

Without an Apple Developer ID ($99 a year) the app can't be notarised, so on other Macs Gatekeeper blocks it until the user allows it once. MAC.md explains how.

### Releases on GitHub

A version tag (`v0.3.0`, …) runs [.github/workflows/release.yml](../.github/workflows/release.yml): it runs the tests and builds the Windows zip (on GitHub's Windows machines, with the MSVC toolchain and a statically linked C runtime) and the macOS zip (with `build-mac.sh`), then publishes them as a release, with the two Windows programs also attached as bare .exe files. So Mac builds don't need a Mac. [ci.yml](../.github/workflows/ci.yml) runs the tests on Windows, macOS and Linux on every push.

**Tests.** Run `cargo test --release --lib --bins`. (Plain `cargo test` also tries to run the formulas in the doc comments as code.) See [Accuracy](#accuracy) for what they check.

---

## Source layout

| file | contents |
|---|---|
| [src/engine.rs](../src/engine.rs) | the search: `Coefs` (which coefficients), `Plan`, the direct (`Walk`) and lattice (`LatWalk`) searches, the tiled renderer for deep views (`Tiler`), choosing the search and tile size (`costs`), `Region`, `render()`, `render_axes()`, `Render`, tests. No dependencies. |
| [src/engine/sphere.rs](../src/engine/sphere.rs) | sphere decoding: the search over all the coefficients at once (LLL reduction and enumeration), used wherever it is cheaper. |
| [src/colour.rs](../src/colour.rs) | turning a `Render` into RGB: what to plot (`ColourBy`), scaling (`Style`), colormaps, per-render `Stats`, `Levels` and `Scale` |
| [src/saved.rs](../src/saved.rs) | saved locations' renders (`renders\<id>.afr`: "AFR1", the settings text it was shown with, then the render as a zlib-compressed `.algf`). A location's line in `locations.tsv` ends with its id; `common::store_groups` deletes the files no location refers to (`prune`). The explorer writes one in the background when a location is saved (`Explorer::keep_render`), and opening the location reads it in the background and takes on its search, shape, size, colours and number line (`Explorer::restore`), without letting auto order / max coefficient re-render it. About 0.2 s each way and 26 MB for a 1080 × 2400 order-5 render (`saved_size`). |
| [src/transform.rs](../src/transform.rs) | the whole-image transforms shown instead of the picture (Fourier spectrum, autocorrelation, Radon, log-polar) and the DFT they use (radix 2 and Bluestein) |
| [src/density.rs](../src/density.rs) | predicting how many algebraic numbers a view will contain, before rendering it (`Predictor`; see below) |
| [src/common.rs](../src/common.rs) | `View`, saved locations and groups (`locations.tsv`; `add_constants` adds e and π once), bringing in the old programs' places (`OldPlace`), number parsing and formatting, the auto order / max coefficient (`choose_auto`), default folders |
| [src/numberline.rs](../src/numberline.rs) | the number line: tick steps and labels for any zoom (`ticks`), drawn onto RGB or egui pixels (`draw`, `draw_pixels`) with egui's Hack font through `ab_glyph`. The explorer bakes it into its texture, so saved images match; videos draw it per frame (`Colouring::frame`) |
| [src/lines.rs](../src/lines.rs) | the lines of stars (see [Lines of stars](#lines-of-stars)): planes of polynomials and their root loci (`Plane`, `Pencil`), finding the lines in a render (`stars_of`, `find_planes`, `find_lines`), and the stretch a video follows (`LocusPath`, `FoundLine::stretch`) |
| [src/mirrors.rs](../src/mirrors.rs) | the predicted lines (⭕ Mirrors): whole-number mirror circles and lines, the simplest through a view, traced as lines (see [Lines of stars](#lines-of-stars)) |
| [src/icon.rs](../src/icon.rs) | the icon: the lotus flower around (−1)^(1/3), rendered at any size (`examples/make_icon.rs` writes `assets/icon.ico` and `icon.png`; `build.rs` puts the `.ico` into the `.exe`) |
| [src/settings.rs](../src/settings.rs) | the remembered settings (`settings.tsv`) |
| [src/png.rs](../src/png.rs) | minimal PNG writers: uncompressed with no dependencies (the command line's), and compressed with `miniz_oxide` (the app's) |
| [src/algf.rs](../src/algf.rs) | reading and writing `.algf` render files (see below), written by the command line |
| [src/video/mod.rs](../src/video/mod.rs) | the zoom path through the waypoints (`ZoomPath`), frame regions, the smooth curve through the waypoints' max coefficients (`smooth`, `max_at`), fading, the held colour scale (`held_scale`), smoothing (`downsample`), and the `.mp4` writer (`Mp4Out`) |
| [src/video/frames.rs](../src/video/frames.rs) | `Frames` (everything that decides what the frames show), `Colouring` (one style for the whole video and its colour scale), `auto_maxes`, `Frames::frame_secs` |
| [src/video/reuse.rs](../src/video/reuse.rs) | reusing renders between frames: the ladder of max coefficients, planning the patches, and making frames from them |
| [src/video/project.rs](../src/video/project.rs) | `VideoProject`: every setting of a video, its `.afvideo` file, the waypoint edits, and bringing in the old video maker's `.path` files |
| [src/video/make.rs](../src/video/make.rs) | `make_video`: the render loop, shared by the app and the command line, reporting each frame through a callback; `VideoJob`: a video to make, from frame 0 or carrying on with a paused one |
| [src/lib.rs](../src/lib.rs) | exposes the modules above as the `algfrac` library |
| [src/main.rs](../src/main.rs) | the app: the window, the video window's viewport, quitting, remembered settings |
| [src/app/explore.rs](../src/app/explore.rs) | the explorer: toolbar, settings strip, image, status bar |
| [src/app/fly.rs](../src/app/fly.rs) | flying with the keyboard: the tiles rendered around the view, their levels and the guard |
| [src/app/popups.rs](../src/app/popups.rs) | the explorer's popups: View, Polynomials, Colours, Save location, Locations, Folders |
| [src/app/video.rs](../src/app/video.rs) | the video window: project bar, tabs, waypoint strip, frame preview, rendering |
| [src/app/widgets.rs](../src/app/widgets.rs) | controls used in several places: coefficient rows, colour controls, folder boxes |
| [src/bin/algfrac.rs](../src/bin/algfrac.rs) | `algfrac.exe`: argument parsing, progress output, `.png` / `.algf` writing, and `algfrac video` |
| [examples/density_check.rs](../examples/density_check.rs) | compares density predictions with exact root counts |
| [examples/pan_bench.rs](../examples/pan_bench.rs) | times the first frames of a video project (to measure changes to reuse), writes them as PNGs, or times each step of making a frame |
| [examples/lines_check.rs](../examples/lines_check.rs) | finds and draws the lines of stars in a saved render (`.afr`), or prints the commonest steps between neighbouring stars (`steps`) or the planes most pairs of neighbours span (`planes`), to study them |
| [tests/data/](../tests/data) | files in the old programs' formats, to check they still load |

The library has no GUI code, so the command line and the tests use it without a window. Only `src/main.rs` and `src/app/` use `eframe`/`egui`.

**Windows and threads.** The video window is a second native window (an egui *immediate viewport*), drawn inside the main window's update. So every repaint is asked of the main window (`app::repaint_now`), including from background threads. Searches run on worker threads, one per core; the explorer, the waypoint strip, the frame preview and a video render each run their own background job, and the explorer keeps working while a video renders.

---

## How the search works

### What is searched

[`Coefs`](../src/engine.rs) describes the allowed coefficients: a set of sizes (`CoefSet`: `Ints`, `Primes` = 1 and the primes, `Fibonacci`, `Odd`, `Triangular`, `Squares`, `Cubes`, `Powers2`; every set contains 1), a `max` on `|c|`, whether 0 is allowed (`zero`), and whether `c0` may be 0 (`zero_root`). `Plan::new` turns that into one sorted list of allowed values per power. `c0 = 0` is excluded unless `zero_root`, because then `p(x) = x·q(x)`, which only adds the root 0 (and lower-order polynomials scaled by `|X|`). With `zero_root`, the zero polynomial itself is skipped explicitly.

**Hiding orbs (`no_orbs`).** A polynomial with a repeated root, such as the square of a quadratic, is tiny over a wide area around that root: near a double root `|p(X)| ≈ c·|X − β|²`, against `|p′|·|X − α|` near a simple root `α`. Once the max coefficient allows it, it is the best polynomial for every pixel there, a smooth glow with no stars in it. With `Coefs::no_orbs` the searches skip such polynomials:
- **The direct and lattice searches** (`Walk::test`, `LatWalk::check`) check a candidate only when it would become the new best, which happens a few times per pixel. A candidate with a repeated root is passed over, and the search goes on with the old best's bound, so it still finds the best without one.
- **Tiles** check each shortlisted polynomial the first time it would win a pixel, caching the answer for the tile. The shortlist still holds the best without a repeated root: the centre's best has none, and the reach comes from its residual.
- **The test (`squarefree`):** `p` has a repeated root exactly when `p` and `p′` share a factor. Mod a prime that doesn't divide the leading coefficient, a shared factor stays shared. So if `gcd(p, p′)` is 1 mod any prime, `p` has no repeated root. A squarefree `p` looks otherwise only mod primes dividing its discriminant, so `p` is called non-squarefree only if it does mod three primes near 2³¹.

`hiding_orbs_matches_brute` checks all three methods against brute force near i, where `(x² + 1)²` makes an orb at order 4. Hiding orbs costs nothing measurable at deep views. At the shallow order 3 home view, where the best changes more often during each pixel's search, it is about 25% slower.

### The problem with brute force

Trying every polynomial means `(2M+1)^(n+1)` evaluations per pixel. For order 4, `M = 32` that is 1.16×10⁹, and a 1024 × 1024 image needs 10¹⁵ of them.

### Meet in the middle

Split the polynomial at a power `k`:

```
p(X) = A + B,   A = c0 + c1·X + … + c(k-1)·X^(k-1)      the "table"
                B = ck·X^k + … + cn·Xⁿ                   the "queries"
```

`|p(X)| = |A − (−B)|` is the distance between the points `A` and `−B` in the complex plane. The minimum residual is therefore the **closest pair** between the set of all `A`s and the set of all `−B`s, and closest-pair search doesn't need to try every combination. The direct search, per pixel ([`Solver::solve_direct`](../src/engine.rs)):

1. **Table.** Evaluate every `A` (order 4, `M = 32`: 64 × 65 = 4160 points). Bucket them into a uniform 2-D grid sized so each cell holds about one point (a counting sort, O(n)).
2. **Queries.** For each `B`, scan only the grid cells within the current best distance of `−B`. Once a good bound exists, that is usually a single cell, often an empty one. Queries whose disc misses the table's bounding box are skipped in O(1).
3. **Sign symmetry.** `p` and `−p` have the same residual, so only `B`s whose highest nonzero coefficient is positive are visited. That halves the queries.
4. **Tree pruning.** The queries are enumerated as a tree, fixing the highest coefficient first. All queries in a subtree lie inside a disc of known radius `rad[j]` (the sum of the maximum magnitudes of the unfixed terms). A subtree whose disc can't come within the best distance of the table is skipped whole. When the disc is small compared with the best distance, the table entries within reach are collected once into a candidate list that the whole subtree shares, and the list is narrowed as the walk descends. This matters near `X = 0`, where high powers vanish, all queries bunch together and the best residual stays large. Without it such pixels took 10 s each; with it they take milliseconds.
5. **Warm start.** Each pixel first evaluates its left neighbour's best polynomial. That gives a tight bound before the search begins.
6. **Ties.** Residuals within `64·ε·Σ maxcoef·|X|^i` (the rounding error of evaluating `p`) count as equal, and the polynomial with the smallest `Σ|ci|` wins. Many grids with round-number coordinates contain exact mathematical ties (e.g. at `X = −0.7−0.9i`, `4+4x+3x²` and `9+10x+7x²` both give exactly 0.3). With this rule the choice doesn't depend on rounding noise, and at an exact algebraic number it returns the minimal polynomial rather than a multiple of it.
7. **Sign convention.** The returned coefficients are flipped if necessary so that the highest-power nonzero coefficient is positive.

`X = 0` is special-cased (`p(0) = c0`, so the answer is the smallest allowed `|c0|`, or 0 with `p = x` when `c0 = 0` is allowed).

The split `k` is chosen in [`Plan::new`](../src/engine.rs) to minimise *table size + queries/2*. Work per pixel is therefore about

```
(2M+1)^k + (2M+1)^(n+1−k) / 2      instead of      (2M+1)^(n+1)
```

and memory is just the table (≈ 52 bytes per entry per thread).

A table holds at most `TABLE_MAX` = 2²⁶ entries (about 3.5 GB per thread). At order 3 the balanced split (a table of c₀, c₁) fits up to `M` = 4095. Above that, the table is built in **chunks**: c₀ with a slice of the c₁ values at a time, and all the queries run against each chunk, carrying the best polynomial (or the collected shortlist) from one chunk to the next. The work becomes *(2M+1)² + chunks × (2M+1)²/2*:

| max coefficient | chunks | direct-search work vs one big table |
|---|---|---|
| ≤ 4095 | 1 | the same |
| 4096 | 2 | 1.3× |
| 10 000 | 6 | 2.7× |
| 32 767 | 64 | 22× |

The split and chunk size are chosen together to minimise that cost. Only the direct search uses this table, mainly near the real axis (see below). The lattice search's table is chosen the same way. So any max coefficient up to 1 000 000 is accepted. Measured exactly on the real axis at order 3, a pixel takes about 9 s at max 4095 or 4096 and about 4 minutes at 10 000.

### The lattice search

Two neighbouring terms don't need enumerating at all. Fix every coefficient except `cj` and `c(j+1)`, and let `S` be the sum of the fixed terms. Then

```
cj·X^j + c(j+1)·X^(j+1)  =  cj·e1 + c(j+1)·e2,      e1 = X^j,  e2 = X^(j+1)
```

ranges over a **lattice** in the complex plane (unless `X` is real, `e1` and `e2` point in different directions). The best `(cj, c(j+1))` for that `S` are the lattice points nearest `−S`, and they can be found in O(1) by solving `−S = a·e1 + b·e2` for real `a`, `b` and rounding. The box `|c| ≤ M` and the allowed set are checked on the few lattice points within reach.

So only the other `n − 1` coefficients are searched, again by meet in the middle: table `A` plus query `B`. But now the question for each pair is whether `A + B` is close to *any* lattice point, i.e. whether `A` and `−B` are close **on the torus** `ℂ / lattice`. Table points are bucketed by their position inside the lattice cell (the fractional parts of `a` and `b`), and each query only scans the cells near its own position, wrapping around the edges. Each table entry found there is then checked against the actual lattice points in the box ([`LatWalk`](../src/engine.rs)).

That removes a factor of about `2M+1` from the work:

```
(2M+1)^k + (2M+1)^(n−1−k) / 2      instead of      (2M+1)^k + (2M+1)^(n+1−k) / 2
```

The lattice goes on the two largest terms: powers 0 and 1 for `|X| ≤ 1`, and `n−1` and `n` for `|X| > 1`.

**Where it struggles: near the real axis.** There the lattice is almost flat (its cell area is `|X|^(2j)·|Im X|`), so many table entries look close on the torus but have no lattice point inside the coefficient box. Each search therefore has a work budget equal to the direct search's cost. If it runs out, the pixel is redone with the direct search, and the next 16 pixels skip straight to it. The lattice search also needs a finite starting bound. Each pixel starts from its left neighbour's polynomial, and the first pixel of each row starts from 1 + x + … + xⁿ. That is always the same polynomial, so a view always renders the same way, whichever thread gets which row. `Plan::steps()` reports the typical work per pixel of these searches.

### Sphere decoding: all the coefficients at once

The lattice search solves two coefficients exactly, which removes one factor of `2M+1` from the work. That factor is worth a lot at order 3 (27 045 at `M` = 13 522) but little at order 7 (139 at `M` = 69). The views need about the same number of polynomials to keep the same star density (27 045⁴ ≈ 5×10¹⁷ and 139⁸ ≈ 1.4×10¹⁷), so deep views at high orders used to be far slower: a search costs about `(2M+1)^((n−1)/2)` steps. [`sphere.rs`](../src/engine/sphere.rs) applies the same idea to every coefficient at once, and its cost doesn't depend on `M`.

**The lattice.** Each polynomial `c` is a point of the lattice spanned by the vectors

```
b_i = ( s_i·e_i ,  Re Xⁱ / R ,  Im Xⁱ / R ),     s_i = √(w / (n+1)) / M_i,     i = 0 … n
```

in `n + 3` dimensions, where `M_i` is the largest allowed `|c_i|`. Its squared length is `w·Σ(c_i/M_i)²/(n+1) + |p(X)|²/R²`. So every allowed polynomial with `|p(X)| ≤ R` lies in the ball of squared radius `w + 1`, and finding them all is a closest-points problem in `n + 1` dimensions.

**Solving it.** The basis is **LLL-reduced**, which turns it into short, nearly square vectors: polynomials with small coefficients and small `|p(X)|`. Then **Schnorr–Euchner enumeration** lists the lattice points in the ball. It fixes one coordinate at a time, nearest first, and drops every branch that already lies outside the ball. Wireless receivers use the same method ("sphere decoding") in real time. Each point found is checked against the box and the allowed sets, and evaluated as the other searches do. The cost depends on the order, and on how many polynomials lie in the ball, but not on `M`.
- **Searching for the best:** the radius shrinks to the best found so far, as in the other searches. Ties use the same rule.
- **A poor start:** if the best found is 16× better than the start the lattice was reduced for, it starts again from there.
- **Sign symmetry:** only one of `p` and `−p` is visited. The highest nonzero coordinate is kept positive.
- **The weight** `w = max(1, (n − 1)/2)` balances the two parts, which keeps the ball small around the box and the disc.

**Exact to rounding.** Deep views make `|p(X)|` up to 10¹⁰ times smaller than its terms, so the arithmetic is arranged carefully:
- **Double-double values:** the `Re p` and `Im p` parts of each basis vector are recomputed from its integer coefficients in double-double arithmetic (about 32 digits). So the lattice is exact to f64 rounding, however much the terms cancel.
- **Staged reduction:** from scratch, the reduction runs in stages of `R`, each a million times smaller than the last. So no vector ever spans more than about 10⁶ in scale, which f64 handles easily.
- **Slack:** the ball's radius has a relative slack of 10⁻⁹, and the radius allows for the tie tolerance twice. The enumeration's rounding can therefore only add points, never lose one.
- **Giving up:** if the numbers go wrong (a degenerate basis, or a coefficient too big for an integer), or the enumeration passes its budget, the search gives up and the pixel is searched the other way. The budget is about what the other searches would cost instead: `Plan::steps()` nodes for a search, and 16 × that for a collect (which a whole tile shares) and where the ball is flat. The ball is flat on and right next to the real axis, where `Im p(X)` can range over the box little more than the radius (`Sphere::flat`): there the other searches fall back to the direct one, which costs far more. When a search runs out of budget in a flat ball, it first tries once more from a closer start: it halves the radius on a log scale until it finds a polynomial within the budget, then searches from there. This keeps the first pixel of a row on the real axis quick, where the start from the simplest polynomials is far too wide.

**Starting from the neighbour's lattice.** Neighbouring pixels have almost the same lattice. So each search starts from the last reduced basis when its radius is within 1000× of the last one, and LLL then needs only a few steps. That makes a search about 4× faster deep in. Every row and tile starts from scratch (`Sphere::forget`), so renders stay the same on any number of threads.

**Measured, per search** (one thread, a row of pixels, each starting from its neighbour; views 1080 pixels high, `bench_sphere`):

| view | max coefficient | lattice or direct search | sphere decoding |
|---|---|---|---|
| order 7 near −0.62 + 0.71i, half-height 10⁻⁸ | 69 | 5.4×10⁶ steps, 160 ms | 9 µs |
| order 5, the same view | 400 | 1.3×10⁶ steps, 25 ms | 2.9 µs |
| order 3, the same view | 13 522 | 5.4×10⁴ steps, 0.5 ms | 1.2 µs |
| order 3 near 0.53 + 3×10⁻⁶ i (the real axis), half-height 5×10⁻⁸ | 3000 | 4.2×10⁴ steps (direct), 0.8 ms | 0.8 µs |
| order 8 near 0.3 + 0.7i, half-height 0.2 | 10 | 2.1×10⁵ steps, 2.9 ms | 0.18 ms |
| order 3 near −0.3 + 0.6i, half-height 0.5 | 32 | 161 steps, 2.4 µs | 1.8 µs |

**Where it loses: long shortlists.** The ball is bigger than the box inside it, so a collect for a tile visits about 5–7 enumeration nodes per polynomial it finds at orders 3 and 4. In shallow views a collect is cheap anyway, and the other searches do better there. Which search to use is decided for each view, with the tile size (see below).

**Tests.**
- `sphere_matches_brute` compares collects and searches with trying every polynomial, at orders 1–6 with several coefficient sets, on and off the real axis.
- `sphere_matches_collect` compares them with the other searches where brute force is too slow.
- `sphere_renders_match` renders 40 random views (orders 2–8, widths down to 10⁻⁹) pixel by pixel and in tiles. It compares every residual with the other searches. With `ALGFRAC_SPHERE_VIEWS=600` it checked 168 000 pixels.
- The render tests (tiles, hidden orbs, 0 as a root, thread counts) run with and without it.

### Mirror symmetry

Real coefficients mean `p(conj X) = conj p(X)`, so the residual image is symmetric about the real axis. When a view is exactly symmetric (centre on the real axis), [`render()`](../src/engine.rs) computes only the top half and mirrors it.

### Tiles: one search per tile

Neighbouring pixels share most of their candidate polynomials. So [`render()`](../src/engine.rs) usually splits the view into square tiles, does one search per tile, and lets every pixel choose from that tile's shortlist. This applies at almost every depth, including the density auto keeps, wherever a search is expensive enough to be worth sharing.

**Why the shortlist is complete.** Take a tile with centre `X0`, where `h` is the distance to its furthest pixel. Any polynomial changes by at most `L·h` across the tile, where `L = Σ max|ci| · i · (|X0| + h)^(i−1)` (`Plan::slope`). If the best value at `X0` is `r0`:
- every pixel `X` has a polynomial (X0's winner) with `|p(X)| ≤ r0 + L·h`;
- so X's winner `w` has `|w(X0)| ≤ |w(X)| + L·h ≤ r0 + 2·L·h`.

**The tile search.** `Solver::collect` is the ordinary search (sphere decoding, lattice or direct) run with a fixed reach: it lists every polynomial with `|p(X0)| ≤ r0 + 2·L·h` (plus the tie tolerance), instead of shrinking the reach to the best one found. Sphere decoding lists one of `p` and `−p`; the others may list both.

**Checking the shortlist.** It is sorted by `|p(X0)|`. A pixel `X` evaluates the shortlist in that order and stops once `|p(X0)|` exceeds the best so far plus `L·|X − X0|` and three tie tolerances. Since `|p(X)| ≥ |p(X0)| − L·|X − X0|`, no later polynomial can win (or tie). Pixels near the centre stop after a few candidates. The answers are the same as searching every pixel, apart from exact ties.

**Choosing the search and the tile size** ([`costs`](../src/engine.rs), `measure`). The work is counted, not timed. `Solver::work` counts the table entries built and looked at and the queries made, plus sphere decoding's enumeration nodes and an eighth of its setup arithmetic, which take about as long each (measured: 9–16 ns each on one thread, against 6–31 ns for the other searches' steps). So the choice depends only on the plan and the grid, and every render of a view comes out the same.
- **Pixel by pixel:** it searches 8 pixels in a row at the middle of the view, each starting from its neighbour's polynomial, as `Rows` does. In a view holding 0 it measures a quarter of the way across instead, since searches right next to 0 are unlike the rest (`sample_point`).
- **Tiles:** for each side in 3, 4, 6, 8, 12, 16, 24, 32, 48, 64 it runs a tile's two searches at the middle (the centre search and the collect). Each side costs `searches / side² + 0.015 · terms · shortlist + 10` per pixel. The last two terms are measured costs of checking the shortlist, and other per-pixel work, in the same units.
- **The choice:** the cheapest side wins if it's at least 1.25× cheaper than searching each pixel. The sizes stop being tried once the shortlist passes 131 072, once they're 4× past the cheapest, where the search gives up, or where the collect or checking the shortlist alone costs more than searching each pixel. Where the two searches together cost more, bigger sizes are tried only with sphere decoding: its centre search starts from scratch, so bigger tiles share it more.
- **Which search:** all this is measured with sphere decoding and without it, and the cheaper wins. First one sphere decoding search is tried (`sphere_promising`); if it costs over 8× `Plan::steps()`, as right next to 0, sphere decoding isn't measured further. Without it is not measured where a sphere decoding search costs under an eighth of `Plan::steps()`: then sphere decoding wins with every method, since the shortlists are the same.
- **Overfull tiles:** a tile whose shortlist passes 4× the measured one is split in four, down to 2 × 2 pixels, which are searched pixel by pixel.
- **Typical choices:** at auto's density, shallow views with small max coefficients get 6–8 px tiles without sphere decoding. Deeper in, sphere decoding wins: pixel by pixel at auto's density (each search starts from its neighbour's lattice, about 70–800 units measured), and 8–64 px tiles deep in at a fixed max coefficient (`bench_deep`), where whole tiles share a few polynomials.

**Near the real axis, without sphere decoding.** The lattice search gives up there, and a collect by the direct search costs far more than searching each pixel. So without sphere decoding the choice stops there, and any tile whose centre search had to use the direct search is searched pixel by pixel instead. Sphere decoding doesn't mind the real axis.

**Same result on any number of threads.** Each row or tile starts with fresh solver state (the lattice search's "gave up nearby, skip it" countdown is reset, and sphere decoding forgets its last lattice). So which thread rendered what before doesn't change the result, and a paused video resumes with identical frames.

### Parallelism

[`render()`](../src/engine.rs) hands out rows (or tiles) to one worker thread per core through an atomic counter. Each worker keeps its own `Solver` (reusable scratch buffers, so the hot loop never allocates) and sends finished rows back over a channel. A shared `rows_done` counter reports progress, and a `cancel` flag stops the workers at the next row. The GUI uses this flag when you start a new render before the old one finishes.

### Conjugate quadratic variant

`legacy = true` (`--legacy`) computes a different, non-holomorphic quantity: order 2 only, with the linear term using `conj(X)`, i.e. `min |c0 + c1·conj(X) + c2·X²|`, and with `c1 = 0` excluded instead of `c0 = 0`. It agrees with the ordinary residual only on the real axis, and gives its own distinctive images. It always uses the direct search.

---

## Using the library

```rust
use algfrac::colour::{colourise, ColourBy, Colormap, Stats, Style};
use algfrac::engine::{render, CoefSet, Coefs, Plan, Region};
use std::sync::atomic::{AtomicBool, AtomicUsize};

let plan = Plan::new(4, &Coefs::ints(32), false)?;           // order, coefficients, legacy
// or e.g. Coefs { set: CoefSet::Squares, max: 100, zero: false, zero_root: true, no_orbs: false }
let region = Region::square(1.9, 0.19, 0.16, 1024);           // centre re, im, half-width, width px
let (cancel, rows) = (AtomicBool::new(false), AtomicUsize::new(0));
let r = render(&plan, &region, 12, &cancel, &rows).unwrap();  // None only if cancelled

r.residual[row * r.width + col];  // min |p(X)|, row 0 = top (largest imaginary part)
r.coeffs_at(row, col);            // [c0, c1, …, cn]

let style = Style { by: ColourBy::Power, n: 3.0, cmap: Colormap::Inferno, ..Style::default() };
let rgb = colourise(&r, &Stats::new(&r), &style);             // packed RGB, row-major
algfrac::png::write_png("out.png", r.width, r.height, &rgb)?;
```

`Stats::new` stores each pixel's `ln(residual)` (as `f32`), sorts a copy once for the percentiles, and computes each pixel's length and height.

`colourise` (or `colourise_into`, which writes any pixel type, such as egui's `Color32`) then uses lookup tables, because a pixel's colour depends only on its `ln(residual)` or its length/height:
- The colour pipeline runs once per table entry, not once per pixel.
- The `ln(residual)` table covers only the range between the min and max percentiles, since colours are constant outside it. It has 4 096–131 072 entries, more for large `n`.
- Each pixel is then a single lookup, and the pixels are filled on all cores.

Recolouring 1024 × 1024 takes 4–8 ms on 12 cores, which keeps the GUI's display sliders smooth.

### Colouring (`colour.rs`)

| `ColourBy` | pixel value `x` before the colormap |
|---|---|
| `Power` | `b = (res / res_high)^(−n)`, clamped to 1, then stretched so that `b(res_low)` is 0. `res_high` and `res_low` are the residuals at the `high` and `low` percentiles of brightness. Computed in log space, so large `n` can't overflow. |
| `Log` | `−ln res`, scaled from the `low` to the `high` percentile |
| `Length` | `Σ|ci|`, scaled from the image's min to max (of their logs with `log_poly`) |
| `Height` | `max|ci|`, scaled from the image's min to max (of their logs with `log_poly`) |
| `Spectrum`, `Autocorr`, `Radon`, `LogPolar` | a transform of the whole picture (see below), scaled from its `low` to its `high` percentile |

**Transforms** ([`transform.rs`](../src/transform.rs)) replace the picture with a whole-image transform of it.
- **The picture.** It's the `Power` brightness `x` in 0..1 as `Style::input()` gives it: `n` and `smooth` from the style, with the default percentiles and no adjustments. `Scale::of` always uses `input()`, so a transform's `low` and `high` are free for its own values.
- **The transforms:**
  - **`Spectrum`:** `ln|F|`, where `F` is the 2D DFT of the picture less its mean, under a Hann window. The picture is laid on an `S × S` grid (`S = max(w, h)`) centred at the origin, so frequencies are equally spaced across and down, and only the `w × h` frequencies nearest 0 are computed. Values below the median are raised to it, because the speckle's nulls carry nothing, and that makes `low = 0` look right.
  - **`Autocorr`:** `IDFT(|F|²)` on the `w × h` grid, centred and normalised to 1 at no offset. It's divided by the window's own autocorrelation (separable, summed directly), and faded out where that's under 2%.
  - **`Radon`:** the sinogram, with `w` directions over half a turn and `h` signed distances out to half the diagonal. Each line is walked a pixel at a time along its major axis, interpolating between the two pixels either side, in a zero-padded copy laid out along that axis.
  - **`LogPolar`:** about the centre, it's conformal (one row of `ln r` per column of angle), from the inscribed circle inwards, and stops 3 pixels from the centre.
- **The DFT** is radix 2 for powers of two, otherwise Bluestein's chirp-z with power-of-two FFTs. The rows and columns run on all cores.
- **Kept per render.** `Stats` keeps the last transform with its key (transform, `n`, `smooth`, the picture's scale), so changing only the colours doesn't take it again.
- **Videos.** `Frames::finish` makes the frame's picture with `input()` (averaged and cross-faded as usual), then `transform_rgb` transforms the finished frame.
- **Speed.** A 1080p transform takes about 0.4 s for `Spectrum` and `Autocorr`, 0.9 s for `Radon` and 40 ms for `LogPolar` (12 cores; `transform_speed`).

The ends of these ranges form a `Scale` (`Stats::scale(style)`): the `ln(residual)` at the `high` and `low` percentiles, and the length and height ranges. `colourise` uses the render's own; `colourise_with` takes any. `Stats::levels()` keeps only what a scale needs (up to 16 385 percentiles and the ranges), and `Scale::mix` averages scales (`ln(residual)` linearly, lengths and heights geometrically). A video's **Steady brightness** and its length/height scale fixed from the waypoints use these (`video::held_scale`, see [Zoom videos](#zoom-videos)).

**Smooth stars** (`Style::smooth`, on by default; `--sharp` turns it off) averages the residual brightness (`Power`, `Log`, and the shading) over each pixel's cell instead of taking it at the centre. A star is a peak of `res^(−n)` much narrower than a pixel, so centre samples make it twinkle as it moves, and rows of close stars shimmer in moiré patterns.
- **The line.** `Stats` keeps, per pixel, the best polynomial as a straight line, `p(X + δ) ≈ p(X) + p′(X) δ`. It stores where that line is zero, in pixel units, and `ln(|p′| dx)`.
- **Which pixels.** Only pixels whose line's zero is within 4 pixels get averaged (about half of them in a typical view). The rest keep their centre value.
- **The average.** `Stats::cell_mean` averages the brightness table over 8 × 8 points of the cell within a pixel of the zero, and 4 × 4 further out, using a polynomial `fast_ln`.
- **The colour.** The mean brightness is then coloured through a 4096-entry table.
- **Cost.** About 45 ms to recolour a 720p frame on 12 cores, against 14 ms without.
- **Result.** A star's total brightness stays within about 5% as it crosses a pixel, against 86% from the centres (`smooth_points_keep_their_brightness`).
- **Limitation.** A star whose polynomial isn't the best at a cell's centre isn't counted in that cell.

`Style::colour(x, w)` then applies, in order:
1. `invert` (`1 − x`);
2. `gamma` (`x^(1/gamma)`);
3. colour cycling: `t = x·cycles + shift`. Cyclic maps take `t mod 1`; other maps go back and forth (a triangle wave), so there are no seams;
4. the colormap;
5. for `Length`/`Height` with `shade`: multiplying by `w`, the `Power` brightness;
6. `saturation` (scaling away from the Rec. 601 grey);
7. `(c − ½)·contrast + ½ + brightness`.

Steps 5–7 are skipped when they would change nothing. `Style::ramp(n)` samples steps 1–7 for the GUI's preview strip.

Colormaps:
- `bone`, `gray`, `hot`, `copper`, `pink`, `spring`, `summer`, `autumn`, `winter`, `cool`, `jet` and `hsv` are the classic formula-based maps.
- `parula`, `inferno`, `magma`, `plasma`, `viridis` and `turbo` are interpolated from 9–11 sampled stops of the well-known originals, so they are close but not exact.
- The psychedelic maps are `sinebow` (`sin²` waves a third of a turn apart) and four of Inigo Quilez's cosine palettes, `a + b·cos(2π(c·x + d))`: `neon`, `acid`, `candy` and `cosmic`.
- `hsv`, `sinebow`, `neon` and `acid` are cyclic (`Colormap::cyclic`).

### Predicting the density (`density.rs`)

How the star field looks depends mostly on how many algebraic numbers land per pixel. `Predictor` estimates that before rendering:

```
expected algebraic numbers in the view = Σ_d  N_d · ∫_view ρ_d(z) dA
```

- **N_d** (`poly_counts`) is the number of allowed polynomials of exact degree d. It's a product of how many values each coefficient can take, with c0 ≠ 0 and p, −p counted once. c0 = 0 only adds the root 0 and repeats lower degrees.
- **ρ_d** is the expected root density of one such polynomial. It's built in two parts.
  - **Shape:** the Kac–Rice formula for a random polynomial with independent Gaussian real coefficients (`complex_density`, `real_density`). This captures the roots crowding the unit circle more tightly as d grows, avoiding the real axis, and the separate density of roots exactly on it. It's evaluated inside the unit disc only, using ρ(z) = ρ(1/z)/|z|⁴ (reversing the coefficients inverts the roots), because the formula cancels badly for large |z|.
  - **Radial correction:** the Gaussian model assumes coefficients can be arbitrarily small or large. Integer coefficients confine the roots (with |c| ≤ 1, every root has ½ < |z| < 2), and the model misses that by large factors away from the unit circle. So random allowed polynomials are solved (about 6000 roots' worth per degree, using Aberth's method) (Aberth's method), and their roots' histogram over ln|z| is compared with the model's. The ratio, interpolated between bins of 0.1, multiplies ρ_d. Polynomials with a common factor are skipped, since k·q has the same roots as q.
- **Integral:** a 48 × 48 grid over the view, plus the real-root density along the real axis when the view contains it.

`cargo run --release --example density_check` compares the predictions with exact counts, found by solving every allowed polynomial and removing duplicate roots. Wherever a view holds more than a few dozen algebraic numbers, the prediction is within about 20%. It's 25–35% high for max coefficient 1–2, where many polynomials factor and repeat roots. Inside sharp-edged holes it can be several times too high, but the true count there is near 0 anyway.

The first prediction for a new set of coefficients takes up to about 70 ms (sampling every degree up to 16). After that, a new view takes about 3 ms for all 16 orders. The app uses this for its auto order / max coefficient: `choose_auto` in [common.rs](../src/common.rs) picks the value whose predicted density (the *root density*) is closest to the target (in log ratio). The app uses no work limit (`max_steps` = ∞; the old explorer had 2·10⁴ steps per pixel), so it can go up to the program's largest max coefficient, 1 000 000.

### Flying with the keyboard (`app/fly.rs`, `app/explore.rs`)

With **🕹 Fly** on, `Explorer::fly` holds a `Flight`: the view on screen, separate from the shown render's view, and a cache of tiles rendered around it, like a map app's.

- **Moving:** each UI frame, `fly_step` reads the held keys and moves the view by [`fly_move`](../src/app/explore.rs): the pan is in frame heights a second (the same on a diagonal), the zoom a factor a second, both times egui's `stable_dt` (at most 0.1 s). While keys are held it asks for another frame at once.
- **Tiles:** 128 × 128 samples on a fixed lattice. Tile (tx, ty) holds the samples at (gx·d, gy·d) for gx from 128·tx to 128·tx + 127, and the same for gy, so neighbouring tiles meet exactly (as with the video's [blocks](#zoom-videos)). They're drawn as textured rectangles with linear filtering, so they glide by fractions of a pixel.
  - **A new level** is made for where the zoom will be once its screen is rendered (`lead_view`): the view zoomed on at the current rate for the time a level takes (twice that when zooming out, since it must cover the screen until the next one is done too), at most 2 times either way. It starts when that view's pixel size is 1.25 times the newest level's, either way (`LEVEL_STEP`), once that level covers the screen. So while zooming steadily, each level starts as the last one finishes, and it's at the right scale when it's drawn. With auto on, auto's choice is made for it on its worker thread, with the flight's own `Predictor`, since a new view takes about 50 ms.
  - **A new level** starts when the view's pixel size is 1.25 times the newest level's, either way (`LEVEL_STEP`), once that level covers the screen. Its spacing is half a step ahead of the zoom. With auto on, auto's choice is made for it on its worker thread, with the flight's own `Predictor`, since a new view takes about 50 ms.
  - **Its colour scale:** its first batch is the whole screen in one block. Its scale is the mean (`Scale::mix`) of that block's own scale and the previous level's.
  - **Fading in:** it's drawn once all its on-screen tiles are there, fading in over 0.2 s over the older level, which stays underneath for coverage. At most two levels are kept.
- **Rendering:** each level has a worker thread holding its `Plan`. It renders batches of tiles on all threads but one, so the window stays responsive.
  - **Grouping:** each batch's tiles are grouped into a few rectangles (`video::reuse::rects`), each rendered in one go, coloured, and cut into tile images.
  - **Order:** `wanted` lists the missing tiles on screen first, then a ring `RING` = half a frame height wide all round, plus `AHEAD` = half a frame height more on the sides it's heading. They're nearest first to a point beyond the leading edge.
  - **Skipped:** tiles inside the last render, at its spacing, are left out, since it's drawn underneath anyway.
  - **Batches:** a quarter of a frame's samples each. One more is queued while one renders, so the worker never waits.
  - **Uploads:** at most 12 tiles go to the graphics card each frame.
  - **Dropping:** tiles more than `RING + AHEAD` frame heights off screen are dropped.
- **Speed:** `rate`, the samples a second the workers manage (a running average over about the last second), gives the 100% speeds (`max_rates`):
  - **Panning:** each frame height moved needs a strip the width of the frame and its ring, so the pan speed heading (ux, uy) is rate / (H·(|ux|·(H + H) + |uy|·(W + H))) frame heights a second.
  - **Zooming:** `ZOOM_STEP` = 1.6 times in the time a new level takes to render its screen, so the level drawn is magnified at most 1.6 times before the next replaces it. That time is measured: from making the level until its first batch (its whole screen) is back, including auto's choice and building the search tables (a running average). Until it's known, it's a frame's worth of samples at `rate`.
  - **Caps:** at most 3 frame heights and a 16 times zoom a second (`MAX_PAN`, `MAX_ZOOM`), so it stays easy to steer.
  - **The slider** scales both. The first guess at `rate` comes from the last full render's time.
- **The guard:** before each move, `uncovered` checks a grid of points over the new frame, one every 64 pixels and along every edge. Each must lie in a drawn level's tile or in the last render.
  - **What's tried:** the whole move, then only its pan, then only its zoom. The first that leaves nothing uncovered (or less uncovered than now) is taken.
  - **Zooming in** also stops while the finest level drawn would be magnified more than twice.
  - So no black shows, and when the rendering falls behind, the view waits at the edge of what's there.
- **Stopping:** 0.15 s after the keys are released, a normal render of exactly the view starts. Tiles aren't rendered while it runs.
  - **When it lands,** it fades in over the tiles in 0.2 s (`top_alpha`), and fades out again when moving starts.
  - **Rebasing:** a new level starts from it (`rebase`): its spacing, its search and its colour scale, with its own area skipped. So moving off again starts from the same picture, and colour drift over a long flight is corrected at every stop.
  - **Overlays:** the hover readout, the number line and transforms come from that render.
- **No pauses when a render lands:** every explorer render now works out its `Stats` (a sort of every pixel) and colours its picture on its own thread. The window only uploads it. Before, that took 70–130 ms on the window's thread at 1024 × 1024. The last picture is kept, so switching the texture's filtering when flying starts or stops needs no recolouring.
- **Settings:** the tiles depend on `FlyKey`: the frame size, the style and the search settings, leaving out what auto chooses. If it changes, the levels start again.
- **History and jumps:** the view when flying started goes into the history on the first move. Back, Home, locations and the like jump the flight (`jump_fly`), which starts the tiles again there.
- **Checked in the app** with posted key presses and a frame-time log (since removed), on 1024 × 1024 views at order 3:
  - **Auto max coefficient:** every frame was under 25 ms (a steady 60 frames a second) while panning diagonally for 3 s, zooming in for 2 s and out for 2 s. The view was never held back.
  - **Max coefficient 200,** where a full render takes about 1.9 s: also every frame under 25 ms. The view was held back at the edge of the rendered ground for 42 of the 180 frames of the pan, and no black showed.
  - **Before** (one render at a time, shifted), frames stalled for 70–130 ms whenever a render landed, and a black edge up to an eighth of a frame showed while moving.
  - **Zoom speeds** (holding E for 3 s, then Q for 3 s, from the 512 × 512 or 1024 × 1024 view above with auto max coefficient):

    | image, speed | zoom in, a second | zoom out, a second | before (in, out) |
    |---|---|---|---|
    | 512², 50% | 4.0 times | 4.0 times | 2 times, held by the cap then (4 times at 100%) |
    | 512², 100% | 15.8 times | 14.0 times | 4 times, the cap then |
    | 1024², 50% | 2.7 times | 2.6 times | 1.9 times, 1.6 times (measured over 2 s each) |
    | 1024², 100% | 4.9 times | 3.4 times | not measured |

    Before, each level was aimed only half a 1.25 step ahead, so zooming out kept stopping at the edge of the newest level. Now zooming out at 50% is never held back. At 100% on 1024² the view was held back for 28 frames of the 189 zooming in and 54 of 186 zooming out, still with nothing uncovered showing.

---

## Lines of stars

[src/lines.rs](../src/lines.rs) finds the curves that stars line up along. The explorer draws them (**📐 Lines**), and video segments can follow them. It finds them in a render rather than predicting them.

An earlier version predicted the mirror lines of whole-number Möbius reflections instead. As the only lines drawn they matched only the strongest ones, and drew lines whose stars didn't show at that order and zoom; they're kept as a separate overlay (**⭕ Mirrors**, [src/mirrors.rs](../src/mirrors.rs), below).

**Mirrors ([src/mirrors.rs](../src/mirrors.rs)).** For integers `a, b, c` with `a² + bc > 0`, `g(x) = (ax + b)/(cx − a)` is an involution and `u(x) = x + g(x) = (cx² + b)/(cx − a)` is unchanged by it, so `(cx − a)^m·Q(u(x))` is an integer polynomial whose roots pair up under `g`; a non-real pair has `g(x) = x̄`, on the mirror `c(x² + y²) − 2a·x − b = 0`. `mirrors_in_view` lists the simplest (by `max(|a|, |b|, |c|)`, up to 60) crossing the view, 12 at most, by bounding `c|z|² − 2a·x` on the rectangle for each `(a, c)`. Each mirror is the curve of a plane: of `cx² + b` and `cx − a` (their ratio `u` is real on it), `(2ax + b)²` and `1` for an upright line, `x` and `1` for the real axis. So `mirror_lines` traces it with `lines::traced` (seeds on it, θ = arctan(−p/q)), and it's a `FoundLine` with a `label` (its equation) and no stars counted: drawing, hovering, centring and pan videos treat both kinds alike.

**Planes of polynomials.** For integer polynomials `p` and `q`, every member of the plane `a·p + b·q` has its roots on the root locus `{z : p(z)/q(z) ∈ ℝ}`, and every integer member within `M` is a star on it. The plane (`Plane`: its Plücker coordinates, the 2×2 minors `p_i·q_j − p_j·q_i`, made primitive with the first nonzero one positive) is the same whichever two members span it, and `Plane::has(r)` tests membership exactly (every 3×3 minor of `(p, q, r)` zero, in `i128`). Along the curve the stars come in the order of `b/a`: the small members are the bright stars, and between two of them the stars are their Farey-like combinations. So the step from one star to the next (a progression `p + j·q`) changes at every bright star.

An earlier version looked for progressions instead: steps `q` that link many neighbouring stars, traced as `p + t·q`. That broke lines at bright stars: the trace can't pass the root of `q` (`t → ±∞` there), and past it the stars belong to another progression. On the user's "Bugs" locations (order 3; a big circle of stars zoomed in from half-width `5.6·10⁻⁷` to `5.9·10⁻⁸` and `1.3·10⁻⁸`, `M` 8925, 27128 and 59607, 1024²) it drew the circle whole at first, stopped it at a bright star once zoomed in, and lost it altogether further in. Counting the planes of nearest-neighbour pairs instead, the circle's plane is the strongest in all three, with 948, 213 and 226 stars (all of them exact members), spanning the view.

**Tracing by angle (`Pencil`).** A `Pencil` is two members `p`, `q` of a plane; `at(θ)` is `cos θ·p + sin θ·q`, whose roots pass through every member's root (at `tan θ = b/a`) with no singularity at `q`'s. After θ goes round by π the polynomial is the same up to sign, so a curve closes up. `walk` is predictor–corrector continuation in θ (tangent `dz/dθ = −(∂f/∂θ)(z)/f′(z)`), with steps at most `step` long in `z`; it stops where two roots meet (a branch point of the locus) or where a callback says so. `Pencil::reduced` takes two members to the two shortest vectors of the lattice they span (Gauss reduction), so the status line can name the plane by its simplest members, `a·(p) + b·(q)`.

**Around a flower.** Take a quadratic number `β`, a root of `f`. Write `p = f·s + r`, so the stars are about `β − λ/μ`, with `μ = f′(β)·s(β)` on a 2-D lattice.
- **Rows:** a row `μ₀ + j·v` of that lattice is a progression with step `f·s_v`, so a plane holding a multiple of `f`.
- **Circles:** inverting a row gives a circle through `β`, tangent there to the direction of `λ/v`.
- **The field-line pattern:** parallel rows give circles all touching at `β`, with radii `R₁/k`.

On a render around a root of `12x² − 7x + 5` (order 4, `M = 133`, half-width `1.5·10⁻⁴`, 1024²), the commonest steps between nearest-neighbour stars are all `f` times a short `s`:
- `f·(2x² − x + 1)`: 2926 nearest pairs;
- `f·(5x² − 3x + 2)`: 2779;
- `f·(7x² − 4x + 3)`: 552.

All three `s(β)` are multiples of `(1 + β)/12`, the lattice's shortest direction. Along a visible strand, consecutive stars come from different representatives of that row (they differ by multiples of `f`), so no single progression covers a whole strand. But each one's root locus runs along all of it: that is why the curve is traced right across the view rather than only between its own stars.

**The unit circle.** For palindromic `p` and `q` of degree `n`, `p(z) = zⁿ·conj p(z)` on `|z| = 1`, so `p/q` is real there. On an order 6 render deep on the unit circle (`M = 251`, half-width `3.8·10⁻⁸`, 1024²) the strongest line is the unit circle: 606 stars, 17× chance. Every plane of palindromic polynomials has the unit circle in its locus, so the circle's stars belong to many planes; `find_lines` counts all the stars near a traced curve, whichever plane they're in, so it is found whole from any of them.

**`stars_of(render)`.** These are the distinct best polynomials of the pixels. Each root is found by Newton's method from its lowest-residual pixel, and only roots inside the view are kept.

**`find_planes(stars, min, limit)`.** For each star, its 8 nearest stars (from a grid); each pair's plane is counted, with the stars that span it. All the stars of a line are in its plane, so each star and the next along the line span it, however the step between them changes. The planes with at least `min` (4) stars from such pairs are kept, the most first, at most `limit` (400), each as `Pencil::reduced` of two of its stars.

**`find_lines(stars, view, px, near, min_excess, min_stars, limit)`.**
- **Tracing:** each candidate plane's curve is traced from one of its stars both ways (`Pencil::walk` in θ, steps at most half a pixel) until it leaves the view, or forward only if it comes back round to the star (a closed curve). Then again from any of its stars that the pieces so far missed (the curve left the view and came back in), up to `PIECES` = 6 pieces. The pieces are kept apart: nothing is bridged across from one to another.
- **Following the drift:** a visible strand is a bundle of nearly identical curves (different progressions with the same step), and its stars drift slowly off any one of them: 0.1 px off at the start, 0.4, 0.8, 1.2, 2 px off over a few hundred pixels, still evenly spaced. So the line follows them. For every star within `TRACK + 6` px it notes how far along the curve it is and how far to the side (signed). Then, going out both ways from each piece's first star, each next star within `near` px of the line's current sideways offset is on the line and moves the offset half way to it (at most `TRACK` = 4 px). `drawn` is the curve shifted by that offset (along the normal from `Pencil::tangent`), interpolated between the stars that set it. Without this, lines broke into pieces wherever the drift passed `near`. With it, a dense test view (order 4, `M = 165`, 768², about 3 stars per 100 px²) went from lines in up to 9 pieces with up to 157 stars to whole lines with up to 199.
- **On or beside:** stars 3–6 px from the drawn line measure the local density, giving `excess = on / (beside · near / 3)`.
- **Keeping:** a curve is kept if `excess ≥ min_excess` (3) and it has at least `min_stars` stars. Then a greedy pass takes the line with the most stars not already on a chosen line.
- **Drawing:** `parts` are the stretches from star to star, bridging gaps up to 4 times the line's typical spacing between its stars (at least 24 px, at most a quarter of the view), drawn 24 px past the end stars. Some lines' stars are 20–70 px apart, while a flower's empty middle is a far wider gap, so lines don't cross it.
- **Results on the "Bugs" renders:** the circle comes out as the strongest line in each: 967 stars at 17.8× chance (the whole circle), 230 at 6.6× and 241 at 7.4× (right across the view, through the bright stars), with the flowers' field lines around it.
- **Speed:** about 1 s for 26k stars (1024²), up from 0.6 s when only progressions were tried. The explorer runs it on a background thread for each shown render.

**Following a line (`LocusPath`).**
- **What it is:** the root of `cos θ·p + sin θ·q` from `(a0, z0)` to `a1`, with an arc-length table of about 2000 steps. The project file holds it as `p;q;θ0;re;im;θ1;angle`; version 0.4.0 wrote `p;q;t0;re;im;t1` along `p + t·q`, which `from_text` still reads (θ = arctan t).
- **Points along it:** `point_at(frac)` looks up θ by length and finishes with Newton's method, so every point is on the locus, and the ends are exact.
- **Editing:** `split`, `join` and `reversed` support the waypoint edits, and `with_length` lengthens or shortens it at its end (the last walk step trimmed back to the length asked for).
- **Finding one (`VideoProject::find_follow(i, heading, length, …)`):**
  - It renders a square one frame height across around waypoint `i`, at the frame's pixel size and the waypoint's max coefficient (so the stars are as dense as in the video, a few per hundred pixels, which is what `find_lines` needs), and runs `find_lines` on it. If that finds nothing, it tries a square 2.5 times as wide (at most 1200 px).
  - Of the lines whose drawn part passes within 0.1 frame heights of the waypoint, it takes the one, and the way along it, with the best `cos(angle to heading) − 2·distance/tolerance`: near the waypoint, and heading the way asked. `FoundLine::stretch` then follows it for `length`.
  - Around the root of `12x² − 7x + 5` (order 4, `M = 167`, half-width `3·10⁻⁵`, 360 px frames), a path found this way 1.4 frame heights long carried 4× as many stars within ¾ px as chance, in the first frame's render.
- **Applying it:** `set_follow` moves waypoint `i` onto the start and puts waypoint `i + 1` at the end, at waypoint `i`'s half-width (the pan doesn't zoom). `line_length(i, seconds)` is the length a pan of that many seconds covers at the segment's speed (half a frame short of the whole number of frames, so rounding can't add one), and `set_line_seconds` re-stretches the path to it.
- **Runs of segments** following lines are one line carried on: `LocusPath::continued` starts where the path before ends (same pencil, θ and point), and `carries_on` checks that. `set_follow` never moves a waypoint that the line before placed. `insert_halfway` on a followed segment splits its path and puts the new waypoint exactly at the first half's end. `continue_line(i, seconds)` makes segment `i` carry on the line before it (ticking follow line there does this, with no render).
- **`tidy_lines(before)`** puts things back after an edit, in order along the path: a segment in a run that no longer carries on from the one before is rebuilt with `continue_line`; a finish (or half-width) off its line's end gets `set_line_seconds` with its length from `before`; a run's start moved off its line is returned, to look for the line again. Everything is compared within `1e-9·hw + 1e-14·|z|` (the same root, found twice), so a settled path is left alone. An earlier version re-found every segment's line from its start: the middle waypoint of two followed segments was then moved by both in turn, for ever.
- **In the video window** ([src/app/video.rs](../src/app/video.rs)): ticking follow line looks for the line heading towards the next waypoint, for as long as the straight pan took. The waypoint at the end of a followed segment is greyed out (`placed_by_line`). The segment's length is edited in seconds; changing it or the pan speed calls `set_line_seconds`. `keep_on_lines` runs `tidy_lines` after every frame's edits, with the seconds from before them, and starts `find_follow` for a run whose start moved. A waypoint's centre and half-width are only taken from its text boxes when they were just typed in: re-reading them every frame put back a finish that a line had just moved (which capped a pan's length).

**Not covered.**
- Lines too faint to beat 3× chance at the current max coefficient and zoom aren't drawn, even if they'd show at another one.
- **Orbs** hide lines. A polynomial with a repeated root, such as the square of a flower's quadratic (`(12x² − 7x + 5)² = 144x⁴ − 168x³ + 169x² − 70x + 25`), is tiny all round that root, and once the max coefficient allows it (169 here) it is the best polynomial for every pixel in a wide area: a smooth glow with no stars in it, so no lines either. Zooming into a line near a flower raises auto's max coefficient and can bring one in. `no_orbs` (see [What is searched](#what-is-searched)) keeps the stars, and so the lines.

---

## Zoom videos

The video window (user guide: [Making a video](USER-GUIDE.md#making-a-video)) renders a zoom through a list of waypoints, one frame at a time. Everything except the window is in the library ([src/video/](../src/video)), so the command line renders the same videos.

**The path** ([`ZoomPath`](../src/video/mod.rs)) is a list of views (`stops`), each pair joined by a segment with its own pan speed `s` (`pan[i]`, frame heights per frame). Frame `j` of a segment from half-width `h0` to `h1`, with centres `c0` and `c1`, has half-width `h0·(h1/h0)^(j/steps)`, so the zoom speed is constant. Its centre is

```
c = c1 + (c0 − c1) · (h − h1) / (h0 − h1)       (or linear in j when h0 ≈ h1: a pure pan)
```

The centre moves in proportion to the half-width, so the end point's position on screen, `(c1 − c) / h`, moves steadily to the middle: an end point visible at the start of a segment stays visible throughout it. It also means the centre crosses the screen at a constant speed, `|dc| / 2h = |c1 − c0| · |d ln h| / 2|h0 − h1|` frame heights per frame. Summed over the segment, the pan covers `P = |c1 − c0| · |ln(h0/h1)| / 2|h0 − h1|` frame heights (`|c1 − c0| / 2h` for a pure pan). So the segment takes

```
steps = ceil( max( |ln(h0/h1)| / ln(rate),  P / s ) )
```

frames, which keeps both the zoom and the pan within their speeds.
- **Waypoints:** each one is shown exactly, at frame `stop_frame(i)`. `locate(k)` gives the segment and fraction for any frame.
- **Following a line** (`line[i]`, a [`LocusPath`](../src/lines.rs)): the centre goes along the line instead of straight. It sits at `point_at(1 − a)`, where `a = (h − h1)/(h0 − h1)` is the fraction above. Each stop's offset from the path's end, `c − p`, is blended in linearly, so the ends are exactly the stops even if one was moved later. `|c1 − c0|` in `P` becomes the length along the line plus the change in offset (`ZoomPath::distance`), so the pan speed is measured along the curve. `VideoProject::find_follow` finds it and `set_follow` applies it (see [Lines of stars](#lines-of-stars)).
- **Frame size:** the half-width is half the frame's *height*. Widescreen frames widen the region to the frame's aspect ratio ([`frame_region`](../src/video/mod.rs)).

**The max coefficient between waypoints.** It's set at the waypoints, and every frame between takes a value from a curve through them, with the frame number as x. The curve is monotone cubic Hermite interpolation ([`smooth`](../src/video/mod.rs): PCHIP, with Fritsch–Carlson slopes). It has no kinks at the waypoints, never overshoots, rises or falls steadily wherever the waypoint values do, levels off where they turn, and is a straight line through collinear points.
- **The curve** ([`max_at`](../src/video/mod.rs)) is through `ln M`. Holding the density steady needs `M` to grow roughly like a power of the magnification, and `ln h` is linear in the frame number, so `ln M` is too: between two waypoints `M` rises by the same factor every frame. Measured against `choose_auto` run on every frame of three zooms from the whole view (to 2·10⁻³, 10⁻³ and 10⁻⁴), this curve runs at most about 10% above it mid-zoom and matches it at the ends. Per-frame auto was dropped because its choices fluctuate: it sometimes fell during a zoom in, or jumped up.
- **Auto at a waypoint** ([`auto_maxes`](../src/video/frames.rs)) runs `choose_auto` on the waypoint's region at the video's resolution, with no work limit. Along a segment that zooms in, the result is raised to at least the previous waypoint's value, and along a zoom out lowered to at most it.
- **Keeping a flower the same size** ([`keep_flower`](../src/video/mod.rs)): near a quadratic number the dark flower's radius is about constant / M, so a segment that keeps the flower size multiplies `M` by its zoom, and `max_at` follows that straight line on the log scale.

**One colouring for the whole video** ([`Colouring`](../src/video/frames.rs)): a single `Style`, plus how its scale is chosen.
- **Each frame on its own** (the default for the residual brightness): every render's own percentiles and length/height range.
- **Steady brightness** (`steady`): each waypoint's frame is rendered on its own (never from patches) and its `Levels` measured. Every frame then gets the brightness levels of its segment's two ends, mixed by how far along the segment it is ([`held_scale`](../src/video/mod.rs)).
- **The length/height scale** (`LhScale`): each frame's own range; one range for the whole video from the lowest at any waypoint to the highest (`Waypoints`, the default, which also needs the waypoints' levels); or a range set by hand (`Fixed`). Values outside the range take the colormap's ends.
- **Pans keep their colours** ([`Colouring::pan_scale`](../src/video/frames.rs)). [`ZoomPath::pan_run`](../src/video/mod.rs) finds the run of consecutive segments that don't zoom (`zooms` is false: the half-widths agree to 1 part in 10⁶) that a frame is in, counting a waypoint between a pan and a zoom as part of the pan. Every frame of the run is coloured on one scale: the mean (`Scale::mix`) of the scales the rules above give its waypoints' frames, each from that waypoint's levels. A sample's colour then depends only on its render, so with reuse a pan's samples are coloured once (see below). The scale can step where a pan meets a zoom.
- `Colouring::needs_levels(path)` says whether the waypoints' levels must be measured (for steady brightness, a length/height scale from the waypoints, or any pan); `Colouring::scale` gives the scale for a render of a frame.

**Fading between max coefficients.** `M` is fractional between waypoints, but the allowed coefficients only change when it passes a member of the set. [`fade_between`](../src/video/mod.rs) finds the max coefficients either side, `lo = floor(M)` and `up` (the next member above it), and the fraction `t = ln(M / L) / ln(up / L)`, where `L` is the largest member up to `lo`. With fading on, the frame is rendered with both, each coloured with its own percentiles, and cross-faded by `t`. So the stars of each new coefficient fade in over the frames until `M` reaches it, instead of all appearing at once. That costs up to twice the render time. At a whole `M` (`t = 0`), one render is enough. Without fading, the nearer of `lo` and `up` is used.

**Reusing renders between frames** ([reuse.rs](../src/video/reuse.rs), on by default). Consecutive frames overlap almost completely, so the plane is rendered in **patches**. Each patch is a render on a fixed square grid, at one max coefficient, covering a run of consecutive frames, with spacing at most the finest frame's pixel spacing (divided by the smoothing factor). Each frame is cut out of its patch and averaged down to its pixels.
- **The ladder.** At large `M`, the frame's max coefficient changes every frame, which would leave nothing to share. So with reuse, `M` fades between the rungs of a ladder ([`ladder`](../src/video/reuse.rs)) instead of between neighbouring members of the set.
  - **Rungs:** the ladder has every member while they're more than `q = e^(g/(n+1))` apart, then members about `q` apart, plus the waypoints' own values. Each rung then allows `e^g` times as many polynomials as the one below.
  - **Step sizes:** `g` is the **Coefficient steps** setting, `COEF_STEPS`: fine (`g` = 0.125, 13% more polynomials, `M` +3% at order 3), medium (the default, 0.25: 28%, +6%) and coarse (0.5: 65%, +13%).
  - **Zoom per rung:** since `M ∝ h^(−2/(n+1))` roughly (see above), each rung serves a zoom of about `e^g` on either side. At `g = 0.5`, that's the cheapest span for a patch.
- **The grid.** A patch's samples are the multiples of its spacing `d`, stored as integer offsets (`left`, `top`). So patches with the same spacing, such as consecutive patches of a pan, sample identical points where they overlap, and changing patch can't make the stars jump.
- **Planning** ([`plan`](../src/video/reuse.rs)). The whole path is known in advance, so the patches are planned before rendering. Going through the frames in order, each rung's current patch is extended to the next frame that needs it: it grows to the bounding box of the frames' pixel areas, and gets finer if the new frame needs that. It's extended as long as its pixels per frame fall and it stays under `PATCH_FRAMES = 6` frames of pixels (and `MAX_RENDER_PIXELS`); otherwise a new patch starts.
  - In a zoom by `Z`, a patch costs `Z²` frames of pixels for `ln Z / ln(rate)` frames. That's cheapest at `Z = √e ≈ 1.65`, which matches a rung's span. At 1.02 per frame, that's about 25 frames for 2.7 frames of pixels.
  - A frame that needs the patch's own spacing (to 1 part in 10⁶), as every frame of a pan does, always extends it, without the cap. A pan at one max coefficient is then one patch, however long, and its size costs nothing because of the blocks.
- **Blocks.** A patch is rendered in square blocks of `BLOCK = 128` samples (a multiple of the engine's largest tile), counted from its top left corner and cut short at its edges ([`fill_blocks`](../src/video/reuse.rs)). For each frame, the blocks its window touches that aren't rendered yet are merged into a few rectangles ([`rects`](../src/video/reuse.rs): runs along each row, joined with the same run on the rows below), and each rectangle is one `render_axes` call, split into blocks afterwards. After the frame, only the blocks the next frame touches are kept. A zoom's first frame renders its patch in one go, as before; a pan renders the strip coming into view, and nothing outside the frames' path (the old rectangle around a diagonal pan was about twice the area swept). A path that comes back over the same ground renders it again, which keeps the memory down. [`gather`](../src/video/reuse.rs) copies a frame's window out of the blocks, the same as cropping the whole patch's render.
  - **Block size:** 64, 128 and 256 measured within 15% of each other on the pans below; 64 was slowest.
- **Pan frames** ([make.rs](../src/video/make.rs)). In a run of pans with reuse (and no transform), each block is also coloured once on the pan's scale ([`colour_blocks`](../src/video/reuse.rs), again a few rectangles at a time, using `Stats::values`: the per-pixel values without percentiles), and the colours are kept with the blocks until the run ends. A frame is then its blocks' colours gathered ([`gather_rgb`](../src/video/reuse.rs)) and averaged down ([`average_down`](../src/video/reuse.rs), the second half of `add_frame`). That skips the percentiles and colouring of every sample in every frame, which took over 90% of a pan's time. The frames match the preview's (which colours the frame's windows on the same scale) to within 1 in 255, from rounding in the sample spacing per window.
  - **Measured** (`examples/pan_bench.rs`, 12 cores, the user's "line pan" project: order 3, max coefficient 421, 2 × 2 smoothing, a curved pan along a line of stars):

    | | before | now |
    |---|---|---|
    | 720p, 90 frames, fading between 421 and 425 | 27.1 s | 5.2 s |
    | 720p, 90 frames, one max coefficient | 14.1 s | 3.1 s |
    | 1080p, 300 frames, one max coefficient | 76.5 s | 10.5 s |

    Before, a 1080p frame took 0.74 s to search in full, then per frame 25 ms to crop, 99 ms for the percentiles, 103 ms to colour and 8 ms to average down; the search was about 2% of the total. Now the median frame takes 16 ms at 1080p (3 ms at 720p without smoothing), plus the new blocks' search and colouring.
- **Auto on pans** ([`auto_maxes`](../src/video/frames.rs)): an auto waypoint with the same half-width as the one before keeps its max coefficient, so a pan isn't rendered at two rungs and faded (in the measured project auto chose 421 and 425 at the two ends, which doubled the work).
- **Making a frame** ([`add_frame`](../src/video/reuse.rs)):
  1. Crop the patch to the samples whose cells overlap the frame.
  2. Compute the percentiles with [`Stats::binned`](../src/colour.rs) and colour the crop. It doesn't sort every pixel. Instead it reads a table of 16 385 percentiles off a 65 536-bin histogram spanning the 0.2–99.8% points of a sample, and sorts the few pixels outside that range. That's exact to about 10⁻⁴ in ln(residual), and parallel. An earlier version took the percentiles from a 65 536-pixel sample instead. The sample differed every frame, which made the exposure jitter by a few percent.
  3. Average it down with a separable box filter: each frame pixel's cell takes the source cells it overlaps, weighted by the overlap, in linear light.
  4. Cross-fade the frame's renders ([`cross_fade`](../src/video/mod.rs)) in display brightness (the 8-bit values), as video dissolves are. Mixed in linear light, a star fading in brightens on screen like `t^(1/2.2)`: quickly at first, then slowly. That makes a pulse at every rung, which got worse with finer steps.
- **Same samples in the frame preview.** The video window's frame preview renders only the window of each patch that covers its frame, at the patch's own sample points ([`render_axes`](../src/engine.rs) takes explicit axes). So it matches the video exactly, at about 1–2.7 times the cost of rendering the frame directly.
- **Measured** at 1280 × 720 on 12 cores, order 3, auto max coefficients, with fading (`bench_reuse` in the old video maker). It also measured flicker in two ways (0–255 scale, lower is steadier):
  - **Exposure jitter:** the mean |second difference| of the frames' mean brightness.
  - **Frame-to-frame change:** each frame is mapped onto the next by the path's exact motion and compared, as mean |luma difference|. This includes stars genuinely fading in.

  | | time | exposure jitter | frame-to-frame change |
  |---|---|---|---|
  | **zoom** ×10 into the flower around (1 + i√2)/3, `M` 49 → 155, 118 frames | | | |
  | every frame separately | 163 s | 0.38 | 4.42 |
  | every frame separately, 2 × 2 smoothing | 621 s | 0.25 | 4.38 |
  | reuse, coarse steps | 25 s (6.6×) | 0.12 | 3.46 |
  | reuse, medium steps | 25 s (6.4×) | 0.17 | 3.48 |
  | reuse, fine steps | 37 s (4.5×) | 0.18 | 3.63 |
  | **pan** of half a frame height at `M` = 62, 52 frames | | | |
  | every frame separately | 25 s | 0.12 | 0.92 |
  | every frame separately, 2 × 2 smoothing | 95 s | 0.05 | 0.95 |
  | reuse (any steps: one patch) | 1.8 s (14×) | 0.07 | 0.62 |

  - **Per-frame overhead:** after the patches are rendered, each render a frame uses costs about 40 ns per pixel (crop, percentiles, colouring, averaging down), plus encoding. The time estimates include this.
  - **Quality:** on frames at a waypoint, where both methods use the same max coefficient, reuse and separate rendering are equally far from a 3 × 3 smoothed reference (about 25 dB PSNR each). The low PSNR is due to the single-pixel stars, not to either method, and the images look the same.

**The waypoint strip** (in [app/video.rs](../src/app/video.rs)). Each waypoint's frame is rendered at thumbnail size (90, 135 or 180 pixels high), on its own: at the waypoint's own max coefficient, without reuse or smoothing. A thumbnail's renders are kept with the `LevelsKey` they were made for (order, coefficients and the frame's jobs), so a change re-renders only the thumbnails whose search changed, 400 ms after the last change, the selected one first. Colour changes only recolour. With a colour scale measured at the waypoints, the strip measures it from the thumbnails themselves, which is close to but not exactly the video's.

**No render memory.** The old video maker kept up to 3 GB of renders to avoid repeating searches; to keep the memory use down, the app keeps only what's on screen: the explorer's image, the thumbnails' renders and the frame preview's. Only the waypoint `Levels` measured by the frame preview are cached (64 of them, since they're small), and rendering a video uses them instead of measuring those waypoints again.

**Time left.** [`Frames::frame_secs`](../src/video/frames.rs) estimates each frame's time: its search work (pixels × steps per pixel), using the time per unit of work measured by the latest frame preview (or the strip), plus the overhead. With reuse, each block's work counts at the frame that renders it (following the same keep-what-the-next-frame-needs rule), and a pan's frames cost `PAN_FRAME_SECS` per pixel plus `COLOUR_SECS` per new sample instead of the usual overhead. The progress display scales the time so far by (estimated total − estimated so far) / estimated so far. So later frames, with larger max coefficients and more work, count for more, and any error in the time per unit of work cancels out. That's also why the command line, which measures nothing beforehand, gets the same estimates.

**Each frame** ([`make_video`](../src/video/make.rs)):
1. If the colouring needs them, the waypoints' levels not known yet are measured first, each from its frame rendered on its own.
2. `Frames::needs` gives the max coefficient(s) and their weights in the fade: rungs of the ladder with reuse, members of the set without.
3. With reuse, the blocks of the frame's patches that it needs and that aren't rendered yet are rendered (`render_axes` on all cores), and afterwards only the blocks the next frame needs are kept. On a pan, the new blocks are also coloured, and the frame is made from the blocks' colours (see Pan frames above), skipping step 4's colouring. Without reuse, the frame's region is rendered once per max coefficient, with smoothing sampling `aa` × `aa` times per video pixel.
4. `Frames::finish` colours the renders with the video's style, each on the scale `Colouring::scale` gives it. With reuse, `add_frame` averages each render down and `cross_fade` mixes them. Without reuse, the renders are cross-faded and [`downsample`](../src/video/mod.rs) averages each `aa` × `aa` block. Averaging is in linear light (γ 2.2, via lookup tables, across all cores), so small bright stars keep their brightness rather than turning grey. Cross-fades are in display brightness (see above).
5. The frame goes into the `.mp4`, and/or is written as a compressed PNG (`frame_00000.png`, …), as the project's format says.
6. The callback gets the frame (the app shows it and updates the progress; the command line prints progress every 2 s).

**Encoding** ([`Mp4Out`](../src/video/mod.rs)):
- **Colour conversion:** RGB is converted to I420 with BT.709 limited-range coefficients, matching the VUI flags written into the stream.
- **Encoder:** the [`openh264`](https://crates.io/crates/openh264) crate compiles Cisco's OpenH264 encoder from source into the exe.
- **Rate control:** the encoder uses OpenH264's quality mode with a fixed quantiser (`QpRange::new(qp, qp)`), so every frame gets the same quality and the file is as big as the content needs. Frame skipping is off, and there's a keyframe every 2 s. The bit-rate setting is only a ceiling. Star fields are close to the worst case for video compression: thousands of single-pixel points, all moving. A fixed bit rate either blurs them badly or wastes space on easy frames. The quality presets are QP 26 / 20 / 16 / 10. On a 720p zoom (decoding every frame and comparing with the rendered frames) they measured:

  | QP | bits per pixel per frame | PSNR(Y) |
  |---|---|---|
  | 26 | 1.45 | 35.3 dB |
  | 20 | 2.26 | 40.8 dB |
  | 16 | 2.92 | 44.5 dB |
  | 10 | 3.69 | 48.0 dB |

- **Background detection and adaptive quantisation are off.** Both are on by default in OpenH264 and are meant for camera video. Background detection copies blocks it judges to be static background from the previous frame. In a zoom to 2.4e-8 into faint, regular rows of stars, it left 16 × 16 blocks of stars displaced or behind until the next keyframe. On that zoom's last 40 frames, the worst block's mean |luma error| at QP 20 fell from 5.5 to 2.5, with a slightly smaller file. Adaptive quantisation made no measurable difference there.
- **Muxing:** the [`mp4`](https://crates.io/crates/mp4) crate writes the container. Its samples are AVCC: NAL units with 4-byte length prefixes instead of Annex B start codes. The SPS and PPS go into the `avcC` header and are left out of the samples, so the file is created when the first frame arrives, which is when they're known.
- **Stopping early:** `write_end` still runs when the render is stopped, so a stopped video plays. Stopped before the first frame, the file is deleted.

### Pausing and resuming

Every stop part way is a pause: the video so far is finished and playable, and `VideoJob::make` records it in `projects/<name>.afpaused` in the settings folder. That file is the project as it was rendered (the usual `key<tab>value` lines) plus `done`, `mp4` and `pngs`. Resuming makes the video from that copy, not the current project, so frames rendered before and after a pause always match. Finishing the video deletes the record; starting it again from frame 0 deletes it first.

`make_video(…, start, …)` carries on from frame `start`:
- **MP4:** `Mp4Out::resume` reads the old file and copies its samples into `<name>.mp4.part`. A fresh encoder adds the new frames, starting with a keyframe, and `finish` renames the `.part` file over the old one. Until then the old file is untouched, so a crash while resuming loses nothing. The file has one SPS/PPS for every frame. A new encoder with the same settings produces the same bytes, and `push` checks this on the first new frame.
- **PNG frames:** carry on in the same folder.
- **Reuse:** blocks are rendered (and on pans, coloured) when first needed, so those that span the pause are rendered again. Renders are deterministic, so the frames are identical to an uninterrupted run (the tests compare the PNGs byte for byte).
- **Levels:** the waypoints' levels are measured again (or taken from the app's preview cache).

The app reads the project's `.afpaused` file when its name changes, and the command line reads it in `video()`. Both use the same file, so either can resume a video paused in the other.

**Video projects** ([project.rs](../src/video/project.rs)) are `key<tab>value` text files, `projects/<name>.afvideo` in the settings folder, with one `wp` line per waypoint (name, centre, half-width, max coefficient, auto, pan speed, keep-flower and the followed line to the next: `p;q;θ0;re;im;θ1;angle`, see `LocusPath::to_text`, or blank; 0.4.0's `p;q;t0;re;im;t1` still reads). Unknown keys are ignored and missing ones take their defaults, so files move freely between versions. The old video maker's `.path` files open as new projects, with their first waypoint's colouring for the whole video.

**Licensing.** OpenH264's source is BSD-licensed. H.264 itself is covered by patents. Cisco pays the licence fees only for its own prebuilt OpenH264 binaries, not for builds compiled from source like this one. For personal, non-commercial use this is rarely a concern. For commercial distribution, check the rules that apply to you.

---

## Command line

```powershell
dist\algfrac.exe --order 4 --maxcoef 32 --centre 1.9,0.19 --halfwidth 0.16 --width 1024 --out spiral
```

This writes `spiral.png` and `spiral.algf`, and prints progress with a time estimate:

```
algfrac: order 4, coefficients integers |c| <= 32
  region re [1.74, 2.06]  im [0.03, 0.35]  ->  1024 x 1024 px on 12 threads
  per pixel: ~2176 steps (direct search: table 4160 + ~137312 queries), vs 1.142e9 polynomials brute force
  predicted: ~16.207 algebraic numbers per 100 px^2
  memory: ~32 MB working set
  ...                                    (progress every 2 s: % done, time left)
  done in 15.53s (67500 px/s)
```

| option | meaning | default |
|---|---|---|
| `--centre RE,IM` `--halfwidth H` | square region around a centre | |
| `--re MIN,MAX` `--im MIN,MAX` | explicit ranges (non-square is fine) | `-2,2` / `-2,2` |
| `--order N` | highest power | 3 |
| `--maxcoef M` | coefficients in `[−M, M]` | 8 |
| `--coefs SET` | which coefficient sizes are allowed (with either sign, and 0): `ints` (1, 2, 3, …), `primes` (1, 2, 3, 5, 7, …), `fib` (1, 2, 3, 5, 8, …), `odd` (1, 3, 5, …), `triangular` (1, 3, 6, 10, …), `squares` (1, 4, 9, …), `cubes` (1, 8, 27, …) or `pow2` (1, 2, 4, 8, …) | `ints` |
| `--nozero` | don't allow 0 as a coefficient, so every power appears | |
| `--zeroroot` | allow `c0 = 0` (polynomials `x·q(x)`), so `X = 0` counts as a root | |
| `--noorbs` | skip polynomials with a repeated root (no orbs; see `Coefs::no_orbs`) | |
| `--legacy` | the conjugate quadratic variant (see above) | |
| `--width W` | pixels along the real axis. The height follows the aspect ratio. | 512 |
| `--colour pow\|log\|len\|hgt\|fft\|acf\|radon\|logpolar` | what to plot (see Colouring): the last four are transforms of the `pow` picture, and `--max`/`--min` then apply to the transform's values | `log` |
| `--n N` | exponent for `pow` and for shading | 1 |
| `--max P` (or `--clip P`) | brightness percentile mapped to full brightness | 99.5 |
| `--min P` | brightness percentile mapped to black | 0 |
| `--colormap NAME` | `bone gray hot copper pink spring summer autumn winter cool jet parula inferno magma plasma viridis turbo hsv sinebow neon acid candy cosmic` | `bone` |
| `--invert` / `--noshade` | reverse the colormap / don't shade `len`/`hgt` | |
| `--logpoly` | spread `len`/`hgt` over the colormap on a log scale | |
| `--sharp` | brightness at each pixel's centre instead of averaged over the pixel (smooth stars) | |
| `--gamma G` | `x → x^(1/G)` before the colormap; above 1 brightens midtones | 1 |
| `--cycles C` / `--shift S` | run through the colormap `C` times / shift along it by `S` (a fraction of it) | 1 / 0 |
| `--brightness B` / `--contrast K` / `--saturation S` | final-colour adjustments (see Colouring) | 0 / 1 / 1 |
| `--out NAME` | output name (`NAME.png`, `NAME.algf`) | `algfrac_out` |
| `--nodata` | skip the `.algf` file | |
| `--numberline` | draw the number line along the real axis | |
| `--threads T` | worker threads | all cores |

The command line's PNGs are written uncompressed (byte for byte as the old `algfrac.exe` wrote them), so they are about 3 bytes per pixel. Re-save them in any image editor to shrink them. The app's are compressed.

### Rendering a video project

```powershell
dist\algfrac.exe video "Spiral dive"          # a project saved in the app, by name
dist\algfrac.exe video D:\shared\dive.afvideo # or a project file
dist\algfrac.exe video --list                 # the saved projects
```

It renders the project exactly as the app's Render now would (the same `make_video`), after choosing the automatic max coefficients again. `--out FOLDER` writes it somewhere other than the project's folder, and `--threads T` limits the worker threads. It prints the frame, the size so far and the time left every 2 s. Ctrl+C pauses after the current frame and keeps the video so far, and `--resume` carries on with it (see [Pausing and resuming](#pausing-and-resuming)); a second Ctrl+C stops at once. While a project has a paused video, it refuses to start without `--resume` or `--restart`, so a long render isn't lost by mistake. Rendering long videos this way (overnight, say) leaves the app free.

### `.algf` data format

The `.algf` file holds the raw results, for analysis or custom colouring in other tools ([src/algf.rs](../src/algf.rs) reads and writes them). The old explorer also kept one with each saved place; the app doesn't use them. It is little-endian:

```
"ALGF"                                  4 bytes
u32 version (= 2)
u32 width, u32 height, u32 order, i32 maxcoef, i32 reserved (always 1)
u32 coefset (0 = ints, 1 = primes, 2 = fib, 3 = odd, 4 = triangular, 5 = squares, 6 = cubes, 7 = pow2)
u32 flags (bit 0 = conjugate variant, bit 1 = 0 not allowed, bit 2 = c0 = 0 allowed, bit 3 = no orbs)
f64 re_axis[width]                      left to right
f64 im_axis[height]                     top row first
f64 residual[height*width]              row-major, top row first
i32 coeffs[height*width*(order+1)]      [c0 … cn] per pixel
```

For example, in Python with NumPy:

```python
import numpy as np
b = open("spiral.algf", "rb").read()
w, h, order = map(int, np.frombuffer(b, "<u4", 3, 8))
o = 36
re  = np.frombuffer(b, "<f8", w, o);        o += 8 * w
im  = np.frombuffer(b, "<f8", h, o);        o += 8 * h
res = np.frombuffer(b, "<f8", w * h, o).reshape(h, w);  o += 8 * w * h
coeffs = np.frombuffer(b, "<i4", w * h * (order + 1), o).reshape(h, w, order + 1)
```

---

## Performance

12-core PC, 256×256 unless stated, timed with `algfrac` (which reports to the nearest 0.1 s). "Brute force" is the number of polynomials per pixel that trying every one would need. "Before" is version 0.4.1, without sphere decoding.

| settings | brute force | before | now |
|---|---|---|---|
| order 3, M 32 | 1.8×10⁷ | 0.1 s | 0.1 s |
| order 4, M 16 | 3.9×10⁷ | 0.3 s | 0.2 s |
| order 4, M 32 | 1.2×10⁹ | 1.4–1.5 s | 0.9 s |
| order 4, M 32, 1024×1024 | 1.2×10⁹ | 12.6 s | 8.3 s |
| order 5, M 12 | 2.4×10⁸ | 0.2 s | 0.2 s |
| order 6, M 8 | 4.1×10⁸ | 0.5 s | 0.3 s |
| order 8, M 4 | 3.9×10⁸ | 0.6 s | 0.6 s |
| order 8, M 10, centre 0.5+0.5i, half-width 1.5 | 7.6×10¹¹ | 103 s | 85 s |
| order 8, M 10, 128×128 off the real axis (0.3+0.7i, half-width 0.2) | 7.6×10¹¹ | 6.3 s | 1.2 s |

These wide views gain little: each pixel's best polynomial is far away, so there are many polynomials in the ball (see [Sphere decoding](#sphere-decoding-all-the-coefficients-at-once)). Before the lattice search was added, the order 4–8 rows took 3–6× longer. The steps printed at start-up (and shown in the GUI) are the work of the lattice and direct searches. Sphere decoding is usually far cheaper deep in, where `work_per_pixel` gives the real work.

**Deep views** ([tiles](#tiles-one-search-per-tile)). Order 3, a 1280 × 720 frame of width 10⁻⁷, 12-core PC:

| max coefficient 3000 | first version | pixel by pixel, lattice search | tiles, lattice search | now (sphere decoding) |
|---|---|---|---|---|
| centre −0.62 + 0.71i | ~23 min | 17 s | 0.03 s | **0.02 s** (64 px tiles), the same polynomial at all 921 600 pixels |
| centre 0.53 + 3×10⁻⁶ i (near the real axis) | ~3.3 h | ~2 min | (not used: pixel by pixel) | **0.1 s** (pixel by pixel) |

"First version" was dominated by the first pixel of each row, which used to start without a bound and so ran the direct search, building a 36-million-entry table. The table is now also allocated only when needed, instead of up front for every thread (860 MB each at max coefficient 3000).

Speed-up of the automatic choice over pixel by pixel with the lattice search, on a 384 × 96 strip of a 1280-wide view centred on −0.62 + 0.71i (`bench_deep`):

| view width | 10⁻² | 10⁻³ | 10⁻⁴ | 10⁻⁵ | 10⁻⁶ | 10⁻⁷ | 10⁻⁹ |
|---|---|---|---|---|---|---|---|
| max coefficient 155 | 7× | 20× | 26× | 29× | 28× | 31× | 33× |
| max coefficient 1000 | 6× | 29× | 45× | 107× | 120× | 135× | 138× |
| max coefficient 3000 | 15× | 16× | 85× | 118× | 299× | 255× | 290× |

Before sphere decoding, max coefficient 1000 and 3000 at widths 10⁻² to 10⁻³ gained nothing (they were searched pixel by pixel), and the deepest views gained 83× and 155×. On these small strips the deepest times are a few milliseconds, so those ratios vary by about 25% between runs. Run it with `cargo test --release --lib bench_deep -- --ignored --nocapture` (set `ALGFRAC_DEEP_MAX` for another max coefficient).

**Zooms with auto max coefficient** (root density 4, so the stars stay equally dense). These views are along four zoom paths, timed on 384 × 96 strips and scaled to a 1080p frame (`bench_auto`). "Before" is the best method without sphere decoding, as version 0.4.1 chose it.

| view | max coefficient | pixel by pixel, lattice search | before | now | faster by |
|---|---|---|---|---|---|
| order 4 near −0.052 + 0.987i, half-height 0.2 | 7 | 1.6 s | 0.45 s | 0.45 s | 1× |
| … half-height 2×10⁻² | 19 | 6.3 s | 0.53 s | 0.47 s | 1.1× |
| … 2×10⁻³ | 47 | 31 s | 0.80 s | 0.52 s | 1.5× |
| … 2×10⁻⁴ | 120 | 3 min | 1.7 s | 0.45 s | 4× |
| … 2×10⁻⁵ | 296 | 19 min | 5.5 s | 0.39 s | 14× |
| … 3×10⁻⁶ | 642 | ~1.8 h | 19 s | 0.42 s | 45× |
| order 3 near 0.260 + 0.966i, half-height 0.19 | 17 | 1.0 s | 0.23 s | 0.23 s | 1× |
| … 10⁻³ | 237 | 4.0 s | 0.34 s | 0.30 s | 1.1× |
| … 10⁻⁵ | 2327 | 35 s | 1.4 s | 0.29 s | 5× |
| … 10⁻⁶ | 7377 | 2.2 min | 4.7 s | 0.38 s | 12× |
| … 10⁻⁷ | 23 808 | 11 min | 18 s | 0.54 s | 34× |
| order 5 near −0.62 + 0.71i, half-height 0.2 | 4 | 1.5 s | 0.41 s | 0.40 s | 1× |
| … 10⁻² | 12 | 4.7 s | 0.65 s | 0.65 s | 1× |
| … 10⁻⁴ | 56 | 88 s | 1.6 s | 0.68 s | 2× |
| … 10⁻⁶ | 263 | | 14 s | 0.72 s | 20× |
| … 10⁻⁸ | 1235 | | 151 s | 0.80 s | 188× |
| order 7 near −0.62 + 0.71i, half-height 0.2 | 2 | 1.7 s | 0.48 s | 0.46 s | 1× |
| … 10⁻² | 5 | 9.7 s | 1.25 s | 1.26 s | 1× |
| … 10⁻⁴ | 16 | 4.6 min | 3.2 s | 1.8 s | 2× |
| … 10⁻⁶ | 51 | | 41 s | 1.8 s | 23× |
| … 10⁻⁸ | 162 | | 20 min | 2.2 s | 542× |

With sphere decoding, a 1080p frame at this density takes about the same time however deep the zoom: 0.3–0.5 s at orders 3 and 4, 0.7–0.8 s at order 5 and about 2 s at order 7. Before, it grew with the max coefficient. Blank cells were too slow to time.

Order 3 at the density auto would choose, 720p (`bench_huge`):

| max coefficient | width | 0.71 above the axis, before | now | 0.05 above the axis, before | now |
|---|---|---|---|---|---|
| 3000 | 1.4×10⁻⁵ | 0.3 s | 0.13 s | 1.9 s | 0.09 s |
| 10 000 | 1.2×10⁻⁶ | 0.7 s | 0.16 s | 2.8 s | 0.10 s |
| 35 000 | 10⁻⁷ | 1.3 s | 0.12 s | 4.3 s | 0.09 s |
| 100 000 | 1.2×10⁻⁸ | 1.7 s | 0.13 s | 7.3 s | 0.09 s |

**Per search**, sphere decoding against the other searches: see [Sphere decoding](#sphere-decoding-all-the-coefficients-at-once) (`bench_sphere`).

Run them with `cargo test --release --lib bench_auto -- --ignored --nocapture` (and `bench_huge`, `bench_sphere`; `ALGFRAC_BENCH_ORDER=7` runs one path of `bench_auto`).

## Accuracy

The results were checked pixel by pixel against an independent brute-force implementation on seven test grids (orders 1–4, `M` from 4 to 300, grids through exact algebraic points and through `X = 0`):
- residuals agreed to within 5×10⁻¹⁵ (rounding error), and to 6×10⁻¹⁴ relative for the conjugate quadratic variant;
- the coefficients found were never more complex than brute force's, and at tied pixels (about 3% of the test pixels) they were simpler, because of the tie rule above.

`cargo test --release --lib --bins` checks:
- both searches (direct and lattice) against brute force on orders 2–6 with every kind of coefficient set, including `c0 = 0`; the repeated-root test, and with orbs hidden all three ways of searching (pixel by pixel, lattice, tiles) against brute force over the polynomials without a repeated root;
- that the tile search (`collect`) lists exactly the polynomials within its radius, against brute force, and that tiled renders (tiles of 3 to 24 px, overfull ones split, and the automatic choice) match pixel-by-pixel renders at depths from 10⁻³ to 10⁻⁷, at auto's star density, across and hugging the real axis and outside the unit circle;
- that auto-density views with large max coefficients choose tiles and views near the real axis don't, and that renders are identical on 1 and 5 threads;
- that the colour lookup tables give the colours the per-pixel pipeline would, to within one table step;
- that the density model's root densities integrate to exactly `d` roots for each degree;
- the root finder;
- that the auto settings land near the target root density, and never decrease as you zoom in;
- the lines of stars: a plane is the same whichever two members span it, holds exactly its integer combinations, and its reduced pair spans it; a palindromic plane's locus stays on the unit circle, and the trace by angle passes through `q`'s root; around a flower (a root of `12x² − 7x + 5`, order 4) the lines found mostly hold a multiple of its quadratic, at least 3× chance, with points on their loci; the unit circle is found from the stars alone (order 4); the user's "cricle broken" view gives a line drawn right across, through its bright stars; at auto's density lines follow their drifting stars and mostly come out whole; a stretch of a line follows its locus exactly, survives the project file (and 0.4.0's), goes either way and can be lengthened; following a line keeps every frame's centre on it at the right number of frames, finds a flower's field line from a waypoint heading the way asked, sets the segment's length in seconds by moving the finish along the line, and keeps it through halving, deleting and reversing; waypoints inserted along a line make a run that `tidy_lines` leaves alone, lengthening its first part moves the rest along keeping their lengths, ticking follow line after a line carries it on, and moving a run's start asks for a new search; the mirrors: their equations, the simplest through a view (around e^(iπ/3): `|z| = 1`, `|z − 1| = 1`, `Re z = 1/2`), and traced as lines they lie exactly on their circles, right across the view, with stretches for videos on them;
- the zoom path, the max coefficient curve, the colour scales, `.mp4` and PNG-frame writing, short end-to-end videos with and without reuse, stopping before the first frame, and a video paused twice and resumed matching one made in one go (identical PNGs, an `.mp4` that decodes through the join), with its `.afpaused` record reading back (see [Zoom videos](#zoom-videos)); a pan's frames made from blocks coloured once matching the preview's, and stopping and carrying on in a pan giving the same frames; a diagonal pan's blocks covering far less than the rectangle around it, with windows gathered from blocks equal to the whole patch cropped; the block rectangles covering exactly the blocks; auto keeping the max coefficient along a pan; flying moving and zooming at the set speeds; fly tiles on the lattice (neighbours meeting, blocks of tiles rendered at their samples, scattered tiles grouped exactly), tiles on screen first and then those ahead, the guard holding a move onto unrendered ground or too far in but allowing one back, levels changing every 1.25 times of zoom and not before, and the fly speeds following the render rate;
- saved locations and groups, video projects and remembered settings reading back exactly, and files from the old programs (`tests/data/`) loading;
- the number line's ticks (labels never touch, and sit on their values, at depths down to 10⁻¹²) and where it's drawn (on the axis, or along the nearest edge);
- the compressed PNG writer.

`recolour_speed` prints the time to recolour 1024 × 1024. On real renders, the lattice search returns the same polynomial as the direct search on every pixel except exact ties (e.g. two polynomials with equal `Σ|ci|` giving exactly 0.0016). The density predictions are checked against exact counts by `cargo run --release --example density_check` (see [Predicting the density](#predicting-the-density-densityrs)).

## Limitations

- **Deep zoom**: coordinates are `f64`, so below a half-width of about `10⁻¹² × |centre|` neighbouring pixels become indistinguishable and the image turns blocky.
- **Table size**: tables are kept to 2²⁶ entries per thread (see [Meet in the middle](#meet-in-the-middle)). Above max coefficient 4095 at order 3, the direct search builds its table in chunks, which adds work.
- **Exactly on the real axis** views are slower than elsewhere, though far less than before sphere decoding. At 256 × 256, order 3 with max coefficient 3000, 10⁻⁷ wide and centred on e, takes 1.3 s (over 2 minutes before); order 5 with max coefficient 100, 10⁻⁶ wide, takes 9 s. There `|p(X)|` constrains only one direction, and the best residuals fall below the rounding tolerance, so many polynomials tie and all of them must be looked at.
- **Right at a fraction with a small denominator** on the real axis, such as 0.53, the multiples of its polynomial (`100x − 53`) all tie at 0. At large max coefficients there are millions of them: sphere decoding gives up, and the direct search takes minutes per pixel, as before. The pixels around it are quick.
- **Density predictions** are averages over the view. They don't see the holes around individual simple numbers, so a deep zoom into a hole holds fewer stars than predicted. Views exactly on the real axis at extreme zoom are least reliable, because the complex-root formula loses precision very close to the axis.
- **Coefficient sets** must be symmetric about 0 (true for every `CoefSet`, with or without 0), because the sign-symmetry trick relies on it.
- **Builds**: `build.ps1` is for 64-bit Windows and `build-mac.sh` for macOS 11+. Linux builds from source with `cargo build --release`, but no release builds are made for it.
