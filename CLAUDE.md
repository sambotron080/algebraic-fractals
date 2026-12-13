# Algebraic Fractals: notes for Claude Code

A Rust desktop app (eframe/egui 0.31) that draws the algebraic numbers as star-scapes,
saves locations in groups and makes zoom and pan videos. There is also a command-line
tool, `algfrac`.

Read these before changing anything substantial:
- [docs/DEVELOPER.md](docs/DEVELOPER.md): the source layout, how the search works,
  lines of stars, videos, file formats, performance and accuracy.
- [docs/USER-GUIDE.md](docs/USER-GUIDE.md): what every control does, from the user's side.
- [SPEC.md](SPEC.md): the original specification.

## Building and testing

### Windows (the main platform)
The build uses the GNU toolchain (`x86_64-pc-windows-gnu`) plus MinGW-w64 from WinLibs.
The GUI's Windows dependencies need MinGW's `dlltool` and assembler, and the minimal
Rust GNU toolchain doesn't include them.
- **Install once:**
  - Rust via rustup, with the `stable-x86_64-pc-windows-gnu` toolchain;
  - `winget install BrechtSanders.WinLibs.POSIX.MSVCRT --scope user`.
- **PATH:** each new shell needs cargo and MinGW on PATH. In PowerShell:
  ```powershell
  $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
  $w = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Directory -Filter "BrechtSanders.WinLibs*" | Select-Object -First 1
  $env:PATH = "$($w.FullName)\mingw64\bin;$env:PATH"
  ```
- **First build:** the first build on a new machine must run *without* `--offline`, so
  that cargo can download the crates. After that, `--offline` saves the network check.
- **Settings:** [.cargo/config.toml](.cargo/config.toml) sets the CPU target
  (x86-64-v2, so the .exe works on other PCs) and links the C++ runtime statically.
  Keep both.

### Commands
| What | Command |
|---|---|
| Tests (always release mode, since debug is far too slow) | `cargo test --release --lib --bins` |
| Run the app | `cargo run --release` |
| Command line | `cargo run --release --bin algfrac -- --help` |
| Shareable build | `.\build.ps1`: builds and fills `dist\` with both .exe files and a zip |
| macOS | `build-mac.sh`; see [docs/MAC.md](docs/MAC.md) |

- **Doc tests:** plain `cargo test` also tries to run the formulas in doc comments as
  code, so use `--lib --bins`.
- **build.ps1:** it fails if the app in `dist\` is still running, so close it first.
- **CI:** [.github/workflows/ci.yml](.github/workflows/ci.yml) runs the tests on
  Windows, macOS and Linux for every push to `main` and every pull request.
  [release.yml](.github/workflows/release.yml) makes the GitHub releases.
- **Lints:** there is no clippy setup. The code should build with no warnings.

## How the code fits together
DEVELOPER.md has the full table. In brief:
- **`src/engine.rs`:** the search for the simplest polynomial at each pixel (meet in the
  middle, lattice search, tiles, and sphere decoding in `src/engine/sphere.rs`, chosen
  per view by counted work). It is the speed-critical core, and its results must
  match a brute-force search exactly. Tests check this; keep them passing and add one
  for any new search option.
- **`src/lines.rs`:** lines of stars. It finds planes of polynomials (all a·p + b·q),
  whose roots share one curve, among a render's stars, traces those curves, and provides
  `LocusPath` for videos that follow a line. `src/mirrors.rs` predicts the simple mirror
  circles (the unit circle and the like) and traces them as lines the same way.
- **`src/video/`:** zoom paths, frame rendering, the project format and reuse of frames.
- **`src/app/`:** the GUI. `explore.rs` is the main window, `video.rs` the video window,
  `fly.rs` flying with the keyboard (tiles rendered around the view), and `popups.rs`
  and `widgets.rs` the shared parts.
- **`src/bin/algfrac.rs`:** the command line.
- **File formats:**
  - `.algf` render data (`algf.rs`), saved renders (`saved.rs`), video projects
    (`video/project.rs`) and settings (`settings.rs`).
  - Files saved by older versions must still open: new fields get defaults when they're
    missing.
  - The algf header's flag bits are listed in DEVELOPER.md.
- **`examples/`:** checking tools rather than part of the app. For example,
  `lines_check.rs` draws the found lines over a saved render.

## Ways of working on this project
- **Keep the docs up to date.** A new feature or change goes into the user guide, the
  developer guide and the README's feature list, in the same plain style.
- **Write for a general reader.** User-facing text (labels, tooltips, status messages,
  the guides) is plain British English ("colour"). Avoid jargon, or explain it when
  it's needed.
- **Measure before claiming.** Speed and accuracy claims in the docs come from
  measurements; DEVELOPER.md says how each was made.
- **Leave the user's real data alone.** The app keeps settings, locations and saved
  renders in `%APPDATA%\AlgebraicFractals` on Windows. When trying the app out, set
  `APPDATA` to a temporary folder holding copies, and don't touch the real one.
- **Screenshots:** when checking the GUI visually, capture only the app's own window,
  for example with PrintWindow on its window handle, never the whole screen.
- **Editing with Perl:** avoid `perl -pe` with `|` as the delimiter on text that contains
  `|`. An escaped `\|` turns into alternation, can match empty text and inserts the
  replacement at the top of the file. The Edit tool is safer.

## Git
- **Identity:** each contributor commits under their own name. Use a GitHub noreply
  address (`<id>+<user>@users.noreply.github.com`) rather than a private email, since
  the history is public.
- **Commits and pushes:** commit only when asked, and don't push or open pull requests
  without asking. Work on a branch and send pull requests to `main` unless the owner
  says otherwise.
- **Not committed:** `target/`, `dist/`, `dist-mac/` and `*.algf`, as `.gitignore` lists.
