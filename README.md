# DDpdf (DarkDragon PDF)

[![CI](https://github.com/everisteNoir/DDpdf/actions/workflows/ci.yml/badge.svg)](https://github.com/everisteNoir/DDpdf/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/everisteNoir/DDpdf?display_name=tag)](https://github.com/everisteNoir/DDpdf/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**DDpdf** is a lightweight, Rust-first PDF reader with advanced document navigation, multi-layout viewing, trackpad-friendly zooming, and display-only PDF recoloring.

The project is inspired by the everyday reading workflow of [SumatraPDF](https://www.sumatrapdfreader.org/), while remaining an independent implementation. DDpdf does not embed or redistribute SumatraPDF source code, executables, icons, logos, or artwork. See [ACKNOWLEDGEMENTS.md](ACKNOWLEDGEMENTS.md).

> **Current source version: 1.3.3** — an own Print dialog, a take-a-peek window you can look around in, better references and a password box in the web reader, on top of the pure-Rust Hayro engine (one executable, no PDF library to ship).

## Try it in the browser

A **minimal** version of DDpdf runs in the browser, with nothing to download: **<https://everistenoir.github.io/DDpdf/>**. Open or drop a PDF and read it with the colour modes (Smart dark, Warm paper, Full invert), zoom, and text search with the matches highlighted; the links the PDF already has (citations, equation and section references, contents, web addresses) are clickable, with a Back button; **Save PDF** gives back a copy of the file. The file is read, drawn and searched in your browser and is never uploaded.

It is a reduced edition and not a replacement for the application: it has none of the mathematics tools (Structure, references, notes), tabs, Smart Margin, split columns, outline, printing or saved reading position. For those, [download the application](#download-and-install). The page needs a current browser with WebAssembly SIMD (Chrome, Edge, Firefox, Safari 16.4 or later); its source is in [`web/`](web/proto/README.md).

## Features

### Reading and navigation

- Open multiple PDF files through the native file picker, command-line arguments, or drag-and-drop.
- Multiple document tabs with horizontal scrolling, compact labels for long filenames, recent files, session restoration, and per-tab reading-position memory.
- Safe tab closing and active-document switching, including when closing a non-active tab.
- Single Page, Facing, Book, Continuous, Manga right-to-left ordering, and Facing step-one-page modes.
- First/last, previous/next, page number, Go To, Back/Forward page history, and per-tab page memory.
- Page rotation, mirror, automatic rotation of wide pages, fullscreen, and presentation mode.
- Native PDF outline/bookmark navigation, virtualized thumbnails, favorites, metadata properties, and safe external/internal links.

### Reading mathematics

- **Smart Margin** trims blank margins page by page inside every view mode (Off, Auto, Tight, Manual), keeps headers, page numbers and the gutter, and remembers its analysis of each document between sessions.
- **Split columns** (`V`) turn each two-column page into virtual pages (`5L`, `5R`) that scroll, page and search like normal pages; the page counter also shows the PDF's own page labels (`i`, `ii`, `Cover`).
- A Smart Dark colour mode that keeps graph lines, hues and the colours of photographs readable.
- A document can keep its own colour profile, margins and zoom.
- Details: [docs/math-reading.md](docs/math-reading.md).

### Zoom, scrolling, and interaction

- Fit Page, Fit Width, Fit Height, fixed zoom presets, and manual zoom.
- Native trackpad pinch zoom with pointer-anchored positioning and scroll-tail isolation.
- `Ctrl` + mouse wheel and right-button + wheel zoom.
- Faster scrolling with `Alt` + scroll; the wheel and touchpad speed is a setting.
- Right-button drag pan and a left-button Hand Tool (`H`, or temporary `Space` + drag).
- Virtualized high-zoom rendering: a low-resolution full-page preview is shown while high-resolution 512×512 tiles are rendered for the visible viewport. Visible tiles are prioritized near the viewport centre.
- Bounded texture caching and bounded background-render queues.
- System-font rendering for PDF filenames in the application interface, with fallback to the UI's bundled fonts when needed.

### Search, extraction, and document tools

- Document-wide text search with Match Case and Whole Word, per-occurrence results, navigation, and page highlights.
- Rectangular text-area selection and text extraction.
- Full-document UTF-8 text export to `.txt`.
- List and export document-level embedded attachments, individually or in bulk.
- Save As (copies the source PDF unchanged), Reload, New Window, and a Print dialog with a preview of each side of paper, paper size, page list, two-sided, pages per sheet, scale and black and white.
- Command Palette for commands, tabs, history, favorites, outline, pages, quick settings, and combined search.
- Metadata-only inspection of PDF signatures.

### Settings and customization

- Configurable keyboard shortcuts for supported application actions.
- Shortcut conflict detection and editable key combinations.
- Appearance settings, including light/dark mode and UI scaling where supported by the current build.
- Application icon selection, including importing a custom PNG icon.
- Persistent user preferences and reading/session settings.
- PDF filename labels use the system UI font by default to reduce missing-glyph problems with unusual filenames.

### Display-only color modes

DDpdf changes rendered pixels for on-screen viewing. It does **not** rewrite or modify the source PDF when applying colors.

- **Original** — preserve the rendered colors.
- **Smart Dark** — dark rendering in which coloured lines and terms turn the other way in lightness and keep their hue (dark blue becomes light blue, red stays red), and colour photographs are left as they are, with optional saturated-color preservation.
- **Warm Paper** — map neutral pixels to a warm palette.
- **Full Invert** — invert the rendered bitmap.
- **Custom** — map neutral pixels between selected foreground and background colors.

The current recoloring engine is a bitmap-level prototype, not semantic or PDF-object-aware recoloring. A scanned page is commonly one raster image; a normal PDF can contain text, vector paths, shadings, and image objects. Recoloring these object classes independently remains future work.

## Current limitations

The following behavior is intentional or not yet implemented. Menu entries should not be interpreted as evidence of full feature parity with other PDF readers.

- **Fit Content** currently behaves as Fit Page; content-bound trimming is not implemented.
- **Save As** copies the original PDF unchanged. Annotation editing and saving are not implemented.
- **Print** has no booklet layout, custom margins or printer-specific settings such as tray and quality (set those in the system's printer preferences). On Windows the sheets are sent as 300 DPI pictures.
- Text selection is rectangular area-based, not glyph- or word-aware.
- Custom application icons change the in-app window/taskbar icon; the icon embedded in the Windows executable and installer is selected at build time.
- PDF layers, interactive form filling, annotation editing/saving, page-level attachment annotations/open-in-tab, and cryptographic signature validation are not complete.
- Text export currently exports the entire document; there is no page-range selector.
- Signature information is metadata-only and explicitly unverified.
- Form widgets and annotations are drawn read-only from their appearance streams; DDpdf does not edit forms.

## Application appearance

DDpdf includes a selectable application icon in Settings. Users can choose a built-in icon variant or import a PNG image for the running application's window/taskbar icon. The Windows executable and installer use the build-time `.ico` resource; changing the in-app icon does not rewrite an already-built executable.

Long document names are kept manageable in the tab strip: tabs remain on one horizontal row, can be scrolled horizontally, and use compact labels rather than forcing the other tabs out of view.

## Technology

- Rust 2021; `rust-version = "1.92"` in `Cargo.toml` (required by Hayro).
- [`eframe` / `egui`](https://github.com/emilk/egui) 0.29.1 with the Glow renderer. WGPU is not enabled by the current dependency features.
- [`hayro`](https://github.com/LaurenzV/hayro) 0.9 — the pure-Rust PDF parser, interpreter and rasterizer (CPU, multi-threaded rasterization capped at three worker threads; `DDPDF_RENDER_THREADS` overrides it). `vello_cpu` carries the rasterizer's `multithreading` feature.
- [`rfd`](https://github.com/PolyMeilex/rfd) for native file dialogs.
- `serde`, `serde_json`, and `directories` for settings and persistent application state.
- `winres` (Windows build only) embeds the application icon and version resources into the Windows executable.
- One PDF worker thread owns the engine and the active document. Owned pixel buffers and metadata are passed to the UI rather than sharing engine handles across threads. A small DDpdf-owned backend interface (`src/pdf/backend.rs`) keeps engine types out of the rest of the application.
- Diagnostics: `ddpdf --bench <file.pdf> [--tiles] [--color MODE] [--search TEXT]` times rendering, text extraction and search headlessly; `DDPDF_UI_BENCH=<file>` makes the real window measure start-up and scrolling and write a report; `DDPDF_CONFIG_DIR` points settings and sessions elsewhere. `cargo run --release --example make_corpus -- <dir>` writes the generated PDF test corpus ([`docs/pdf-corpus.md`](docs/pdf-corpus.md)). History and measurements of the engine change are in [`docs/hayro-migration.md`](docs/hayro-migration.md).

### No native PDF runtime

DDpdf renders with Hayro, a pure-Rust engine, so the application is a single executable and needs no `pdfium.dll` or other PDF library. It still uses the operating system for windowing, OpenGL, native file dialogs, printing and, for fonts a PDF names but does not embed (notably CJK text), the fonts installed on the system.

Third-party license information is in `THIRD_PARTY_NOTICES.md`, `licenses/`, and `THIRD_PARTY_LICENSES.html`.

## Download and install

Go to **[GitHub Releases](https://github.com/everisteNoir/DDpdf/releases)** and download the assets attached to the version you want:

| Asset | Description |
|---|---|
| `DDpdf-<version>-windows-x64-portable.zip` | Extract the ZIP and run `ddpdf.exe`. |
| `DDpdf-Setup-<version>-x64.exe` | Windows installer. Installs the application under Program Files, creates a Start Menu shortcut, and optionally creates a Desktop shortcut. |
| `SHA256SUMS.txt` | SHA-256 checksums for the release archives. |

The installer targets Windows x64-compatible systems and installs the application under Program Files. User settings are kept outside the installation directory; uninstalling DDpdf is not intended to remove a user's settings or reading state.

## Build on Windows

### Requirements

1. Windows 10/11 x64 (or a compatible Windows x64 environment).
2. Rust stable toolchain with `rustup`, `cargo`, and `rustc`.
3. Visual Studio Build Tools with the MSVC C++ build tools and a Windows SDK.
4. Nothing else: DDpdf needs no PDF runtime library.
5. Inno Setup 6.3+ or 7.x only when creating the Windows installer.

### Compile and test

Run these commands from the repository root in PowerShell:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --release --locked --target x86_64-pc-windows-msvc
```

The executable is created at:

```text
target\x86_64-pc-windows-msvc\release\ddpdf.exe
```

For a local Windows validation build, use:

```powershell
Set-ExecutionPolicy -Scope Process Bypass -Force
.\scripts\build-windows.ps1
```

The process-scoped execution-policy change applies only to the current PowerShell session. The build script checks formatting, Clippy, tests, and builds the release executable.

### Create local distribution packages

After building DDpdf and preparing `THIRD_PARTY_LICENSES.html`, run:

```powershell
Set-ExecutionPolicy -Scope Process Bypass -Force
.\scripts\package-release.ps1
```

The packaging script expects Inno Setup. It creates a Portable ZIP, an Inno Setup installer, and `dist/SHA256SUMS.txt`.

To generate the Rust dependency license report manually:

```powershell
cargo install cargo-about --version 0.9.3 --locked --features cli
cargo about generate about.hbs --config about.toml -o THIRD_PARTY_LICENSES.html
```

## Automated CI and releases

Four GitHub Actions workflows are included:

- **CI** (`.github/workflows/ci.yml`) runs on pushes to `main`, pull requests targeting `main`, and manual dispatch. It checks formatting, runs Clippy with warnings denied, runs tests, and compiles a Windows x64 release executable.
- **Release Windows** (`.github/workflows/release-windows.yml`) runs when a version tag matching `vMAJOR.MINOR.PATCH` is pushed. It verifies that the tag matches the `version` in `Cargo.toml`, repeats the quality checks, generates the dependency license report, builds Windows x64, creates both distribution packages, and publishes them to GitHub Releases with checksums.
- **Release Linux and macOS** (`.github/workflows/release-unix.yml`) runs on the same tags, checks the version the same way, runs the tests and publishes a Linux x86-64 tarball and a macOS universal (Apple Silicon and Intel) `DDpdf.app` in a ZIP, each with a checksum file, to the same GitHub Release. `scripts/package-unix.sh` does the packaging and can be run locally on the matching system.

- **Web reader** (`.github/workflows/pages.yml`) builds the browser edition in `web/` on pull requests that touch it, and publishes it to GitHub Pages when such a change reaches `main`. It does not depend on the desktop version or its tags.

To publish a new version:

1. Update `version` in `Cargo.toml` and the corresponding release notes/changelog.
2. Commit and push the changes to `main`.
3. Wait for the **CI** workflow to pass.
4. Create and push the matching tag. For the current `1.3.3` release:

   ```powershell
   git tag -a v1.3.3 -m "DDpdf 1.3.3"
   git push origin v1.3.3
   ```

5. Open the **Actions** tab and monitor **Release Windows** and **Release Linux and macOS**. When they succeed, the Portable ZIP, Windows installer, Linux tarball, macOS ZIP and checksum files appear under [GitHub Releases](https://github.com/everisteNoir/DDpdf/releases).

Do not push a release tag until the matching source version has passed CI and has been tested locally. Re-publishing an existing version tag is not the intended update path; increment the package version for a new release.

## Keyboard shortcuts

The following table lists the default shortcuts. Supported actions can be reassigned in **Settings → Shortcuts**; the application warns about conflicting assignments.

| Shortcut | Action |
|---|---|
| `Ctrl+O` / `Ctrl+T` | Open PDF(s) in tabs |
| `Ctrl+N` / `Ctrl+Shift+N` | Open a new DDpdf window |
| `Ctrl+W` / `Ctrl+F4` / `Q` | Close current tab |
| `Ctrl+Q` | Quit window |
| `Ctrl+S` | Save a copy (Save As) |
| `Ctrl+P` | Print |
| `R` | Reload current document |
| `Ctrl+F` | Find text |
| `F3` / `Shift+F3` | Next / previous match |
| `Ctrl+G` | Go to page |
| `Ctrl+B` | Add or remove current page favorite |
| `Ctrl+D` | Document properties |
| `Ctrl+C` | Copy selected-area text, or current-page text |
| `Ctrl+A` | Select the whole current page area for copying |
| `Ctrl+K` | Command Palette |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+PageDown` / `Ctrl+PageUp` | Next / previous tab |
| `Alt+1` … `Alt+8` / `Alt+9` | Select tab 1…8 / last tab |
| `PageDown` / `PageUp`, arrow keys, `Space` / `Shift+Space` | Navigate pages |
| `H` | Toggle the Hand Tool |
| Hold `Space` + left-drag | Temporarily pan without changing the selected tool |
| `Esc` | Clear an active area selection; otherwise clear search and close its bar |
| `Home` / `End` | First / last page |
| `Ctrl+0` / `Ctrl+1` / `Ctrl+2` / `Ctrl+3` / `Ctrl+4` | Fit Page / Actual Size / Fit Width / Fit Content* / Fit Height |
| `Ctrl+6` / `Ctrl+7` / `Ctrl+8` | Single / Facing / Book view |
| `C` | Toggle continuous scrolling |
| `Z` | Cycle zoom presets |
| `F5` / `Ctrl+L` | Presentation mode |
| `F11` / `F` | Fullscreen |
| `F12` | Toggle sidebar |
| `Shift+F12` | Show PDF outline |
| `Alt+Left` / `Alt+Right` | Back / Forward in page history |

`Fit Content` is currently an alias for Fit Page; content-bound trimming is not implemented.

### Pointer and touchpad

- Two-finger touchpad scrolling moves the document. Shift+scroll moves horizontally where supported by egui.
- Native touchpad pinch zoom uses egui's zoom gesture or the Windows synthetic Ctrl+wheel observer. The document point below the pointer is preserved; if no pointer is over the reader viewport, zoom falls back to the viewport centre. The scroll tail is consumed so pinch does not also scroll the document.
- `Ctrl` + wheel and right-button + wheel zoom. `Alt` + scroll increases scroll speed.
- Right-button drag is a secondary pan gesture.
- In Selection mode, left-button drag selects a rectangular page area; release copies its text when extractable. The selection clears after extraction, on `Esc`, or when clicking outside it.
- In Hand Tool mode (`H`), left-button drag pans the virtualized document across pages and gaps. Holding `Space` temporarily enables the same gesture; a quick Space tap still advances a page.

## Performance and rendering notes

- The UI page-texture cache is bounded to eight entries and an estimated 96 MiB RGBA footprint, with least-recently-used eviction across document tabs. This is a texture-cache estimate, not a hard cap on total process memory; Hayro's glyph and font caches, render buffers, the per-document text cache (bounded to 250,000 glyphs), metadata, and driver allocations are outside that budget.
- At high zoom, DDpdf uses a 960 px-wide full-page preview and requests high-resolution 512×512 tiles for visible regions. Full raster geometry is capped at 16,000 px per dimension and target width at 9,600 px.
- The zoom preview cache reuses the closest already-rendered bitmap for the same document/page/color/rotation/mirror variant. The final resolution is rendered asynchronously after a short settle window.
- The PDF worker owns the active document. Switching tabs releases the previous document; retained page geometry and cached textures can be reused while a document is reopened.
- The Release profile uses `opt-level = 3`, thin LTO, one codegen unit, no debug information, and stripped symbols. Actual runtime memory and package size should be measured on the target machine.

## Project documents

- [PLAN.md](PLAN.md) — milestone plan and scope.
- [web/proto/README.md](web/proto/README.md) — the minimal browser edition: how it is built and run.
- [docs/math-reading.md](docs/math-reading.md) — reading mathematics: Smart Margin, split columns, page labels, colour profiles.
- [docs/m1-milestones.md](docs/m1-milestones.md) — feature-by-feature reader status and the M1.1–M1.6 verification checklists.
- [PROGRESS.md](PROGRESS.md) — implementation notes and verification record.
- [CHANGELOG.md](CHANGELOG.md) — version history.
- [ACKNOWLEDGEMENTS.md](ACKNOWLEDGEMENTS.md) — project acknowledgements and independence statement.
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — third-party notices.
- [THIRD_PARTY_LICENSES.html](THIRD_PARTY_LICENSES.html) — generated Rust dependency license inventory.
- [COPYRIGHT_AUDIT.md](COPYRIGHT_AUDIT.md) — copyright and licence audit; [ASSET_SOURCES.md](ASSET_SOURCES.md) — origin of logo, fonts and embedded data; [CONTRIBUTING.md](CONTRIBUTING.md) — how to contribute.

## License

DDpdf is distributed under the [MIT License](LICENSE). Third-party dependencies retain their respective licenses; see the notices and license files included in the repository and release packages.
