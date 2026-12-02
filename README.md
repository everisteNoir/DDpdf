# DDpdf (DarkDragon PDF)

[![CI](https://github.com/everisteNoir/DDpdf/actions/workflows/ci.yml/badge.svg)](https://github.com/everisteNoir/DDpdf/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/everisteNoir/DDpdf?display_name=tag)](https://github.com/everisteNoir/DDpdf/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**DDpdf** is a lightweight, Rust-first PDF reader with advanced document navigation, multi-layout viewing, trackpad-friendly zooming, and display-only PDF recoloring.

The project is inspired by the everyday reading workflow of [SumatraPDF](https://www.sumatrapdfreader.org/), while remaining an independent implementation. DDpdf does not embed or redistribute SumatraPDF source code, executables, icons, logos, or artwork. See [ACKNOWLEDGEMENTS.md](ACKNOWLEDGEMENTS.md).

> **Current source version: 0.3.4** — refreshed interface and performance improvements.

## Features

### Reading and navigation

- Open multiple PDF files through the native file picker, command-line arguments, or drag-and-drop.
- Multiple document tabs with horizontal scrolling, compact labels for long filenames, recent files, session restoration, and per-tab reading-position memory.
- Safe tab closing and active-document switching, including when closing a non-active tab.
- Single Page, Facing, Book, Continuous, Manga right-to-left ordering, and Facing step-one-page modes.
- First/last, previous/next, page number, Go To, Back/Forward page history, and per-tab page memory.
- Page rotation, mirror, automatic rotation of wide pages, fullscreen, and presentation mode.
- Native PDF outline/bookmark navigation, virtualized thumbnails, favorites, metadata properties, and safe external/internal links.

### Zoom, scrolling, and interaction

- Fit Page, Fit Width, Fit Height, fixed zoom presets, and manual zoom.
- Native trackpad pinch zoom with pointer-anchored positioning and scroll-tail isolation.
- `Ctrl` + mouse wheel and right-button + wheel zoom.
- Faster scrolling with `Alt` + scroll.
- Right-button drag pan and a left-button Hand Tool (`H`, or temporary `Space` + drag).
- Virtualized high-zoom rendering: a low-resolution full-page preview is shown while high-resolution 512×512 tiles are rendered for the visible viewport. Visible tiles are prioritized near the viewport centre.
- Bounded texture caching and bounded background-render queues.
- System-font rendering for PDF filenames in the application interface, with fallback to the UI's bundled fonts when needed.

### Search, extraction, and document tools

- Document-wide text search with Match Case and Whole Word, per-occurrence results, navigation, and page highlights.
- Rectangular text-area selection and text extraction through PDFium.
- Full-document UTF-8 text export to `.txt`.
- List and export document-level embedded attachments, individually or in bulk.
- Save As (copies the source PDF unchanged), Reload, New Window, and print dispatch to the operating system's PDF print handler.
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

- **Original** — preserve PDFium's rendered colors.
- **Smart Dark** — luminance/chroma-based dark rendering, with optional saturated-color preservation.
- **Warm Paper** — map neutral pixels to a warm palette.
- **Full Invert** — invert the rendered bitmap.
- **Custom** — map neutral pixels between selected foreground and background colors.

The current recoloring engine is a bitmap-level prototype, not semantic or PDF-object-aware recoloring. A scanned page is commonly one raster image; a normal PDF can contain text, vector paths, shadings, and image objects. Recoloring these object classes independently remains future work.

## Current limitations

The following behavior is intentional or not yet implemented. Menu entries should not be interpreted as evidence of full feature parity with other PDF readers.

- **Fit Content** currently behaves as Fit Page; content-bound trimming is not implemented.
- **Save As** copies the original PDF unchanged. Annotation editing and saving are not implemented.
- **Print** delegates to the operating system's associated PDF print action; DDpdf does not provide its own print preview/dialog.
- Text selection is rectangular area-based, not glyph- or word-aware.
- Custom application icons change the in-app window/taskbar icon; the icon embedded in the Windows executable and installer is selected at build time.
- PDF layers, interactive form filling, annotation editing/saving, page-level attachment annotations/open-in-tab, and cryptographic signature validation are not complete.
- Text export currently exports the entire document; there is no page-range selector.
- Signature information is metadata-only and explicitly unverified.
- Pages containing interactive form widgets use a full-page preview at high zoom because the pinned PDFium matrix/clip path cannot draw form data in partial tiles.

## Application appearance

DDpdf includes a selectable application icon in Settings. Users can choose a built-in icon variant or import a PNG image for the running application's window/taskbar icon. The Windows executable and installer use the build-time `.ico` resource; changing the in-app icon does not rewrite an already-built executable.

Long document names are kept manageable in the tab strip: tabs remain on one horizontal row, can be scrolled horizontally, and use compact labels rather than forcing the other tabs out of view.

## Technology

- Rust 2021; `rust-version = "1.80.1"` in `Cargo.toml`.
- [`eframe` / `egui`](https://github.com/emilk/egui) 0.29.1 with the Glow renderer. WGPU is not enabled by the current dependency features.
- [`pdfium-render`](https://github.com/ajrcarey/pdfium-render) 0.8.37 with the `pdfium_7543` feature.
- [`rfd`](https://github.com/PolyMeilex/rfd) for native file dialogs.
- `serde`, `serde_json`, and `directories` for settings and persistent application state.
- `winres` (Windows build only) embeds the application icon and version resources into the Windows executable.
- One PDFium worker thread owns the PDFium bindings and active document. Owned pixel buffers and metadata are passed to the UI rather than sharing PDFium handles across threads.
- Optional pure-Rust engine: [`hayro`](https://github.com/LaurenzV/hayro) behind the `hayro` Cargo feature (needs Rust 1.92+). `--no-default-features --features hayro` builds DDpdf without PDFium; with both engines compiled in, `DDPDF_PDF_BACKEND=hayro` selects Hayro. PDFium stays the default until the gates in [`docs/hayro-migration.md`](docs/hayro-migration.md) pass. `ddpdf --bench <file.pdf> [--compare]` measures and compares the engines.

### PDFium runtime

DDpdf uses the PDFium API build **7543** through `pdfium-render`'s `pdfium_7543` feature. The Windows x64 application requires a matching 64-bit `pdfium.dll` alongside `ddpdf.exe`.

For local development, provide a compatible DLL yourself. The automated tagged-release workflow downloads the pinned Windows x64 archive from the [`chromium/7543` release of `bblanchon/pdfium-binaries`](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F7543), checks the archive's `VERSION` metadata, and places `pdfium.dll` beside the executable before packaging. It deliberately does not download the latest PDFium build, because the binding feature is pinned to API build 7543.

The release package includes PDFium's license material and records the source URL and SHA-256 values for the downloaded archive and DLL. See `THIRD_PARTY_NOTICES.md`, `licenses/`, and `THIRD_PARTY_LICENSES.html`.

## Download and install

Go to **[GitHub Releases](https://github.com/everisteNoir/DDpdf/releases)** and download the assets attached to the version you want:

| Asset | Description |
|---|---|
| `DDpdf-<version>-windows-x64-portable.zip` | Extract the ZIP and run `ddpdf.exe`. Keep `pdfium.dll` beside the executable. |
| `DDpdf-Setup-<version>-x64.exe` | Windows installer. Installs the application under Program Files, creates a Start Menu shortcut, and optionally creates a Desktop shortcut. |
| `SHA256SUMS.txt` | SHA-256 checksums for the release archives. |

The installer targets Windows x64-compatible systems and installs the application under Program Files. User settings are kept outside the installation directory; uninstalling DDpdf is not intended to remove a user's settings or reading state.

## Build on Windows

### Requirements

1. Windows 10/11 x64 (or a compatible Windows x64 environment).
2. Rust stable toolchain with `rustup`, `cargo`, and `rustc`.
3. Visual Studio Build Tools with the MSVC C++ build tools and a Windows SDK.
4. A 64-bit `pdfium.dll` compatible with PDFium API build 7543 to run the application.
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

The process-scoped execution-policy change applies only to the current PowerShell session. The build script checks formatting, Clippy, tests, builds the release executable, and looks for a compatible `pdfium.dll`. A successful Rust build alone does not mean the PDFium runtime has been packaged.

### Create local distribution packages

After building DDpdf and preparing `THIRD_PARTY_LICENSES.html`, run:

```powershell
Set-ExecutionPolicy -Scope Process Bypass -Force
.\scripts\package-release.ps1
```

The packaging script expects Inno Setup and a compatible PDFium 7543 runtime source. It creates a Portable ZIP, an Inno Setup installer, and `dist/SHA256SUMS.txt`. The script pins the PDFium binary archive to `chromium/7543` and validates its `VERSION` file before packaging.

To generate the Rust dependency license report manually:

```powershell
cargo install cargo-about --version 0.9.3 --locked --features cli
cargo about generate about.hbs --config about.toml -o THIRD_PARTY_LICENSES.html
```

## Automated CI and releases

Two GitHub Actions workflows are included:

- **CI** (`.github/workflows/ci.yml`) runs on pushes to `main`, pull requests targeting `main`, and manual dispatch. It checks formatting, runs Clippy with warnings denied, runs tests, and compiles a Windows x64 release executable.
- **Release Windows** (`.github/workflows/release-windows.yml`) runs when a version tag matching `vMAJOR.MINOR.PATCH` is pushed. It verifies that the tag matches the `version` in `Cargo.toml`, repeats the quality checks, generates the dependency license report, builds Windows x64, downloads the pinned PDFium runtime, creates both distribution packages, and publishes them to GitHub Releases with checksums.

To publish a new version:

1. Update `version` in `Cargo.toml` and the corresponding release notes/changelog.
2. Commit and push the changes to `main`.
3. Wait for the **CI** workflow to pass.
4. Create and push the matching tag. For the current `0.3.4` release:

   ```powershell
   git tag -a v0.3.4 -m "DDpdf 0.3.4"
   git push origin v0.3.4
   
5. Open the **Actions** tab and monitor **Release Windows**. When it succeeds, the Portable ZIP, Windows installer, and checksum file appear under [GitHub Releases](https://github.com/everisteNoir/DDpdf/releases).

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
| `Ctrl+P` | Send PDF to the system print handler |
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

- The UI page-texture cache is bounded to eight entries and an estimated 96 MiB RGBA footprint, with least-recently-used eviction across document tabs. This is a texture-cache estimate, not a hard cap on total process memory; PDFium internals, render buffers, metadata, and driver allocations are outside that budget.
- At high zoom, DDpdf uses a 960 px-wide full-page preview and requests high-resolution 512×512 tiles for visible regions. Full raster geometry is capped at 16,000 px per dimension and target width at 9,600 px.
- The zoom preview cache reuses the closest already-rendered bitmap for the same document/page/color/rotation/mirror variant. PDFium renders the final resolution asynchronously after a short settle window.
- The PDFium worker owns the active PDFium document. Switching tabs releases the previous PDFium document; retained page geometry and cached textures can be reused while a document is reopened.
- The Release profile uses `opt-level = 3`, thin LTO, one codegen unit, no debug information, and stripped symbols. Actual runtime memory and package size should be measured on the target machine.

## Project documents

- [PLAN.md](PLAN.md) — milestone plan and scope.
- [M1_FEATURE_MATRIX.md](M1_FEATURE_MATRIX.md) — feature-by-feature reader status.
- [PROGRESS.md](PROGRESS.md) — implementation notes and verification record.
- [CHANGELOG.md](CHANGELOG.md) — version history.
- [M1.1_TEST_CHECKLIST.md](M1.1_TEST_CHECKLIST.md), [M1.3_TEST_CHECKLIST.md](M1.3_TEST_CHECKLIST.md), [M1.4_TEST_CHECKLIST.md](M1.4_TEST_CHECKLIST.md), [M1.5_TEST_CHECKLIST.md](M1.5_TEST_CHECKLIST.md), and [M1.6_TEST_CHECKLIST.md](M1.6_TEST_CHECKLIST.md) — milestone regression checklists.
- [ACKNOWLEDGEMENTS.md](ACKNOWLEDGEMENTS.md) — project acknowledgements and independence statement.
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — third-party notices.
- [THIRD_PARTY_LICENSES.html](THIRD_PARTY_LICENSES.html) — generated Rust dependency license inventory.

## License

DDpdf is distributed under the [MIT License](LICENSE). Third-party dependencies and the separately distributed PDFium runtime retain their respective licenses; see the notices and license files included in the repository and release packages.
