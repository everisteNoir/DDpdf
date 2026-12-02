# Hayro migration: inventory, parity and gate status

This document tracks DDpdf's move from PDFium to the pure-Rust
[Hayro](https://github.com/LaurenzV/hayro) engine, following the
*Pure-Rust Performance Roadmap*. PDFium stays the default engine until every
gate below passes.

## Current state

| Phase | Status |
|---|---|
| 0 — Baseline | Inventory done (below). Benchmark tool added: `ddpdf --bench`. First measurements recorded below; a redistributable corpus is still to be assembled. |
| 1 — Backend boundary | Done. The worker talks to engines only through `src/pdf/backend.rs`; the UI never saw engine types and still does not. |
| 2 — Hayro backend | Done for every operation the reader uses (parity table below). Behind the `hayro` Cargo feature. |
| 3 — Validation | Tooling done (`--bench --compare`). Corpus-wide comparison not yet run. |
| 4 — Remove PDFium | **Not started — blocked on the Phase 3 gate.** |
| 5 — Release hardening | Linux and macOS build/test jobs added to CI for the PDFium-free build; packaging and manual OS testing not started. |

## Building and selecting an engine

| Build | Command | Engines |
|---|---|---|
| Default | `cargo build --release --locked` | PDFium |
| Comparison | `cargo build --release --locked --features hayro` | PDFium (default) and Hayro |
| Pure Rust | `cargo build --release --locked --no-default-features --features hayro` | Hayro only; no `pdfium.dll` needed |

With both engines compiled in, `DDPDF_PDF_BACKEND=hayro` selects Hayro at run
time (`pdfium` is the default). The document-properties panel lists the active
engine as "PDF engine".

**MSRV.** Hayro 0.9 requires Rust 1.92. The package keeps
`rust-version = "1.80.1"` because the default (PDFium) build still compiles on
it; any build with `--features hayro` needs Rust 1.92 or newer. Raise
`rust-version` to 1.92 deliberately in Phase 4, when Hayro becomes mandatory;
at that point the `=` pins on `eframe` and `sysinfo` that exist only for the
old MSRV can be revisited.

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

### First measurements

One machine (Windows 10 x64), one document: a 42-page LaTeX-generated
Vietnamese mathematics note set (text and formulas, embedded Type 1/CFF fonts,
no scans or transparency). Release build with both engines, `--width 1200`,
every page rendered, one engine per process. **One document is not a corpus;
these numbers do not pass the Phase 3 gate on their own.**

| Metric | PDFium | Hayro |
|---|---|---|
| Open | 1.9 ms | 1.2 ms |
| First page | 33 ms | 28 ms |
| All 42 pages (sum) | 730 ms | 434 ms |
| Page p50 / p95 | 15.8 / 31.3 ms | 9.3 / 14.9 ms |
| Text of all pages | 340 ms (76 588 chars) | 42 ms (74 362 chars) |
| Search "không" | 379 ms, 218 hits | 45 ms, 218 hits |
| Resident memory after run | 12.8 MiB (+ DLL) | 21.1 MiB |
| Pixel difference vs PDFium | — | worst page: mean 2.4/255, 3.7 % of pixels differ by > 32 (anti-aliasing and glyph hinting) |

Release executable sizes (stripped, thin LTO):

| Build | `ddpdf.exe` | Extra runtime files | Total |
|---|---|---|---|
| PDFium (default) | 9.2 MB | `pdfium.dll` 7.8 MB | 17.0 MB |
| Both engines | 15.6 MB | `pdfium.dll` 7.8 MB | 23.4 MB |
| Hayro only | 14.7 MB | none | 14.7 MB |

The Hayro-only executable embeds the standard 14 fonts and the predefined
CMaps (`embed-fonts`, `embed-cmaps`); disabling them would shrink it but
break documents that rely on non-embedded standard fonts or CJK CMaps.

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
| Phase 4: clean builds without PDFium | ✅ in CI for the Hayro-only build; ⏳ removal itself |
| Phase 5: release artifacts on each platform | ⏳ packaging, signing/notarization, manual OS checks |

### Phase 4 checklist (do not start before the Phase 3 gate)

- Make `hayro` the default feature, then delete `src/pdf/pdfium/`, the
  `pdfium` feature and `pdfium-render`.
- Remove `RenderError::TileUnsupported` and `PdfEvent::TileRenderingUnsupported`
  if no engine can produce them any more.
- Remove PDFium download, DLL copy and packaging steps from
  `scripts/`, `build-installer.ps1`, `DDpdf-Setup.iss` and
  `.github/workflows/release-windows.yml`.
- Update `README.md`, `THIRD_PARTY_NOTICES.md`, `licenses/` and the
  generated licence report (Hayro's embedded standard fonts are Foxit fonts
  carried by `hayro-font`).
- Raise `rust-version` to 1.92.

## Follow-ups noticed during the migration

- Hayro text is re-extracted for every search. A bounded per-document text
  cache (the roadmap's "text/search index" budget) would speed repeat searches.
- `hayro-syntax`'s `unsafe` feature switches Flate decoding to `flate2` and
  enables SIMD image decoding. It is off to keep the dependency tree free of
  extra unsafe code; benchmark it before deciding.
- Password prompts are not implemented for either engine.
