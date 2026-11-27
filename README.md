# DDpdf (DarkDragon PDF)

**DDpdf** is a lightweight, Rust-first PDF reader inspired by the everyday reading workflow of [SumatraPDF](https://github.com/sumatrapdfreader/sumatrapdf). The project aims to reproduce common reader capabilities with a small native application, while making display-only PDF recoloring its defining feature.

DDpdf is an independent implementation. It does not embed or redistribute SumatraPDF source code, executables, icons, logos, or artwork. SumatraPDF and its contributors are credited in [ACKNOWLEDGEMENTS.md](ACKNOWLEDGEMENTS.md).

## Current status

**Version 0.3.2 — M1.6 Rotated Tile Matrix Fix.** At high zoom, DDpdf draws a low-resolution full-page preview, then renders only the 512×512 high-resolution tiles intersecting the reader viewport. Tiles nearest the centre of the visible area are requested first; off-screen page regions remain represented by the preview until they become visible. Tile and preview textures share an estimated 96 MiB cache budget, with a bounded number of pending tile jobs. Pages containing interactive form widgets keep the full-page preview at high zoom because the pinned PDFium matrix+clip API cannot draw form data in partial tiles. The toolbar intentionally has no dragon image beside File, preserving document/tab width; the dragon remains on the empty-document welcome view and as the native window/taskbar icon. The single PDFium worker, Glow renderer and speed-balanced release profile are retained. Version 0.3.2 corrects the 90°/270° tile transform offsets in the visible-tile renderer. This source snapshot requires a fresh Windows build and runtime verification. See [CHANGELOG.md](CHANGELOG.md), [PROGRESS.md](PROGRESS.md) and [M1.6_TEST_CHECKLIST.md](M1.6_TEST_CHECKLIST.md).

Implemented in source:

- Open multiple PDF files from the native file picker, command-line arguments, or drag-and-drop.
- Tabs, recent files, restore the previous session, and store each document's page, absolute scroll offset, and normalized continuous-row position.
- Dedicated PDF worker owns PDFium and the active document; only owned RGBA buffers and metadata cross to the UI thread. Visible renders use a bounded priority queue; sidebar thumbnails, next-row prefetch and separately staged on-demand details use a lower-priority bounded queue.
- Single Page, Facing, Book, continuous scrolling, Manga right-to-left ordering, and Facing step-one-page mode.
- Previous/next, first/last, page number, Go To, Back/Forward history, and per-tab page memory.
- Fit Page, Fit Width, Fit Height, fixed zoom levels, manual zoom, trackpad/native pinch with scroll-tail isolation and pointer-anchored zoom, Ctrl+wheel/right-button+wheel zoom, faster Alt+scroll, right-button drag pan, and a left-button Hand Tool (`H`, or temporary `Space` + drag) that pans the entire virtualized document across page boundaries and gaps.
- Page rotation, mirror, fullscreen, and presentation mode. Page gaps are compacted, with a page counter fixed to the lower-right of the reader viewport independent of zoom and scroll.
- Virtualized thumbnails, nested PDF outline/bookmarks, favorites, metadata properties, safe external/internal hyperlinks, a Files sidebar for listing/exporting document-level embedded attachments, a Signatures sidebar for metadata-only inspection, and full-document UTF-8 text export to `.txt` on the worker thread.
- Search across the document with Match Case and Whole Word, per-occurrence results, navigation, page highlight overlays, a dedicated clear (`×`) action (also clears when the query is erased), and `Esc` to clear and close.
- Left-drag rectangular text-area selection and text copy through PDFium extraction; selections can be dismissed with their on-selection `×`, `Esc`, or an outside click, and clear automatically after extraction.
- Save As (copies the source PDF unchanged), Reload, New Window, and print dispatch to the operating system's PDF print handler.
- Command Palette and standard reader keyboard shortcuts, including palette prefixes for commands, tabs, history, favorites, outline, pages, quick settings and combined search.
- Original, Smart Dark, Warm Paper, Full Invert, and Custom display-only color modes.

Some commands are intentionally partial or deferred: Fit Content currently maps to Fit Page; Save As copies the unmodified source because annotation editing is not implemented; Print delegates to the OS-associated print action instead of providing a built-in print preview/dialog; text selection is area-based rather than glyph/word aware; PDF layers, interactive form filling, annotation editing/saving, page-level attachment annotations/open-in-tab and cryptographic signature validation are not complete. Text export currently exports the full document, without a page-range selector. Signature metadata is explicitly marked unverified. Document-level embedded files can be listed and exported individually or in bulk. Do not treat a menu entry or OS dispatch as proof of full feature parity.

## Technology choices

- Rust 2021.
- `eframe` / `egui` 0.29.1 with Glow renderer (WGPU is not enabled by default).
- `pdfium-render = 0.8.37`, targeting PDFium API build 7543.
- `rfd` for native file dialogs.
- `serde` / `serde_json` and `directories` for persistent settings.
- One PDFium worker thread owns the library bindings and active document. This avoids passing PDFium handles across threads.

The PDFium DLL is **not** included. Provide a matching 64-bit `pdfium.dll` compatible with API build 7543 beside `ddpdf.exe` or in the working directory. Obtain PDFium binaries from a trusted distribution such as [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases).

## Build on Windows

Requirements:

1. Rust stable toolchain (`rustup`, `cargo`, `rustc`); the crate declares Rust 1.80.1 or later.
2. Visual Studio Build Tools with MSVC C++ build tools and Windows SDK.
3. A matching 64-bit PDFium 7543 DLL for runtime.

From PowerShell in the project directory:

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check
cargo test
cargo build --release
```

Or run `scripts/build-windows.ps1`.

The executable is `target\release\ddpdf.exe`. Cargo will generate `Cargo.lock` at the first dependency resolution; keep it with release source once generated to pin transitive dependencies.

## Run

```powershell
.\target\release\ddpdf.exe
.\target\release\ddpdf.exe "C:\path\to\first.pdf" "C:\path\to\second.pdf"
```

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+O` / `Ctrl+T` | Open PDF(s) in tabs |
| `Ctrl+N` / `Ctrl+Shift+N` | Open a new DDpdf window |
| `Ctrl+W` / `Ctrl+F4` / `q` | Close current tab |
| `Ctrl+Q` | Quit window |
| `Ctrl+S` | Save a copy (Save As) |
| `Ctrl+P` | Send PDF to system print handler |
| `R` | Reload current document |
| `Ctrl+F` | Find text |
| `F3` / `Shift+F3` | Next / previous match |
| `Ctrl+G` | Go to page |
| `Ctrl+B` | Add or remove current page favorite |
| `Ctrl+D` | Document properties |
| `Ctrl+C` | Copy selected area text, or current page text |
| `Ctrl+A` | Select the whole current page area for copying |
| `Ctrl+K` | Command Palette |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+PageDown` / `Ctrl+PageUp` | Next / previous tab |
| `Alt+1` … `Alt+8` / `Alt+9` | Select tab 1…8 / last tab |
| `PageDown` / `PageUp`, arrows, tap `Space` / `Shift+Space` | Navigate pages |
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

`*` Fit Content is currently an alias for Fit Page; content-bound trimming is not implemented yet.

- Command Palette prefixes: `>` commands, `@` tabs, `#` history, `$` favorites, `%` outline, `&` pages, `=` quick settings, `:` combined results.

### Pointer and touchpad

- Two-finger touchpad scroll moves the document; Shift+scroll moves horizontally where supported by egui.
- Native touchpad pinch zoom is mapped through egui's zoom gesture or the Windows synthetic Ctrl+wheel observer. Zoom preserves the document point below the pointer; when no pointer is over the reader viewport, it falls back to the viewport centre. The scroll tail is consumed so pinch does not also scroll the document.
- `Ctrl+wheel` or right-button+wheel zooms.
- `Alt+scroll` increases scroll speed.
- Right-button drag remains a secondary pan gesture.
- In Selection mode, left-button drag selects a rectangular page area; release copies its text when extractable. The highlight clears after extraction, on `Esc`, or when clicking outside it.
- In Hand Tool mode (`H`), left-button drag pans the document viewport across pages and gaps; the cursor changes from open hand to grabbing hand. Holding `Space` temporarily enables the same gesture; a quick Space tap still advances a page.
- The lower-right page counter stays fixed while the PDF scrolls or zooms. Page-to-page spacing is reduced for a more continuous reading flow.
- Page textures are cached with a combined limit of eight textures and an estimated 96 MiB RGBA footprint; least-recently-used textures are evicted first. The currently displayed page is retained even if it alone exceeds that estimate.

## Color behavior and limitations

All color changes are display-only; DDpdf never rewrites the source PDF when recoloring.

- **Original**: preserve PDFium's rendered colors.
- **Smart Dark**: pixel-based luminance/chroma heuristic; preserve saturated pixels optionally.
- **Warm Paper**: map neutral pixels to a warm palette.
- **Full Invert**: invert the rendered bitmap.
- **Custom**: map neutral pixels between selected foreground and background colors.

The color modes are an initial bitmap prototype, not semantic/object-aware recoloring. A scanned page is often a single raster image, while a normal PDF may contain text, paths, shadings, and image objects. The next color-engine milestone will investigate recoloring text/vector objects independently from embedded images.

## Project documents

- [PLAN.md](PLAN.md) — milestones and scope.
- [M1_FEATURE_MATRIX.md](M1_FEATURE_MATRIX.md) — Sumatra-inspired reader feature-by-feature status.
- [M1.4_TEST_CHECKLIST.md](M1.4_TEST_CHECKLIST.md) — per-tab instant cache reactivation, reading-position restore, staged details loading and performance checklist.
- [M1.6_TEST_CHECKLIST.md](M1.6_TEST_CHECKLIST.md) — visible high-resolution tiles, low-resolution fallback, tile cache bounds, rotation/mirror/color correctness and logo placement.
- [M1.5_TEST_CHECKLIST.md](M1.5_TEST_CHECKLIST.md) — multi-resolution zoom preview, final-resolution rendering, cache identity and branding checks.
- [M1.3_TEST_CHECKLIST.md](M1.3_TEST_CHECKLIST.md) — previous tab-position and priority-queue regression checklist.
- [PROGRESS.md](PROGRESS.md) — implementation notes and verification record.
- [CHANGELOG.md](CHANGELOG.md) — release notes.
- [ACKNOWLEDGEMENTS.md](ACKNOWLEDGEMENTS.md) — SumatraPDF attribution and project independence.
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — dependency notices.

### Page orientation

- View → Auto-rotate wide pages rotates landscape pages for portrait-oriented reading without modifying the source PDF. Page geometry for links, highlights and area selection follows the same effective rotation. Page dimensions are learned as each page is rendered; unvisited pages initially use the first-page size as a layout estimate. If a newly rendered page is wide, the reader updates its geometry and requests the correctly auto-rotated texture.

## Lightweight runtime notes

- The application keeps one active PDFium document open at a time and uses the Glow renderer; WGPU is not enabled in the default feature set. Switching tabs releases the previous PDFium document, but each in-memory tab retains its page count/geometry and a small path-keyed page-texture cache is retained. When switching back, cached pages can paint immediately while PDFium reopens the document; uncached pages wait for the new document-open confirmation.
- The UI page-texture cache is bounded to eight entries and an estimated 96 MiB RGBA footprint, with least-recently-used eviction across document tabs. This is a texture-cache estimate, **not** a hard cap on total process RAM: PDFium internals, a page bitmap being rendered/uploaded, metadata and driver allocations are outside that budget.
- The low-resolution full-page preview uses a 960 px width at high zoom; high-resolution output is tiled in 512×512 buffers, with the full raster geometry capped at 16,000 px per dimension and the target width capped at 9,600 px. This trades a small amount of supersampling headroom for fewer PDFium raster pixels and less temporary RGBA/GPU upload traffic; it does not disable any reader feature. Release builds use speed-balanced optimization (`opt-level = 2`), thin LTO, one codegen unit, no debug info and stripped symbols. This intentionally avoids a size-only optimization setting that could make PDF rendering and color transforms slower.
- Zoom uses a multi-resolution preview cache. When the zoom target changes, the closest already-rendered bitmap for the same PDF/page/color/rotation/mirror variant is scaled immediately by the GPU. PDFium renders the final resolution asynchronously after a 140 ms settle window; returning to a cached zoom resolution reuses it directly. The final cache remains bounded to eight textures and an estimated 96 MiB RGBA footprint, and speculative next-row prefetch pauses during that settle window.
- The black dragon-head mark is embedded as a small PNG for the welcome screen; a matching light-backed icon is used for the native window/taskbar. The toolbar intentionally omits the logo beside File to preserve space for document names. The PNG-only `image` feature is used to decode these static assets.

Measure the actual release footprint on the target PC after building:

```powershell
(Get-Item .\target\release\ddpdf.exe).Length
if (Test-Path .\target\release\pdfium.dll) { (Get-Item .\target\release\pdfium.dll).Length }
Get-Process ddpdf | Select-Object ProcessName, WorkingSet64, PrivateMemorySize64
```

Measure while idle, while scrolling a long PDF, and at high zoom. The separately supplied `pdfium.dll` often dominates the portable package size, so record it separately from `ddpdf.exe`.
