# DDpdf — Project Plan

## Product definition

DDpdf (DarkDragon PDF) is a native, lightweight, Rust-first document reader inspired by the common reading workflow and feature set of SumatraPDF. It is not a fork or port of SumatraPDF. It uses an independent implementation and credits SumatraPDF in `ACKNOWLEDGEMENTS.md`.

Primary goals:

1. Reproduce the mainstream PDF reading workflow users expect from a mature desktop reader.
2. Keep startup, idle memory, scroll latency, and page-render latency low; measure these instead of assuming Rust automatically makes the program smaller or faster.
3. Build a distinctive, display-only PDF recoloring engine that can eventually recolor text/vector content while preserving embedded images.
4. Keep the source PDF unchanged unless a future explicit editing feature is invoked.

Out of scope for this reader project: the former infinite canvas, snipping-to-canvas, 2.5D page-flip animation, custom floating/docking workspace, and SumatraPDF's project-specific internal tooling or proprietary services.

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
- [x] Dispatch Print to the system's PDF print action.
- [ ] Built-in print dialog/preview, page range, copies, orientation and printer selection.

### Navigation and viewing
- [x] Single Page, Facing, and Book layouts.
- [x] Continuous scrolling with virtualized rows.
- [x] Facing step-one-page mode.
- [x] Manga right-to-left page order and arrow-key direction.
- [x] Previous/next, first/last, numeric page input and Go To dialog.
- [x] Back/Forward page history.
- [x] Fit Page, Fit Width, Fit Height, manual zoom and fixed zoom presets.
- [ ] True Fit Content based on trimmed content bounds (currently aliases Fit Page).
- [x] Rotate left/right and mirror pages.
- [x] Auto-rotate wide pages using per-page orientation; keep links/search highlights/text-selection bounds aligned. Page dimensions are learned as pages render; unvisited pages use the first-page estimate until requested.
- [ ] Trim empty margins and uniform page-size policy controls.
- [x] Fullscreen and presentation mode.
- [ ] Presentation controls/dual-screen behavior parity.

### Mouse, touchpad and keyboard
- [x] Wheel and touchpad scrolling through egui ScrollArea.
- [x] Faster wheel multiplier and Alt+scroll acceleration.
- [x] Shift+wheel horizontal pan where supported by the egui backend.
- [x] Native touchpad pinch zoom.
- [x] Ctrl+wheel/right-button+wheel zoom.
- [x] Right-button drag page pan.
- [x] Standard shortcuts for opening, closing, print dispatch, Save As, search, page navigation, tabs, layout, zoom, fullscreen and presentation.
- [x] Command Palette for common commands.
- [ ] Fully configurable shortcut editor.
- [ ] Keyboard caret browsing and link-hint mode.

### Discovery and interaction
- [x] Virtualized page thumbnails.
- [x] PDF outline/bookmark sidebar with nested hierarchy depth preserved.
- [x] Persistent page favorites.
- [x] Search across document with Match Case and Whole Word.
- [x] Per-occurrence search results with glyph-bound highlighting and next/previous navigation.
- [x] Internal page links and safe external HTTP(S)/mailto links.
- [x] Area-based text selection and copy through PDFium text extraction.
- [x] Document properties with common embedded metadata, file size, current-page dimensions and displayed dimensions.
- [ ] Text selection using glyph/word/line handles (current selection is a rectangle).
- [ ] PDF layers / optional content group visibility UI.
- [ ] Page labels and page-level information panel.
- [x] Document-level attachment panel with name/size listing, individual export and Save All extraction on the PDFium worker (duplicate names are kept distinct).
- [x] Export all document text to UTF-8 `.txt` on the worker thread.
- [ ] Add page-range selection to text export.
- [ ] Page-level file-attachment annotation icons and opening embedded PDFs in a tab; the selected PDFium API does not expose embedded page-attachment payloads.
- [ ] Citation hover preview.

### Forms, annotations, signatures and accessibility
- [ ] Interactive form filling (text, checkbox, radio, list and combo widgets).
- [ ] Annotation creation/editing (highlight, underline, strikeout, free text, ink, note).
- [ ] Annotation save/save-as workflow and undo/redo.
- [x] Read-only signature metadata panel (date, reason and payload size), explicitly marked unverified.
- [ ] Cryptographic signature validation, certificate-chain/trust, timestamp trust and revocation checks.
- [ ] Tagged PDF accessibility and structured reading support.
- [ ] Read aloud (TTS).

M1 is not complete until the common reader functions are implemented or explicitly documented as unsupported with a technical reason. `M1_FEATURE_MATRIX.md` is the status source of truth.

## M2 — PDF Color Engine (highest product differentiator)
- [x] Original, Smart Dark, Warm Paper, Full Invert and Custom bitmap modes.
- [x] Preserve saturated-color pixels toggle.
- [x] Persistent custom foreground/background RGB values.
- [ ] Color presets with per-document settings.
- [ ] Render benchmark by page complexity and resolution.
- [ ] Inspect PDF page objects and classify text, vector paths, images, shadings, annotations and form appearances.
- [ ] Recolor text and vector fills/strokes while preserving raster images.
- [ ] Scan-specific and grayscale-photo-aware modes.
- [ ] Live preview without stale texture artifacts.

## M3 — Additional document formats

Evaluate and add common formats supported by SumatraPDF only after PDF is reliable: EPUB, MOBI, CHM, XPS, DjVu, CBZ/CBR, FB2 and image folders. Evaluate engine fit and licenses separately. Do not bundle a second large engine without a measured reason.

## M4 — Performance, quality and packaging
- [ ] Establish reproducible comparison baseline against a named SumatraPDF release on the same documents and machine.
- [ ] Measure cold start, open-to-first-page, p50/p95 page render, scroll frame pacing, memory and idle process footprint.
- [ ] Bounded decoded-page cache and visible-page prefetch.
- [ ] Cancellation/coalescing of stale render requests during fast scrolling and tab switching.
- [ ] Automated tests for color transforms, settings migration, page layouts, search and worker generations.
- [ ] Windows portable package and installable build.
- [ ] CI formatting, check, tests and release build.
- [ ] Verify third-party licenses and runtime notices for every distributable build.

## Architecture principles

- Rust owns application state, UI, navigation, settings, input and color policies.
- PDFium is accessed from a dedicated worker thread; PDFium handles never cross the thread boundary.
- UI receives owned data such as RGBA buffers, outline entries, metadata, text and link rectangles.
- Cache keys include document generation, page, target width, rotation/mirror and color options.
- Use visible-page virtualization and bounded caches; do not render every page eagerly.
- Do not claim performance leadership without benchmark results.

## SumatraPDF attribution

SumatraPDF is the reference for familiar reader workflows and publicly documented user-facing behavior. DDpdf is independently implemented and does not embed or redistribute SumatraPDF's source, artwork, or binaries. See `ACKNOWLEDGEMENTS.md` and `THIRD_PARTY_NOTICES.md`.


## M1.3 — Tab restoration and responsive loading

- [x] Persist each tab's current reading position, not just the page number; maintain backward compatibility for existing settings.
- [x] Reuse a small path-keyed page texture cache across tabs while keeping only one PDFium document open.
- [x] Prioritize visible page renders over prefetch and ancillary metadata work.
- [x] Resolve actual page dimensions lazily during page rendering instead of scanning thousands of pages before the reader becomes responsive.
- [ ] Verify the new source on Windows with large mixed-size PDFs, multi-tab switching, session restart and rapid navigation.

## M1.4 — Fast tab reactivation & progressive loading

- Preserve each in-memory tab's page count, measured geometry, page index and scroll anchor. Repaint cached path-keyed textures immediately while the single PDFium worker reopens the selected document; do not enqueue uncached renders until the correct document generation reports opened.
- Split outline, metadata, attachment and signature inspection into independent bounded background jobs and request them only when the corresponding UI is opened. Visible document rendering always has priority.
- Reduce display raster oversampling to 1.15× and cap target width at 2,400 px to reduce render/transfer cost without disabling reader capabilities.
- Retain one active PDFium document, bounded cross-tab texture LRU, Glow rendering and the existing release optimization profile. No additional runtime dependency.
