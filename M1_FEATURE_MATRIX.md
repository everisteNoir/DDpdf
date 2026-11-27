# DDpdf M1.1 — Essential PDF Reader Feature Matrix

This matrix maps the mainstream, publicly documented SumatraPDF reading workflow to DDpdf. It is deliberately conservative: a menu label or a call delegated to the operating system does not count as full implementation.

Legend:
- **Implemented** — present in DDpdf source with a working code path, but still needs Windows runtime testing unless explicitly verified.
- **Partial** — a usable subset exists; important behavior is missing.
- **Planned** — not implemented yet.
- **Not in scope** — project-specific/proprietary SumatraPDF tooling or unrelated service integrations.

| Sumatra-style capability | DDpdf M1 status | Notes |
|---|---|---|
| Open PDF / command line | Implemented | Native picker and multiple CLI paths |
| Open multiple files | Implemented | Tabs; one active PDFium document is loaded at a time |
| Drag and drop | Implemented | Opens all dropped `.pdf` paths |
| Tabs / next / previous / numbered tab | Implemented | `Ctrl+Tab`, `Ctrl+PageUp/Down`, `Alt+1…9`; per-document page and scroll anchor persistence; cached pages can paint immediately while PDFium reopens the selected tab |
| Multiple windows | Implemented | Starts a second DDpdf process/window |
| Recent files / session restore | Implemented | Stores open paths, active tab, per-document page, absolute scroll offset and normalized continuous-row anchor |
| Single / Facing / Book | Implemented | Book cover is shown alone |
| Continuous scrolling | Implemented | `ScrollArea::show_rows` virtualizes rows; per-tab normalized row-position restore survives viewport/zoom changes |
| High-zoom visible tile rendering | Implemented with form-page fallback | At high target widths, only viewport-intersecting 512 px tiles are rendered; pages with interactive form widgets retain the full-page preview because PDFium matrix+clip rendering cannot include form data |
| Manga mode | Implemented | Reverses Facing/Book spread and horizontal page keys |
| Facing step-one-page | Implemented | Optional overlapping spread navigation |
| Fit Page / Width / Height | Implemented | Aspect ratio uses cached page texture when available |
| Fit Content / trim empty margins | Partial | Fit Content currently aliases Fit Page; trim not implemented |
| Fixed zoom / actual size | Implemented | Toolbar presets and shortcuts |
| Mouse wheel / touchpad | Implemented | smooth-delta scaling compatible with egui 0.29, Shift horizontal, Alt acceleration |
| Touchpad pinch / Ctrl+wheel zoom | Implemented in source; Windows runtime verification required | A thread-specific Win32 message observer captures the synthetic `MK_CONTROL` flag from `WM_MOUSEWHEEL` before Winit 0.29 drops it; pinch input is routed to zoom and the ScrollArea is locked while residual scroll input drains |
| Page pan | Implemented | viewport-wide Hand Tool (`H`) left-drag across page boundaries/gaps, temporary Space+drag, and right-button drag; grab/grabbing cursor feedback |
| Rotate / mirror | Implemented | Display-only transforms |
| Auto-rotate wide pages | Implemented | Per-page render rotation; page links, search bounds and text-selection bounds use the same transform. Actual dimensions are learned on demand as each page renders; unvisited pages use the first-page estimate until requested |
| Search / match options | Implemented | Match Case, Whole Word, each occurrence; clear action invalidates in-flight results and removes highlights |
| Search highlights | Implemented | Glyph rectangles; active match is emphasized |
| Thumbnails | Implemented | Virtualized list, shared bounded cache; visible page work has priority over background prefetch |
| PDF outline/bookmarks | Implemented | Reads bookmark destinations recursively and preserves hierarchy depth in the sidebar and Command Palette |
| Favorites | Implemented | Persisted per file and page |
| Internal / external hyperlinks | Implemented | Only HTTP(S) and mailto external schemes are opened |
| Text selection and copy | Partial | Left-drag rectangular area and extract glyphs inside it; can clear with Esc, outside click, page change or after extraction; still not word/line-aware native selection |
| Document properties | Partial | Common metadata, file size, modified time and page dimensions; advanced encryption/font diagnostics remain open |
| Extract document text | Implemented | Exports all pages to UTF-8 text on the PDF worker; page-range export is not yet available |
| Save As | Partial | Copies original file unchanged; no edited annotations to serialize |
| Print | Partial | Dispatches to OS print verb/`lp`; no built-in print dialog or preview |
| Presentation / fullscreen | Implemented | Basic display modes |
| Command Palette | Implemented | `>` commands, `@` tabs, `#` history, `$` favorites, `%` outline, `&` pages, `=` quick settings, `:` combined results |
| PDF layers / OCG | Planned | No visibility UI yet |
| Interactive form filling | Planned | Form appearances may render; UI interaction/value editing is not implemented |
| Annotation creation/edit/save | Planned | No editing workflow yet |
| Signature information | Partial | Signatures sidebar lists the signature count, signing date, reason and CMS/PKCS payload size; it explicitly does not validate cryptographic integrity, certificates or revocation |
| Signature verification / signing | Planned | Certificate chain, timestamp trust, revocation, signing and certificate-store integration are not implemented |
| Keyboard caret browsing | Planned | Area selection is available instead |
| Link hint mode | Planned | No keyboard link-following hints |
| Document-level attachments / embedded files | Partial | Lists file name and size in the Files sidebar and exports individual or all document-level attachments through the PDFium worker; page-level attachment annotations and open-in-tab are not supported by this PDFium wrapper/API path; attachment editing is not implemented |
| Citation hover preview | Planned | No hover renderer |
| Read aloud | Planned | No TTS |
| EPUB/MOBI/CHM/XPS/DjVu/CBZ/CBR/FB2 | Deferred to M3 | PDF correctness and performance come first |
| SumatraPDF-specific internal script/extension tooling and service integrations | Not in scope | Not part of a general-purpose reader parity target |

## Known implementation caveats

1. DDpdf uses `pdfium-render 0.8.37` and requires a matching 64-bit PDFium API 7543 DLL at runtime.
2. Tabs are presented in the UI, but the worker keeps one active PDFium document open. Switching tabs reloads that tab's PDFium document rather than keeping all documents resident. Per-document page state and a small path-keyed texture cache are retained to make returning to a recent tab faster without increasing the number of open PDFium documents.
3. Print is a system integration path, not a native DDpdf print dialog.
4. `Fit Content` is not content-bound trimming yet.
5. Page dimensions are resolved lazily as pages are rendered. Unvisited pages initially use the first-page dimensions for virtual-scroll estimates; newly rendered pages update geometry and may be re-rendered for Auto-Rotate.
6. Rectangular selection extracts text within a region; complex multi-column layouts may return text in PDF object order rather than visual reading order.
7. The color engine remains bitmap heuristic; M2 will work toward semantic PDF-object recoloring.
8. Attachment support currently covers document-level embedded files only. PDFium does not currently support embedded file attachment annotations, so page-level paperclip attachments are not enumerated or opened.
9. Auto-rotate wide pages is display-only. It does not alter the source PDF page rotation metadata.


## M1.2 additions (source implementation; requires Windows runtime verification)

- Zoom is anchored to the current pointer position in both axes, including centered-page offsets and fixed spread/page-pan origins.
- Page textures use an eight-entry LRU cache with an estimated 96 MiB RGBA budget.
- Release profile remains speed-oriented with `opt-level = 2`, thin LTO, one codegen unit and stripped symbols.


## M1.3 additions (source implementation; requires Windows runtime verification)

- Per-tab reading position now records the current page and scroll offset every reader frame; the saved state includes a normalized within-row fraction for Continuous mode and remains backward-compatible with older settings files.
- The path-keyed eight-texture / 96 MiB estimated RGBA LRU survives tab changes; closing or reloading a file evicts its cached textures and link regions.
- Visible render/search/extraction requests use a priority queue; next-row prefetch and ancillary document details use a separate bounded background queue.
- Full 2,048-page dimension probing was removed from the details task. Per-page dimensions are learned during rendering; Auto-Rotate reissues the page render after actual orientation is known.

## M1.4 additions (source implementation; requires Windows runtime verification)

- Each in-memory tab now retains its page count and per-page measured geometry. Re-activating a tab can immediately show retained path-keyed textures and restore its saved scroll anchor while the one active PDFium document is reopened. Cache-miss render jobs are gated until the correct document reports opened, avoiding stale-generation jobs being lost during fast tab switches.
- Outline, document metadata, embedded-file listing and signature metadata are split into separate bounded background jobs. They are requested when the relevant sidebar/properties UI is opened, and one task is queued per app frame so visible renders can preempt between tasks.
- Raster oversampling is 1.15× display pixel ratio with a 2,400 px target-width ceiling to reduce page raster and upload work; features and page content are not removed.
- The one-PDFium-document model, Glow renderer, 8-texture / estimated 96 MiB LRU and speed-balanced release profile are retained.


## M1.5 rendering additions

| Capability | Status | Notes |
|---|---|---|
| Multi-resolution zoom preview | Implemented in source; runtime verification pending | Scales the closest cached raster immediately while zoom changes, then asynchronously renders the settled resolution after 140 ms. Exact cached zoom variants are reused. Cache matching is strict across document/page/color/rotation/mirror; total texture cache remains limited to 8 entries / estimated 96 MiB. |
| Dragon-head application branding | Implemented in source; runtime verification pending | Embedded transparent black dragon mark in the welcome screen and native window/taskbar icon. No logo is placed beside File in the toolbar, preserving document/tab-name width; PNG-only image decoding. |


## M1.6 tile-rendering additions (source implementation; requires Windows runtime verification)

| Capability | Status | Notes |
|---|---|---|
| Low-resolution page fallback | Implemented in source; runtime verification pending | At high zoom, a 960 px full-page raster remains visible under the high-resolution tile layer. |
| Viewport-only high-resolution rendering | Implemented in source; runtime verification pending | Only 512×512 tile cells intersecting the viewport are submitted to PDFium; the worker allocates a tile-sized bitmap and applies a complete-page matrix plus a tile-sized clipping rectangle to render the crop. |
| Visible tile scheduling | Implemented in source; runtime verification pending | Tile cells nearest the visible region centre are requested first; at most 16 requests are in flight and at most 64 candidates are generated per page/frame. |
| Tile texture cache | Implemented in source; runtime verification pending | 48-entry tile LRU shares the estimated 96 MiB RGBA budget with the page-preview cache; tiles are evicted before previews under combined memory pressure. |
| Toolbar logo placement | Implemented in source | Dragon image is absent beside File to preserve document/tab width; welcome-screen and native window/taskbar branding remain. |

