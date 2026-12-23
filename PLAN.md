# DDpdf — Project Plan

> **Status snapshot:** 2026-12-07  
> **Current code baseline discussed in this plan:** `1.3.3` (the PDF engine is Hayro, pure Rust; this plan began with PDFium, so older items below that say PDFium are history: see `docs/hayro-migration.md`).
> **Release:** `1.3.3` — an own Print dialog, a movable take-a-peek, better references and a password box in the web reader; `1.3.2` was a window styled after the web reader, password-protected PDFs and Hayro 0.10; `1.3.1` was Trusted / Untrusted documents, one window, a magnifier that follows the pointer and a web reader that fits the text; `1.3.0` was the web reader, contents from the printed table of contents and a better statement detector; `1.2.0` was references, bibliography and contents (link boxes, printed page numbers, notes, formula search); `1.1.0` was reading mathematics (Smart Margin, two-column reading, maths colour profiles); `1.0.0` was the pure-Rust PDF engine.

## Product definition

DDpdf (DarkDragon PDF) is a native, lightweight, Rust-first document reader inspired by the common reading workflow and feature set of SumatraPDF. It is not a fork or port of SumatraPDF. It uses an independent implementation and credits SumatraPDF in `ACKNOWLEDGEMENTS.md`.

Primary goals:

1. Reproduce the mainstream PDF reading workflow users expect from a mature desktop reader.
2. Keep startup, idle memory, scroll latency, and page-render latency low; measure these instead of assuming Rust automatically makes the program smaller or faster.
3. Build a distinctive, display-only PDF recoloring engine that can eventually recolor text/vector content while preserving embedded images.
4. Keep the source PDF unchanged unless a future explicit editing feature is invoked.
5. Make document navigation, keyboard/touchpad interaction, and session recovery dependable for everyday reading.
6. Maintain a simple Windows distribution path: portable ZIP and installer, both produced and verified by CI.

Out of scope for this reader project: the former infinite canvas, snipping-to-canvas, 2.5D page-flip animation, custom floating/docking workspace, and SumatraPDF's project-specific internal tooling or proprietary services.

## Current project status

- The application is implemented in Rust with `eframe`/`egui`, the Hayro PDF engine (no native PDF library to bundle), a dedicated PDF worker thread, Rayon-based background work where applicable, and Serde settings persistence. A separate web reader (`web/`) shares the colour code and the engine.
- The Windows x64 MSVC Release build has been produced locally.
- The portable ZIP has been created and manually tested by the maintainer.
- The Inno Setup installer has been built and installed/tested locally.
- GitHub Actions CI, tagged Windows release workflows and a Linux and macOS release workflow (`release-unix.yml`) have been configured; a GitHub Release workflow has completed successfully in the current release process.
- The current application version is `1.3.3`. The next release must include only changes that have passed the release checklist.
- The most recent local test run passed **331 tests**. Treat this as a snapshot, not a permanent test-count requirement; the suite may grow.
- The application has a customizable shortcut system, application-icon selection in Settings, and a system-font option for PDF filenames. The final dragon artwork/asset set is maintained separately from the Rust behavior and can be updated without redesigning the reader architecture.

## Release policy

- Keep `Cargo.lock` committed because DDpdf is an application.
- Use `--locked` for CI and release builds.
- Do not push a version tag until the corresponding `main` commit passes CI and the portable/installer packages have been verified.
- A Git tag such as `v1.3.3` triggers the Windows release workflow. A tag is not itself a completed GitHub Release; verify the workflow run and release assets.
- Each Windows release should include:
  - `DDpdf-<version>-windows-x64-portable.zip`
  - `DDpdf-Setup-<version>-x64.exe`
  - `SHA256SUMS.txt`
- Engine crates are pinned with `=` versions in `Cargo.toml` (Hayro `=0.9.0`); there is no PDF binary to download or pin. Move the pins only on purpose, with the corpus and benchmark run.
- Include `THIRD_PARTY_LICENSES.html` and the applicable notices in distributable packages.
- Never commit `target/`, `dist/`, other generated release artifacts to the source repository.

## M1 — Essential PDF Reader (in progress)

### Document lifecycle

- [x] Open one or many PDFs using native picker.
- [x] Open multiple paths from command line.
- [x] Drag and drop one or many PDF files.
- [x] Recent files list.
- [x] Tabs and tab switching.
- [x] New application window.
- [x] Restore tabs and per-document page/scroll position from prior session, including a normalized continuous-row anchor.
- [x] Reload active PDF.
- [x] Save As copy of the source PDF (no annotations are currently editable).
- [x] Built-in print dialog/preview, page range, copies, orientation and printer selection.
- [x] Close a non-active tab without terminating the application (regression fix).
- [x] Keep the remaining active tab valid after removing a tab from the middle or beginning of the tab list (regression fix; continue testing under rapid tab operations).
- [ ] Define and test the expected behavior when the final tab is closed (keep an empty reader window, show a start page, or exit only by explicit user action).

### Navigation and viewing

- [x] Single Page, Facing, and Book layouts.
- [x] Continuous scrolling with virtualized rows.
- [x] Facing step-one-page mode.
- [x] Manga right-to-left page order and arrow-key direction.
- [x] Previous/next, first/last, numeric page input and Go To dialog.
- [x] Back/Forward page history.
- [x] Fit Page, Fit Width, Fit Height, manual zoom and fixed zoom presets.
- [x] True Fit Content based on trimmed content bounds (Smart Margin).
- [x] Rotate left/right and mirror pages.
- [x] Auto-rotate wide pages using per-page orientation; keep links/search highlights/text-selection bounds aligned. Page dimensions are learned as pages render; unvisited pages use the first-page estimate until requested.
- [x] Trim empty margins (Smart Margin: Auto, Manual, per document). [ ] Uniform page-size policy controls.
- [x] Fullscreen and presentation mode.
- [~] Presentation controls: B/W blank the screen, L is a laser dot, page counter. Dual-screen is not done.

### Mouse, touchpad and keyboard

- [x] Wheel and touchpad scrolling through egui ScrollArea.
- [x] Faster wheel multiplier and Alt+scroll acceleration.
- [x] Shift+wheel horizontal pan where supported by the egui backend.
- [x] Native touchpad pinch zoom.
- [x] Ctrl+wheel/right-button+wheel zoom.
- [x] Right-button drag page pan.
- [x] Standard shortcuts for opening, closing, print dispatch, Save As, search, page navigation, tabs, layout, zoom, fullscreen and presentation.
- [x] Command Palette for common commands.
- [x] Configurable shortcut editor with modifier keys and conflict detection.
- [~] Link-hint mode (F). Keyboard caret browsing is not done.

### Tabs and document strip

- [x] Keep document tabs on one horizontal row instead of wrapping onto multiple rows.
- [x] Horizontally scroll the tab strip when open documents exceed the available width.
- [x] Constrain tab width and truncate long filenames visually so several documents remain accessible.
- [x] Preserve the full filename/path for document identity; truncation is display-only.
- [ ] Add automated UI/regression coverage for many tabs, long filenames, horizontal scrolling, and closing the active/non-active tab.

### Discovery and interaction

- [x] Virtualized page thumbnails.
- [x] PDF outline/bookmark sidebar with nested hierarchy depth preserved.
- [x] Persistent page favorites.
- [x] Search across document with Match Case and Whole Word.
- [x] Per-occurrence search results with glyph-bound highlighting and next/previous navigation.
- [x] Internal page links and safe external HTTP(S)/mailto links.
- [x] Area-based text selection and copy through PDFium text extraction.
- [x] Document properties with common embedded metadata, file size, current-page dimensions and displayed dimensions.
- [~] Double click selects a word, triple click a line. Glyph handles are not done.
- [ ] PDF layers / optional content group visibility UI.
- [x] Page labels (printed page numbers) in the page box, status bar, thumbnails, search results and references. [ ] A page-level information panel.
- [x] Document-level attachment panel with name/size listing, individual export and Save All extraction on the PDFium worker (duplicate names are kept distinct).
- [x] Export all document text to UTF-8 `.txt` on the worker thread.
- [ ] Add page-range selection to text export.
- [x] Page-level file-attachment icons (click opens a PDF as a tab, or saves the file) and "Open in a tab" for embedded PDFs.
- [ ] Citation hover preview.

### Forms, annotations, signatures and accessibility

- [ ] Interactive form filling (text, checkbox, radio, list and combo widgets).
- [ ] Annotation creation/editing (highlight, underline, strikeout, free text, ink, note).
- [ ] Annotation save/save-as workflow and undo/redo.
- [x] Read-only signature metadata panel (date, reason and payload size), explicitly marked unverified.
- [ ] Cryptographic signature validation, certificate-chain/trust, timestamp trust and revocation checks.
- [ ] Tagged PDF accessibility and structured reading support.
- [ ] Read aloud (TTS).

### Settings and application experience

- [x] Persist application settings with backward-compatible Serde defaults/migrations.
- [x] Customize keyboard shortcuts and preserve custom mappings across restarts.
- [x] Select a custom application/window icon from an image file and persist the selected asset for subsequent launches.
- [x] Use the system UI font for PDF filenames to reduce missing-glyph/font issues in document tabs and title areas; PDF page content remains rendered by the engine.
- [x] Remove redundant static `DDpdf` branding from the file/tab strip where it does not provide useful information.
- [ ] Add an explicit icon gallery for bundled logo variants (light/dark/monochrome/seasonal) after the final asset set is committed; retain custom image selection as an option.
- [ ] Add an Appearance section for theme and UI scale only if these controls are not already present in the current Settings implementation; avoid duplicate controls.
- [ ] Add settings import/export and a clear/reset-to-defaults flow.
- [ ] Document which settings require restart (for example, the embedded Windows executable icon cannot be changed at runtime).

M1 is not complete until the common reader functions are implemented or explicitly documented as unsupported with a technical reason. `docs/m1-milestones.md` is the status source of truth.

## M1.3 — Tab restoration and responsive loading

- [x] Persist each tab's current reading position, not just the page number; maintain backward compatibility for existing settings.
- [x] Reuse a small path-keyed page texture cache across tabs while keeping only one PDFium document open.
- [x] Prioritize visible page renders over prefetch and ancillary metadata work.
- [x] Resolve actual page dimensions lazily during page rendering instead of scanning thousands of pages before the reader becomes responsive.
- [ ] Verify the source on Windows with large mixed-size PDFs, multi-tab switching, session restart and rapid navigation.

## M1.4 — Fast tab reactivation & progressive loading

- [x] Preserve each in-memory tab's page count, measured geometry, page index and scroll anchor.
- [x] Repaint cached path-keyed textures immediately while the single PDFium worker reopens the selected document; do not enqueue uncached renders until the correct document generation reports opened.
- [ ] Split outline, metadata, attachment and signature inspection into independent bounded background jobs and request them only when the corresponding UI is opened. Visible document rendering always has priority.
- [x] Keep display raster oversampling modest (currently targeted at approximately 1.15×) and cap target width (currently targeted at 2,400 px) to reduce render/transfer cost without disabling reader capabilities; benchmark and tune on real documents.
- [x] Retain one active PDFium document, bounded cross-tab texture LRU, Glow rendering and the existing release optimization profile. No additional runtime dependency is required for this design.

## M2 — PDF Color Engine (highest product differentiator)

- [x] Original, Smart Dark, Warm Paper, Full Invert and Custom bitmap modes.
- [x] Preserve saturated-color pixels toggle.
- [x] Persistent custom foreground/background RGB values.
- [x] Colour profile, Smart Margin and zoom kept per document. [ ] Named colour presets.
- [ ] Render benchmark by page complexity and resolution.
- [ ] Inspect PDF page objects and classify text, vector paths, images, shadings, annotations and form appearances.
- [ ] Recolor text and vector fills/strokes while preserving raster images.
- [ ] Scan-specific and grayscale-photo-aware modes.
- [ ] Live preview without stale texture artifacts.

## M3 — Additional document formats

Evaluate and add common formats supported by SumatraPDF only after PDF is reliable: EPUB, MOBI, CHM, XPS, DjVu, CBZ/CBR, FB2 and image folders. Evaluate engine fit and licenses separately. Do not bundle a second large engine without a measured reason.

- [ ] Write a format/engine feasibility matrix, including dependency size, license, maintenance status and memory cost.
- [ ] Prototype one additional format only after the PDF feature baseline and performance budget are stable.

## M4 — Performance, quality and packaging

### Completed release engineering

- [x] Windows x64 MSVC Release build.
- [x] Windows portable package (ZIP), including the application executable, required notices; manually tested by the maintainer.
- [x] Windows installer using Inno Setup; locally installed and tested by the maintainer.
- [x] CI workflow for formatting, Clippy, tests and Windows release build.
- [x] Tag-triggered Windows release workflow that packages Portable ZIP and installer and publishes GitHub Release assets.
- [x] Generate SHA256 checksums for distributable artifacts.
- [x] Verify third-party licenses and runtime notices for distributable builds through `cargo-about` and the bundled notices.
- [x] Keep generated `target/` and `dist/` directories out of Git using `.gitignore`.

### Performance and quality work remaining

- [ ] Establish reproducible comparison baseline against a named SumatraPDF release on the same documents and machine.
- [ ] Measure cold start, open-to-first-page, p50/p95 page render, scroll frame pacing, memory and idle process footprint.
- [ ] Publish benchmark methodology and representative test documents (without distributing copyrighted PDFs).
- [ ] Bounded decoded-page cache with a documented memory budget and visible-page prefetch.
- [ ] Cancellation/coalescing of stale render requests during fast scrolling and tab switching.
- [ ] Automated tests for color transforms, settings migration, page layouts, search and worker generations; expand coverage for tab lifecycle regressions.
- [ ] Test portable and installer packages on a clean Windows 10/11 x64 VM without Rust or Visual Studio installed.
- [ ] Verify runtime dependencies (any required Microsoft runtime) on a clean machine.
- [ ] Verify upgrade and uninstall behavior, including preservation of user settings and recent-document data.

## M5 — Stabilization & Quality Assurance (next development phase)

The immediate development phase after the current release-preparation work. Stabilization takes priority over adding large new subsystems.

### Document and tab reliability

- [ ] Regression-test opening 10–20 documents, switching rapidly, closing first/middle/last tabs and closing the active document during background rendering.
- [ ] Verify the horizontal tab strip with long filenames, narrow windows, high-DPI scaling and many open documents.
- [ ] Verify that closing a tab never invalidates an in-progress UI iteration or leaves a stale active-tab index.
- [ ] Verify the final-tab behavior is intentional and consistent.

### PDF and worker reliability

- [ ] Test large PDFs (hundreds/thousands of pages), mixed page sizes, rotated pages, scanned pages and image-heavy documents.
- [ ] Test corrupt, truncated, encrypted/password-protected and permission-denied PDFs; show recoverable errors rather than panic or silent termination.
- [ ] Test rapid tab switching while the worker is opening documents and rendering visible pages.
- [ ] Test cancellation, stale document generations and worker shutdown while requests are queued.
- [x] No PDF object crosses the worker-thread boundary (the engine is owned by the worker; the UI gets owned data).

### Settings and session reliability

- [ ] Test migration from every supported legacy settings shape.
- [ ] Test custom shortcuts, shortcut conflicts, icon selection and system-font filename rendering across restart.
- [ ] Test session restore after normal exit, forced process termination and missing/moved source files.

### Release acceptance

- [ ] Run format, Clippy, all tests and Release build on Windows x64.
- [ ] Install and run the portable package from a path outside the repository.
- [ ] Install, upgrade and uninstall the setup package on a clean Windows VM.
- [ ] Verify application icon in Explorer, taskbar, Start Menu and installer; account for Windows icon cache when testing.
- [ ] Verify `THIRD_PARTY_LICENSES.html`, notices and SHA256 values in the final release.

## M6 — Advanced Reading Experience (planned)

Implement only after the M5 stability baseline is satisfied. Reuse the engine's capabilities and existing UI patterns; avoid adding large dependencies without measured need.

- [ ] Improve document outline navigation, including keyboard navigation and a clear empty-state for PDFs without outlines.
- [x] Favorites can be renamed (right-click); delete and the list already existed.
- [ ] Improve search results navigation, result context/snippets and clear visual indication of the active match.
- [~] Presentation controls done; reliable dual-screen behavior is not.
- [ ] Add a page labels and page information panel where metadata is available.
- [ ] Add annotation creation/editing only with a defined engine support and persistence design; include undo/redo and Save As behavior.
- [ ] Evaluate form filling and interactive widget support.
- [ ] Evaluate read-aloud/TTS with platform-native APIs before adding a bundled speech engine.

## M7 — Windows integration (planned)

- [ ] Optional “Open with DDpdf” file association registration and safe uninstall reversal.
- [ ] Verify drag-and-drop from Windows Explorer, including multiple files and paths with Unicode characters.
- [ ] Recent Documents integration and a clear-history control.
- [ ] Windows taskbar Jump List support if it can be implemented without a heavy dependency.
- [ ] Check for updates using a transparent, user-controlled mechanism; do not silently download or install updates.
- [ ] Ensure file associations, shell registrations and shortcuts are opt-in or clearly disclosed.

## M8 — Math Intelligence: what is left (planned)

Structure index, formula search, notes with anchors, explicit references with a local map, figures and tables, and the contents from the document's own table of contents are done (see `CHANGELOG.md`, `docs/math-reading.md`). What remains of the original proposal:

### Export
- [ ] Export selected notes, excerpts and formula text to Typst, LaTeX and Markdown, grouped by chapter or section, with page references.
- [ ] Mark lossy or uncertain formula text in the export; escape special characters; deterministic templates; tests with Unicode and Vietnamese text and common notation.
- [ ] Export only what the user selected; notes export/import as a backup.

### Notes
- [ ] Link a note to another note or to an object; filters by section and object type.

### Index views and relations
- [x] Equations view (numbered equations) and Symbols view (frequent symbols with the nearby explanation, from "Let G be ..." and "where n is ...").
- [ ] Unnumbered displays in the Equations view where reliable; a user collection of pinned results.
- [x] Filter the Structure list by chapter and confidence.
- [x] Links added or removed by hand; every link's basis is shown (stated, inferred, added, removed).
- [ ] Relationship kinds beyond mention/contains/proof: `uses`, `defines`, `same_symbol`, `related_to` (each marked as inferred).
- [x] Mentions: plural keywords ("Lemmas 1 and 2") and "by the previous proposition" (the nearest of the kind within two pages, not the one the words are in).
- [x] Chapter map and document map next to the local map (with a list alternative).
- [x] Statements and tables that continue on the next page (a theorem left open at the foot of a page; a table with "(continued)" captions): the peek and the box show the parts.
- [ ] Proofs, which are taken as the block of their label only, and tables whose second part has no caption.

### Formula search
- [ ] Small syntax tree for structural and subexpression matching; search from a symbol to the pages and statements that use it.

### Analysis control
- [x] A status for the document (not read, reading, partly read, ready, needs review) with pause, cancel and restart.
- [x] Settings: automatic or manual analysis, background workload.
- [ ] Settings: size of the stored index.
- [x] Pages analysed on several threads (detection and references; reading the text stays on the PDF thread, which is about four fifths of the time).
- [ ] Further speed: fewer per-line allocations in the mention scan.

### OCR and advanced recognition
- [ ] Optional OCR for pages with no text layer (explicit action, cancellable, replaceable backend, confidence and coordinates kept, review and correction UI).
- [ ] Mathematical formula recognition from images, never shown as verified LaTeX without review; AI-assisted features only opt-in and separate from deterministic ones.

### Quality
- [ ] Metrics on the local corpus: precision and recall per structure type, reference resolution accuracy, note-anchor recovery after re-reading, time to first result, peak memory.
- [ ] A regression fixture for each reported detector bug, where licensing permits (`examples/make_corpus.rs`).

## M9 — Web reader (exploration, planned)

A static page that opens a PDF in the browser, with only recolouring (the colour modes of the app) and simple text search. Nothing is uploaded: the file is read, drawn and searched in the browser. It must not change the desktop app.

- [x] Prototype apart from the app (`web/proto`, driven from Node.js): a separate crate (not a member of the app's workspace, so `Cargo.lock` and the app's build do not move) that opens a PDF with Hayro, draws a page, recolours it and searches its text, built for `wasm32-unknown-unknown`.
- [~] Measure before committing: size of the `.wasm` (gzip), time to the first page, time per page, and memory on a large document, in a desktop and a phone browser.
  - Measured in Node.js (single thread, `opt-level = "s"`, LTO): `.wasm` 3.9 MB raw, 1.7 MB gzip (Hayro's embedded fonts and cmaps included); instantiate about 15 ms; a 33 MB, 946-page book opens in about 90 ms; first page 35-300 ms, later pages 20-150 ms including the dark recolour at 900 px; text of a page 2-10 ms; memory 20-105 MiB. Then, in the in-app browser: WebAssembly SIMD (`+simd128`) made drawing two to three times faster (a page 20-90 ms before, 4-87 ms after, with `opt-level = 3`; the `.wasm` is 4.7 MB, 1.9 MB gzip); canvases of far pages are released while scrolling; the text of every page is read in the background so a search of a 946-page book answers in about 0.2 s once that is done (4.7 s when it is not). Still to do: a real phone.
- [ ] Fonts: the app replaces fonts that are not embedded with the system's; a browser cannot list them, so decide on a small bundled fallback set (and its size and licences).
- [ ] If the numbers are good: split the engine (open, draw, recolour, extract text, search) into a crate with no egui and no operating system code, used by the app and by the web page. Its own pull request, with the app's tests unchanged.
- [~] Web page (`web/site`): open by picker or drop, scroll and zoom, colour mode, search (accent-insensitive) with jump to the page, remembered settings in `localStorage`. Matches are highlighted on the page, with next/previous (Enter, Shift+Enter) and a counter; tried in the in-app browser, desktop and phone size. Text selection (word, line, drag, copy), a Contents drawer, page labels and attached files use the app's own `text.rs` and `objects.rs`. No Structure view, notes or Windows features.
- [x] Single thread or a Web Worker instead of the PDF thread and the analysis threads; no use of the file system. (A Web Worker; rendering is one page at a time, nearest to the viewport first.)
- [~] Release: static files on GitHub Pages, built by CI (`.github/workflows/pages.yml`: built on every pull request that touches `web/`, published when it reaches `main`, not from a tag: Pages refuses deployments from tags unless the environment is configured, and the page has its own life apart from the desktop versions), with the licence notices (`NOTICES.txt`, `THIRD_PARTY_LICENSES.html`). Waiting for the first deployment.
- [x] Fit text (the margins of the page are hidden, a page with something in them keeps it), a slim bar on a phone, a link to the GitHub repository, the logo, and opening a PDF from an https link (the site must allow it with CORS; `?url=` only fills the box, except for the owner's own site). Smart Margin of the app (the shared analysis) is not in the web page yet.

## M10 — Reliability, security and one window (in progress)

`[~]` marks work whose pull request is open.

### Done
- [x] Trusted / Untrusted documents: every PDF starts Untrusted; external links and saving embedded files need the reader's own decision, kept per document (`src/app/trust_store.rs`).
- [x] Link addresses checked (http, https, mailto only; length, no control characters, no user name), attachment names shortened, the web page has a content security policy and no longer fetches an address from `?url=` unless it is on the same site.
- [x] Limits for odd files (tree walks, page labels, huge rasters, large attachments), a panic in one request no longer ends the PDF worker, `cargo audit` in CI, hostile files in the test corpus.
- [x] Copyright and licence audit (`COPYRIGHT_AUDIT.md`, `CONTRIBUTING.md`, notices for embedded data).
- [x] One window: opening a PDF while DDpdf runs adds it as a tab of that window; saved windows come back as the tabs of one (1.3.1).
- [x] The magnifier stays while the button is held and follows the pointer from page to page; it is never drawn off the page (1.3.1).

### Next
- [ ] A crash log: a panic hook that writes the message and a backtrace to a file in the settings folder (the release build has no console, so a panic is only a window that disappears).
- [ ] UI tests with simulated pointer and keys (for example `egui_kittest`), starting with the magnifier, tabs and the trust dialog: bugs of the mouse got past tests that only call functions.
- [ ] Password-protected PDFs: ask for the password instead of the message that the file cannot be opened.
- [ ] Say plainly in the README what the engine does not do (JavaScript, forms, some encryption), and how a document that needs it is shown.
- [ ] Hardening that was left: restart the PDF worker if it dies; check the request generation inside the search and text-export loops; cap the links of a page and the length of titles and names; guard the page size in the web build.
- [ ] Windows file association ("Open with DDpdf", from M7) first among the Windows items: it is how most files reach the app, and it is what the one-window behaviour serves.

## Wished for (needs help or a decision before it starts)

Things the project wants but will not start now: the project has one maintainer, and the reading algorithms already in the app come first.

- **OCR for scanned books.** So that Outline, references and search work on scans. Notes are in `IDEA-OCR.md`. What was learnt so far:
  - Engines of pure Rust (no C/C++ runtime) are preferred: PP-OCRv6 Tiny with `rten` (Apache-2.0, 3-6 MB) is the first candidate, `ocrs` and PP-OCRv6 Small the ones to compare with.
  - Keep it behind a narrow `OcrEngine` interface whose result is the `RawGlyph` the detector already reads, so an engine can be replaced and the Structure code does not change.
  - Measure on the project's own pages without hand labels: draw born-digital PDFs to images, run OCR, and compare the text and the detector's result with those from the real text.
  - Security: model hashes pinned in the app's source (no manifest to download), limits on image and tensor size, time and memory, and a worker process for anything heavy and rare.
  - Needs: someone to test on real scans, a decision on licences of the models (Indra's weights are restricted and share-alike; Texo is AGPL, so neither is in the default build).
- **Math OCR** (a formula selected by the reader becomes LaTeX). A small feature after text OCR. Candidates: PP-FormulaNet-S (Apache-2.0, 221 MiB, needs checking that `rten` has the operators), Indra Math (about 19 MB, licence problem).
- Contributions and testers are welcome for both.

## Architecture principles

- Rust owns application state, UI, navigation, settings, input and color policies.
- The PDF engine (Hayro) is used from a dedicated worker thread; its objects never cross the thread boundary, and each request is guarded against a panic so one broken page does not end the worker.
- UI receives owned data such as RGBA buffers, outline entries, metadata, text and link rectangles.
- Cache keys include document generation, page, target width, rotation/mirror and color options.
- Use visible-page virtualization and bounded caches; do not render every page eagerly.
- Keep tab mutation safe: do not remove/reorder tab vector elements while iterating over that same collection for UI rendering; collect actions and apply them after the iteration.
- Prefer system UI fonts for filenames and application chrome; PDF page text remains rendered by the engine according to the PDF's own font resources/fallback behavior.
- Keep runtime dependencies and bundled assets minimal. Do not embed large font families or additional rendering engines without a measured reason.
- Do not claim performance leadership without benchmark results.

## SumatraPDF and Okular references

SumatraPDF is the reference for familiar reader workflows and publicly documented user-facing behavior. Okular is an additional reference for configurable reading, navigation, annotation and accessibility workflows. DDpdf remains independently implemented and does not embed or redistribute either project's source, artwork or binaries. See `ACKNOWLEDGEMENTS.md` and `THIRD_PARTY_NOTICES.md`.

## Release checklist

Before creating a release tag:

1. Confirm the intended version in `Cargo.toml` and ensure `Cargo.lock` is updated.
2. Run `cargo fmt --all -- --check`.
3. Run `cargo clippy --locked --all-targets -- -D warnings`.
4. Run `cargo test --locked --all-targets`, and read the log of the `cargo audit` CI job (known vulnerabilities in dependencies; it informs, it does not block).
5. Run `cargo build --release --locked --target x86_64-pc-windows-msvc`.
6. Generate `THIRD_PARTY_LICENSES.html` and verify notices.
7. Run the portable and installer packaging scripts.
8. Test both packages on a clean Windows machine/VM.
9. Commit and push all release source changes to `main`; wait for CI to pass.
10. Create and push the version tag (for example, `v1.3.3`).
11. Verify the tagged Release workflow succeeds and that the GitHub Release contains Portable ZIP, Installer and `SHA256SUMS.txt`.
12. Install the published installer and verify the published Portable ZIP, not only local build outputs.

## Attribution and licensing

SumatraPDF is the reference for familiar reader workflows and publicly documented behavior. DDpdf is independently implemented and does not embed or redistribute SumatraPDF's source, artwork or binaries. Okular is used as a feature/workflow reference only. Preserve project attribution in `ACKNOWLEDGEMENTS.md`, and include third-party license information in `THIRD_PARTY_NOTICES.md` and `THIRD_PARTY_LICENSES.html`.
