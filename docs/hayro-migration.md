# Moving DDpdf from PDFium to Hayro

DDpdf renders PDFs with [Hayro](https://github.com/LaurenzV/hayro), a pure-Rust
parser, interpreter and rasterizer. PDFium and `pdfium.dll` have been removed.
This document records how the change was made and the evidence that gated it.

## Status

**Complete.** Phases 0–5 of the roadmap are done, except the two things that
need machines the author did not have: running the app by hand on Linux and
macOS, and signing/notarizing macOS builds.

| Phase | Result |
|---|---|
| 0 — Baseline | PDFium inventory (below); a reproducible benchmark (`ddpdf --bench`); a generated, redistributable corpus ([`pdf-corpus.md`](pdf-corpus.md)). |
| 1 — Backend boundary | `src/pdf/backend.rs`: the worker and UI see only DDpdf-owned types. |
| 2 — Hayro backend | Every operation the reader uses (parity table below). |
| 3 — Validation | 28 generated files and 20 real-world PDFs compared with PDFium page by page, plus UI measurements (below). No critical workflow was lost; one regression found by the corpus (non-embedded CJK text) was fixed. |
| 4 — Remove PDFium | Done: backend, `pdfium-render`, the cargo feature, the run-time selector, DLL packaging, licence texts and CI steps are gone. |
| 5 — Release hardening | CI is set up to build, lint, test and smoke-test the corpus on Windows, Linux and macOS (the Linux and macOS jobs had already passed for the build and tests before the corpus step was added); Windows packaging was run end to end (portable ZIP and installer, no DLL). Hand testing on Linux/macOS and macOS signing remain. |

## Architecture

```text
UI (src/app) ──PdfWorker / PdfEvent──▶ worker thread (src/pdf/worker.rs)
                                         │ owns the engine + the open document
                                         ▼
                              PdfEngine / PdfDocumentBackend   (src/pdf/backend.rs)
                               └── hayro/   hayro + hayro-interpret + hayro-syntax
shared: search.rs (matching), raster.rs (pixels), document.rs (file names)
```

- `PdfEngine::with_document` opens a file and runs a session callback with a
  borrowed `&dyn PdfDocumentBackend`. The worker serves requests inside that
  session until a control message (open, close, shutdown) arrives, so
  Hayro's parsed file and caches need no self-referential storage or unsafe
  code. The interface stays so that an engine could be swapped again.
- The first full-document search re-opens the same file bytes on a few helper
  threads; no engine object crosses threads.
- Rust 1.92 is the minimum (Hayro's requirement).

## What changed for users

- One executable, nothing else to ship or load.
- Form widgets are drawn in high-resolution tiles like any other page (PDFium could not).
- Link areas are placed correctly on pages whose media box does not start at
  the origin. PDFium's old code ignored the origin, and the corpus comparison
  showed 223 differing link boxes on real books, all in Hayro's favour.
- Links to other documents are no longer treated as links within the document.
- Outline entries are one line each; empty titles are not listed.
- Fonts a PDF names but does not embed are looked up among the system's
  fonts when the PDF is a CID font (CJK).

## Phase 0 inventory (what PDFium provided)

| Area | pdfium-render API that was used |
|---|---|
| Library loading | `Pdfium::bind_to_library`, `bind_to_system_library`; `pdfium.dll` beside the executable |
| Open, pages | `load_pdf_from_file`, `PdfDocument::pages`, `PdfPage::width/height` |
| Rendering | `PdfRenderConfig` (target width, rotation, flip, matrix, clip), `render_with_config`, `render_into_bitmap_with_config` |
| Links, text, outline | `PdfPage::links`, `PdfPageText`, `PdfDocument::bookmarks` |
| Metadata, attachments, signatures | `PdfDocument::metadata`, `attachments`, `signatures` |
| Form widgets | `PdfPage::annotations` (only to detect pages that could not be tiled) |

Native pieces that remain, all operating-system integration: the OpenGL
driver (eframe/Glow), native file dialogs (`rfd`), printing (`Start-Process
-Verb Print` / `lp`), `winres` at build time, and the installed fonts.

## Parity

| Reader feature | Hayro backend | Notes |
|---|---|---|
| Open, page count, page size | ✅ | The whole file is read into memory (no memory mapping, to keep unsafe code out). |
| Encrypted PDFs | ✅ empty user password | Neither engine prompts for a password. |
| Full-page rendering, rotation, mirroring | ✅ | |
| High-resolution tiles | ✅ every page | |
| Annotation appearances, form widgets | ✅ | Drawn from appearance streams. |
| Link areas (URI, internal, named destinations) | ✅ | |
| Text extraction (page / rectangle) | ✅ | Spaces and line breaks are inferred from glyph positions. |
| Search with highlight boxes | ✅ | Shared matcher; compact cached text. |
| Text export | ✅ | |
| Outline | ✅ | Explicit, named (`/Dests` and name tree) and GoTo destinations. |
| Metadata | ✅ | Dates are formatted `YYYY-MM-DD hh:mm:ss ±hh:mm`. |
| Attachments: list / save / save all | ✅ | Document-level embedded files. |
| Signatures (listing) | ✅ | Neither engine validates signatures. |
| System fonts for non-embedded CID fonts | ✅ | Windows verified; macOS and Linux font folders are searched but not verified. |

Known limits of Hayro (not regressions unless stated):

- Knockout transparency groups and some colour-key masks are not implemented
  (PDFium did not draw knockout either).
- A catalog without `/Pages` is not repaired (PDFium repaired it).
- Non-embedded **simple** fonts such as Verdana or Calibri are drawn with
  Hayro's built-in Latin substitute: Hayro 0.9 asks the application for fonts
  only for CID fonts. Layout stays correct when the PDF carries `/Widths`, as
  PDF requires for fonts outside the standard 14. Glyph shapes of `€` and `•` in
  the built-in substitutes differ slightly from PDFium's.
- Opening a non-embedded CJK font parses a large system font (about 0.3 s once
  per document).
- Hayro refuses rasters taller or wider than 65 535 px; the UI never asks for
  more than 16 000.

## Gate evidence (Phase 3)

The parity check compared Hayro with PDFium on page count, first page size,
outline, metadata, attachments, signatures, links, text, search hits and
rendered pixels, and flagged every difference. It was a temporary tool and was
deleted with PDFium.

**Generated corpus** (28 files, [`pdf-corpus.md`](pdf-corpus.md)): no crash or
hang in either engine, including 50 000 nested `q`, 100 000 nested `[`, a
self-drawing form and a self-referencing page tree. Search hits, links,
outlines, metadata, attachments and signature fields agreed everywhere. All 16
blend modes, soft masks, shadings, patterns, annotations, form widgets, images
of every colour space and rotated, cropped and negative-origin pages were
compared by eye, side by side, and match. Differences:

| Difference | Verdict |
|---|---|
| Before the system font lookup Hayro drew no non-embedded CJK text at all; PDFium drew two of the four collections | **Fixed**: with the lookup Hayro draws all four. |
| Catalog without `/Pages` | PDFium repairs it, Hayro does not (rare, documented). |
| `bad-truncated.pdf` | Hayro opens it, PDFium refuses. |
| `D:…Z` modification date | Hayro reads it, PDFium returns nothing. |
| Cyclic page tree | Hayro: 0 pages, no hang; PDFium: 1 page. |
| Page of 40 × 14 000 pt at 800 px width | Hayro refuses a 280 000 px raster, PDFium tries to allocate 0.9 GB; the UI never asks. |
| Sub-pixel rectangles (40 000 of them) | Different moiré, accepted. |
| Euro and bullet glyph shapes in non-embedded standard fonts | Cosmetic. |

**Twenty real-world PDFs** (3 to 505 pages, mathematics books and papers,
scans with JPEG pages, a paper with CropBox offsets; run locally and not
distributed): no render failure and no file Hayro could not open that PDFium
could. The comparison found three problems in Hayro's own code, now fixed and
covered by tests: outline titles containing CR LF and hundreds of empty
`/Title ()` items (a book listed 131 outline entries against 39 for PDFium),
and blank metadata rows. Everything else that differed favoured Hayro: 223 link
boxes on pages with an offset media box, one link to another document that
PDFium resolved to the wrong page, and fuller text (PDFium produced control
characters for some math glyphs and missed a title line).

**User interface** (`DDPDF_UI_BENCH`, release build, vsync-locked 60 Hz, median
of three runs, a 3 000-page text document and a 243-page book):

| Scenario | Cold start | First page | Frame interval p50 / p99 / max | Peak memory |
|---|---|---|---|---|
| Hayro, scrolling at 100 % | 212 ms | 331–336 ms | 16.6 / 17.5–18.1 / 28–292 ms | 181–259 MiB |
| PDFium, scrolling at 100 % | 203 ms | 326–329 ms | 16.6 / 17.5–17.9 / 19–286 ms | 163–262 MiB |
| Hayro, 300 % zoom, fast scrolling | — | 312–332 ms | 16.6 / 17.4–17.7 / 21–26 ms | 183–215 MiB |
| PDFium, 300 % zoom, fast scrolling | — | 334–340 ms | 16.6 / 17.9 / 27–32 ms | 175–203 MiB |

At most two frames per run exceeded 33 ms (the book at 100 %, in both engines,
around start-up); none did in the zoomed runs. The user interface is
indistinguishable between the engines.

### Performance measurements (historical comparison with PDFium)

One machine (Windows 10 x64, 8 logical cores), release build with LTO, `--width 1200`, first
60 pages, one engine per process. `--tiles` renders every 512×512 tile of the first 10 pages at
2× width, as the viewer does when zoomed in. PDFium figures were measured before PDFium was removed.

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
| Hayro (current) | 15.0 MB | none | **15.0 MB** |
| PDFium (before) | 9.2 MB | `pdfium.dll` 7.8 MB | 17.0 MB |

The Hayro executable embeds the standard 14 fonts and the predefined CMaps
(`embed-fonts`, `embed-cmaps`); removing them would shrink it but break
documents that rely on non-embedded standard fonts or CJK CMaps.

## Follow-ups

- Run the app by hand on Linux and macOS (file dialogs, drag and drop, printing,
  font lookup in `/usr/share/fonts` and `/System/Library/Fonts`, keyboard
  shortcuts, display scaling) and add macOS signing and notarization.
- Hayro re-interprets a page's content stream for every tile of an ordinary
  page; only pages detected as expensive use the page-raster cache.
- Image-heavy pages remain the slowest (60–150 ms for a 2550 px JPEG page): the
  JPEG decoder is single-threaded inside Hayro.
- Hayro's glyph and outline caches have no clearing API in 0.9; they are
  dropped when the document closes.
- Ask for a password when a file needs one (neither engine ever did).
- Upstream: Hayro 0.9 gives non-embedded simple fonts a keyword-based
  substitute; asking the application for them, as it already does for CID
  fonts, would let DDpdf use the installed Verdana, Calibri and similar fonts.
