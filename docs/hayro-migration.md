# Hayro migration: inventory, parity and gate status

This document tracks DDpdf's move from PDFium to the pure-Rust
[Hayro](https://github.com/LaurenzV/hayro) engine, following the
*Pure-Rust Performance Roadmap*. PDFium stays the default engine until every
gate below passes.

## Current state

Hayro is the **default engine**. A default build (`cargo build --release`) is
a single executable with no native PDF library. PDFium is kept behind the
optional `pdfium` feature as a comparison baseline; it is not removed yet
(Phase 4 below).

| Phase | Status |
|---|---|
| 0 — Baseline | Inventory done (below). Benchmark tool: `ddpdf --bench`. Measurements below are from two local documents; a redistributable corpus is still to be assembled. |
| 1 — Backend boundary | Done. The worker talks to engines only through `src/pdf/backend.rs`. |
| 2 — Hayro backend | Done for every operation the reader uses (parity table below). |
| 3 — Optimization and validation | Done for performance: multi-threaded rasterization, per-document text cache, tile benchmark. Pixel comparison against PDFium run on one document; **corpus-wide comparison still to do.** |
| 4 — Remove PDFium | Packaging, CI and the default build no longer use PDFium. The optional `pdfium` feature, `src/pdf/pdfium/` and `pdfium-render` remain until the corpus gate passes. |
| 5 — Release hardening | Linux and macOS build/test jobs in CI; manual OS testing and signing/notarization not started. |

## Building and selecting an engine

| Build | Command | Engines |
|---|---|---|
| Default | `cargo build --release --locked` | Hayro only; no `pdfium.dll` |
| Comparison | `cargo build --release --locked --features pdfium` | Hayro (default) and PDFium |

With both compiled in, `DDPDF_PDF_BACKEND=pdfium` selects PDFium at run time.
The document-properties panel lists the active engine as "PDF engine".
`DDPDF_RENDER_THREADS=<n>` overrides the rasterizer thread count (default:
CPU cores − 1, at most 3; `0` renders on the PDF worker thread alone).

**MSRV.** `rust-version` is now **1.92**, which Hayro 0.9 requires. Raising it
enabled newer Clippy lints; the few affected lines were updated (`is_multiple_of`,
`is_none_or`, `as_chunks`). The `=` pins on `eframe` and `sysinfo` that existed
for the old MSRV could now be revisited, but nothing requires it.

## Architecture

```text
UI (src/app) ──PdfWorker / PdfEvent──▶ worker thread (src/pdf/worker.rs)
                                         │ owns one engine + the open document
                                         ▼
                              PdfEngine / PdfDocumentBackend   (src/pdf/backend.rs)
                               ├── pdfium/   PDFium via pdfium-render
                               └── hayro/    hayro + hayro-interpret + hayro-syntax
shared, engine-independent:  search.rs (matching), raster.rs (pixels), document.rs (file names)
```

- `PdfEngine::with_document` opens a file and runs a session callback with a
  borrowed `&dyn PdfDocumentBackend`. The worker serves requests inside that
  session until a control message (open, close, shutdown) arrives. This keeps
  engines whose document objects borrow from a parent (PDFium's library
  handle; Hayro's parsed file and caches) free of self-referential storage
  and unsafe code.
- Search matching, hit previews and highlight merging are shared, so both
  engines produce identical results for identical text.
- Tile rendering, cancellation by generation, the priority/background queues
  and the bounded queues are unchanged.

## Phase 0 inventory

### PDFium API used (all in `src/pdf/pdfium/`)

| Area | pdfium-render API |
|---|---|
| Library loading | `Pdfium::bind_to_library`, `bind_to_system_library`, `pdfium_platform_library_name_at_path` |
| Open | `Pdfium::load_pdf_from_file` |
| Pages | `PdfDocument::pages`, `PdfPage::width/height` |
| Rendering | `PdfRenderConfig` (target width, rotation, horizontal flip, fixed size, matrix, clip, reverse byte order), `render_with_config`, `render_into_bitmap_with_config`, `PdfBitmap::empty`, `as_rgba_bytes` |
| Links | `PdfPage::links`, `PdfLink::rect/destination/action`, `PdfAction::Uri` |
| Text | `PdfPage::text`, `PdfPageText::all/inside_rect/chars`, `PdfPageTextChar::unicode_char/tight_bounds/loose_bounds` |
| Outline | `PdfDocument::bookmarks`, `PdfBookmark::title/destination/first_child/next_sibling` |
| Metadata | `PdfDocument::metadata` |
| Attachments | `PdfDocument::attachments`, `PdfAttachment::name/len/save_to_file` |
| Signatures | `PdfDocument::signatures`, `PdfSignature::reason/signing_date/bytes` |
| Form widgets | `PdfPage::annotations`, `as_form_field` (only to detect pages that cannot be tiled) |

### Native libraries and bundled binaries

| Item | Where | Notes |
|---|---|---|
| `pdfium.dll` (PDFium API build 7543) | loaded at run time beside the executable; bundled by `scripts/package-*.ps1`, `build-installer.ps1`, `DDpdf-Setup.iss`, `.github/workflows/release-windows.yml` | Only native runtime library DDpdf ships. Not needed by the Hayro-only build. |
| `winres` | Windows-host build dependency (`build.rs`) | Embeds icon/version resources. Build-time only. |
| OpenGL driver | `eframe` Glow renderer | OS integration (WGL / EGL-GLX / CGL). |
| Native file dialogs | `rfd` | Win32 COM on Windows, GTK 3 on Linux, AppKit on macOS. |
| Printing | `src/app/actions.rs` | Shell `Start-Process -Verb Print` on Windows, `lp` on Linux/macOS. |

## Phase 2 parity report

| Reader feature | PDFium | Hayro backend | Notes |
|---|---|---|---|
| Open, page count, page size | ✅ | ✅ | Hayro reads the whole file into memory (no memory mapping, to keep unsafe code out). |
| Encrypted PDFs | ✅ (empty user password) | ✅ (empty user password) | Neither backend prompts for a password yet. |
| Full-page rendering, rotation, mirroring | ✅ | ✅ | |
| High-resolution tiles | ✅ except pages with form widgets | ✅ on every page | Hayro uses one transform for pages and tiles, so form widgets are drawn in tiles too; `TileRenderingUnsupported` is never sent. |
| Annotation appearances | ✅ | ✅ | Hayro draws annotation appearance streams. |
| Link areas (URI, internal, named destinations) | ✅ | ✅ | |
| Text extraction (page / rectangle) | ✅ | ✅ | Hayro: spaces and line breaks are inferred from glyph positions; glyph boxes are approximate (advance × descender-to-ascender). |
| Search with highlight boxes | ✅ | ✅ | Shared matcher. |
| Text export | ✅ | ✅ | |
| Outline | ✅ | ✅ | Explicit, named (`/Dests` and name-tree) and GoTo destinations. |
| Metadata | ✅ | ✅ | Dates are formatted `YYYY-MM-DD hh:mm:ss ±hh:mm` by Hayro, raw `D:` strings by PDFium. |
| Attachments: list / save / save all | ✅ | ✅ | Document-level embedded files (`/Names /EmbeddedFiles`). File-attachment annotations are not listed by either backend. |
| Signatures (listing) | ✅ | ✅ | Neither backend validates signatures. |
| Blend modes, knockout groups, colour-key masks | ✅ | ⚠️ | Hayro documents these as incomplete. Measure on the corpus. |

## Phase 3: measuring

```powershell
# One engine (respects DDPDF_PDF_BACKEND)
ddpdf.exe --bench doc.pdf --width 1200 --search "theorem" | Out-File bench.txt

# Both engines, page-by-page pixel comparison, PNGs for visual review
ddpdf.exe --bench doc.pdf --compare --pages 50 --out renders | Out-File compare.txt
```

Each run prints `key=value` lines: engine start-up, open time, first-page
render, total / p50 / p95 / max page render time, text extraction time, search
time and resident memory. `--compare` adds, per page, the mean absolute
channel difference (0–255) and the share of pixels where some channel differs
by more than 32, then the worst page. Use the PNGs in `--out` to inspect the
worst pages.

Release builds on Windows are GUI-subsystem programs, so always redirect the
output as shown.

### Measurements

One machine (Windows 10 x64, 8 logical cores), release build with LTO, `--width 1200`, first
60 pages, one engine per process. `--tiles` renders every 512×512 tile of the first 10 pages at
2× width, as the viewer does when zoomed in. **Two documents are not a corpus;
these numbers do not pass the Phase 3 gate on their own.**

| Document | Metric | PDFium | Hayro |
|---|---|---|---|
| 42-page Vietnamese maths notes (fonts, formulas) | Page render, all pages | 601 ms | **240–300 ms** |
| | 350 tiles | 1367 ms | **~700 ms** |
| | Text of all pages | 241 ms | **43 ms** |
| | Search "the" (text already read) | 233 ms | **3 ms** (cached) |
| 261-page number-theory textbook, 60 pages rendered | Page render, 60 pages | 820 ms | **~330 ms** |
| | 400 tiles | 1215 ms | **~700 ms** |
| | Text of 60 pages | 217 ms | **72 ms** |
| | Search "the", first run, 2000-hit cap | 283 ms | **61 ms** |

The first page of the 42-page document renders slower in Hayro (34 ms vs 18 ms; the
first page pays for loading fonts), faster for the textbook (8 vs 15 ms).
Resident memory after these runs was 22–35 MiB for PDFium (plus the DLL) and
35–48 MiB for Hayro.

Pixel difference against PDFium on the 42-page document: worst page mean
2.4/255 per channel, 3.7 % of pixels differ by more than 32 (anti-aliasing and
hinting).

Hayro page render times in the two tables above were taken after the
second optimization round below (links cache, colour tables); PDFium figures
are from the same machine earlier the same day. Run-to-run noise is about
±20 %.

Display modes (Smart Dark, Warm Paper) recolor every pixel. Cost of the colour
pass alone on a synthetic 1200×1600 text-like page (release build, same
machine), and total render time of the 60-page textbook afterwards:

| Colour mode | Colour pass before → after | 60-page render after |
|---|---|---|
| Original | — | 330 ms (778 ms before the optimization rounds) |
| Smart Dark | 17 ms → 5 ms (before the thread split) | 440 ms |
| Warm Paper | 152 ms → 4 ms (before the thread split) | 468 ms |

What was tried (build without LTO, three documents, back-to-back):

| Change | Result | Decision |
|---|---|---|
| `vello_cpu` `multithreading` | Page render time down about 35–45 % | **Kept**, capped at 3 worker threads |
| Worker threads 0 / 1 / 2 / 3 / 4 / 7 | 1620 / 1600 / 1300 / 1090 / 1200 / 1230 ms (60 pages) | 3 is the sweet spot; more threads add no speed |
| `hayro-syntax` `unsafe` feature (`flate2`, SIMD image decoding) | Within noise (1042 vs 1095 ms; 2057 vs 2069 ms) | **Not enabled**: no gain for added unsafe code |
| Per-document text cache (250 000 glyphs, oldest page evicted first) | A repeat search or selection no longer re-interprets pages: 61 ms → 3 ms | **Kept** |
| Per-stage timing of a page render | Reading link annotations took 335 ms of 1130 ms for 60 pages: each named-destination link re-walked the whole name tree | Name tree read once per document and links cached per page: **335 → 4 ms** |
| Colour transform | Per-pixel floating point; Warm Paper 152 ms per 1200×1600 page, Smart Dark 17 ms | 256-entry tables (gray pixels), previous-result reuse, up to 3 threads for large rasters: 3–5 ms, output proven bit-identical to the old code by tests |
| Skip the alpha pass | The raster is opaque by construction (opaque white, drawn over) | **Kept**; a test asserts every page pixel is opaque |
| `lto = "fat"` instead of `"thin"` | Not consistently faster (Smart Dark 537 → 684 ms); executable 5 % smaller | **Not adopted** |
| Tile cache for expensive pages (found with two further local books of 454 and 243 pages, not part of the repository) | A page of large JPEGs took about 110 ms **per tile**, because Hayro re-decodes images for every tile. A tile slower than 20 ms now marks its page; later tiles are cut from one cached full-page raster (at most 16 M pixels) | **Kept**: tile benchmark on the 454-page book 4128 → 958 ms; other documents unchanged |
| Compact search cache (12 bytes per character, 2 M character cap, about 24 MiB) | Searching a long book re-interpreted every page each time (752 ms for 454 pages), because the glyph cache holds only 250 000 glyphs and a sequential scan never hits a smaller FIFO cache | **Kept**: a repeated or different search of the same book 752 → 10–25 ms |
| Parallel first search (workers re-open the same file bytes and interpret pages concurrently, 256-page rounds) | First full search of the 454-page book about 960 → 435 ms; 243-page book 497 → 181 ms; results are tested equal to the sequential path, and failures fall back to it | **Kept** |
| `hayro-syntax` `unsafe` feature, re-tested on pages of 2550 px JPEGs | Still within noise (run-to-run swings of ±30 % were larger than any difference) | **Not enabled** |
| Separate single-thread context for tiles and thumbnails | Median of 9 runs: tiles 474 → 470 ms and 756 → 711 ms; a thread-count sweep (0 vs 3 workers) had suggested up to 11 % | **Reverted**: not distinguishable from noise, so not worth the extra code |
| Coalescing or cancelling stale render requests in the worker | The UI already caps pending page and tile requests, and dropping queued requests would leave its pending-sets stale | **Not done** |

Release executable sizes (stripped, thin LTO, Windows x64):

| Build | `ddpdf.exe` | Extra runtime files | Total |
|---|---|---|---|
| Default (Hayro) | 15.0 MB | none | **15.0 MB** |
| Comparison (Hayro + PDFium) | 15.9 MB | `pdfium.dll` 7.8 MB | 23.7 MB |
| Previous default (PDFium only) | 9.2 MB | `pdfium.dll` 7.8 MB | 17.0 MB |

The Hayro executable embeds the standard 14 fonts and the predefined CMaps
(`embed-fonts`, `embed-cmaps`); removing them would shrink it but break
documents that rely on non-embedded standard fonts or CJK CMaps.

### Corpus still to assemble

The roadmap's corpus categories (simple text, vector-heavy, scanned, large
pages, mixed fonts/encodings, transparency/blend modes, annotations and forms,
encrypted, malformed, very long documents) still need legally redistributable
files, each with its source and licence recorded next to it. Do not commit
copyrighted documents.

## Gates

| Gate | Status |
|---|---|
| Phase 0: baseline and inventory reproducible | ✅ inventory; ⏳ corpus |
| Phase 1: no regression with PDFium | ✅ all tests pass; UI unchanged |
| Phase 2: parity report exists, gaps documented | ✅ this document |
| Phase 3: no critical workflow lost; performance and memory acceptable | ⏳ run `--compare` on the corpus; review worst pages; compare release-build timings on Windows, Linux and macOS |
| Phase 4: clean builds without PDFium | ✅ default build, CI and packaging; ⏳ deleting the optional `pdfium` feature |
| Phase 5: release artifacts on each platform | ⏳ packaging, signing/notarization, manual OS checks |

### What remains of Phase 4 (do not start before the Phase 3 gate)

- Delete `src/pdf/pdfium/`, the `pdfium` feature and `pdfium-render`.
- Remove `RenderError::TileUnsupported` and `PdfEvent::TileRenderingUnsupported`
  if no engine can produce them any more.
- Remove the `-WithPdfium` option and the PDFium download/licence code from
  `scripts/package-release.ps1`, and `licenses/pdfium/`.

Already done: the default build, `scripts/`, `build-installer.ps1`,
`.github/workflows/` and the licence report no longer require PDFium;
`rust-version` is 1.92.

## Follow-ups noticed during the migration

- Hayro re-interprets a page's content stream for every tile of an ordinary page too; only pages detected as expensive use the page-raster cache.
- Image-heavy pages remain the slowest (60–150 ms for a 2550 px JPEG page): the JPEG decoder is single-threaded inside Hayro.
- Memory: Hayro's glyph and outline caches are unbounded (`RenderCache` has no
  clearing API in 0.9). They are dropped when the document closes.
- Password prompts are not implemented for either engine.
