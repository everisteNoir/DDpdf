# DDpdf Progress

## M1.6.1 — Rotated tile matrix correction (v0.3.2)

- Fixed the pre-rotation translation vectors for 90° and 270° tile rendering. The previous vectors were rotated by `PdfMatrix` composition and shifted the rendered page outside the expected raster bounds.
- The all-quarter-turn matrix regression test now specifies the required output bounds for rotations 0°, 90°, 180° and 270° with non-zero tile offsets.
- No changes to tile size, cache limits, request scheduling, interactive-form fallback, PDFium version, zoom, or other reader features.
- Requires Windows verification: `cargo fmt --all`, `cargo check`, `cargo test`, `cargo build --release`, followed by visual tests using rotated and mirrored PDFs.

# DDpdf (DarkDragon PDF) — Progress Log

## M1.6 — Visible high-resolution tile rendering (v0.3.1 source)

- At display target widths over 1,600 px, keep a 960 px full-page preview as the fallback image and render only 512×512 high-resolution tiles that intersect the viewport. PDFium receives a page-to-device transform and a tile-sized clipping rectangle while writing directly into a tile-sized bitmap; temporary memory is proportional to the tile, not the entire high-resolution page. The implementation uses APIs already present in the pinned pdfium-render 0.8.37.
- The tile grid uses the rotated page coordinate space. Visible cells are calculated from the page/viewport intersection and prioritized by distance to the visible region centre. Requests are bounded to 16 in flight and a maximum of 64 candidate cells per frame; newly exposed cells are requested on subsequent repaints.
- Add a 48-entry tile LRU and account tile pixels together with the existing page-preview textures under the estimated 96 MiB RGBA budget. Under pressure, tile details are evicted before the low-resolution page previews. Cache keys include document path, page, tile geometry, color options, rotation and mirror state.
- Preserve the prior full-page rendering path for ordinary zoom levels and keep the full-page preview as the high-zoom fallback on pages with interactive form widgets. The PDFium 0.8.37 matrix+clip path does not draw form data, so those pages deliberately do not receive tile overlays. The worker caches this per-page decision to avoid repeating annotation scans.
- The toolbar has no dragon image beside File; the black dragon remains on the welcome screen and native app/window icon.
- Add unit tests for bounded raster geometry, visible-only tile calculation, viewport-centre ordering and off-screen page suppression. Add the form-widget fallback to the Windows checklist.

**Verification:** this container has no `rustc`/`cargo`; source review and ZIP integrity only. Run `cargo fmt --all -- --check`, `cargo check`, `cargo test`, and `cargo build --release` on Windows, then complete `M1.6_TEST_CHECKLIST.md`. Treat runtime tile alignment and memory use as unverified until checked against real PDFs at 400–800% zoom.

## M1.5 — Multi-resolution zoom cache and DarkDragon branding (v0.2.9 source)

- When the display target width changes, draw the closest cached raster for the same document/page/color/rotation/mirror variant immediately. The cached page is scaled by the GPU while the user zooms; after 140 ms without a further target-width change, queue a single PDFium render at the settled target width. The exact-resolution texture is cached, so revisiting a previous zoom level is a cache hit instead of a new PDFium render.
- All cache identity fields except target width must match. A fallback from another PDF, page, color mode/options, rotation or mirror setting is never allowed. Cache fallback accesses refresh the LRU queue. Keep the existing 8-texture / estimated 96 MiB limit, and pause next-row prefetch during the short zoom-settle period.
- Add two cache-selection regression tests. Add `assets/dragon-head.png` and `assets/ddpdf-icon.png`; the transparent black dragon mark appears on the empty state, and the light-backed icon is passed to the native eframe viewport. A later toolbar pass deliberately removed the dragon from beside File to preserve document/tab-name width. `image` 0.25.2 is used directly with PNG-only features for these embedded resources, keeping the project’s declared Rust 1.80.1 compatibility target.
- Performance references reviewed: SumatraPDF's public rendering/cache behavior uses cached page/zoom/rotation variants and asynchronous rendering; Okular's generator contract requests page pictures at the desired size, while its core tracks pixmap memory and prefers freeing pages farthest from the viewport, including non-visible tiles under memory pressure. DDpdf adopts these ideas at a smaller scale without copying upstream code.

**Verification:** this container has no `rustc` or `cargo`. The source archive is statically reviewed and its ZIP integrity is checked. On Windows run `cargo fmt --all -- --check`, `cargo check`, `cargo test`, and `cargo build --release`, then follow `M1.5_TEST_CHECKLIST.md`. In particular verify that a cached raster is shown instantly during zoom, the settled render replaces it, cache hits survive returning to prior zoom levels, and color/rotation changes do not show stale previews.

## v0.2.8 — critical PDF worker lifetime fix

- Fixed the idle-loop regression introduced in v0.2.7. A normal 8 ms queue timeout is now represented as `Idle`, not `Disconnected`; the worker returns to checking control messages and remains available for later open/render requests.
- The worker terminates only when both request producers are disconnected (normal app shutdown still uses the explicit `Shutdown` control message).
- Added regression tests for post-idle request delivery and true channel disconnection.
- Replaced the deprecated `AtomicI32::fetch_update` with a compare-exchange loop to keep the declared Rust 1.80.1 MSRV.
- Build/test status: not run in the packaging environment; user must run the Windows verification commands.

Last updated: 2026-11-27

## Current milestone

**M1.6 — Visible Tile Rendering: v0.3.1 source.** High-zoom pages use a low-resolution full-page preview with visible 512×512 high-resolution tiles rendered into bounded buffers. Tile scheduling is viewport-aware and centre-prioritized; tile and preview textures share an estimated 96 MiB cache budget. The single PDFium worker, compact toolbar, existing zoom, Hand Tool, search and document features are retained. This snapshot requires Windows Cargo/build and runtime verification.

## M1.4 — Fast tab reactivation and progressive loading (v0.2.7 source)

- Add a per-tab in-memory page count in addition to page index, scroll offset, normalized continuous-row fraction and measured page geometry. On tab activation, show any retained path-keyed textures immediately while the PDFium worker opens the selected file. Render misses are withheld until `DocumentOpened` for the new generation arrives, avoiding a race where a cache-miss request could be consumed against the previous active PDF and left permanently pending.
- Keep the outgoing tab's most recent location saved on every document-area frame; persist it before switching/closing and at application exit. Continuous mode saves a normalized fraction within the visible row for robust restore after zoom or viewport changes.
- Replace the combined ancillary details task with four bounded tasks: outline, metadata, attachments and signatures. Request each one only when its relevant UI is accessed, and queue at most one per frame. Thumbnail rendering also uses the background queue; the worker checks visible/user work before background work, so full-resolution pages can run before thumbnails, prefetch and detail tasks.
- Send only the first-page fallback dimensions in the `DocumentOpened` event and build the estimated per-page size vector on the UI side, avoiding a second full-size geometry payload crossing the worker event channel.
- Reduce page bitmap oversampling to 1.15× display pixel ratio and cap target width at 2,400 px. This reduces raster pixel count and RGBA/GPU upload traffic while preserving the same PDFium renderer and all existing features.
- Keep one active PDFium document to avoid multiplying PDFium memory per tab. The path-keyed eight-texture / estimated 96 MiB LRU is retained; returning to a tab can reuse cached pages without retaining all PDFium document handles.
- No new dependency was added.

### Verification status for v0.2.8

- Source changes and project packaging are reviewed in this environment, but Cargo/Rust is unavailable here. Run `cargo fmt --all`, `cargo fmt --all -- --check`, `cargo check`, `cargo test` and `cargo build --release` on Windows.
- Run `M1.4_TEST_CHECKLIST.md` for fast tab switching, restore after resize, lazy sidebar data, long-document rendering, cache eviction and feature regressions.

DDpdf is a new Rust reader project inspired by the public, everyday SumatraPDF reader workflow. It is independent code and credits SumatraPDF in `ACKNOWLEDGEMENTS.md`. The former infinite-canvas, snipping-to-canvas, 2.5D page-flip animation, and custom floating/docking workspace remain out of scope.


## M1.3 — Tab restoration and responsive page loading (v0.2.6 source)

- Record the active tab's page and scroll coordinates on every document-area frame, even when the top visible page index does not change. Persist that tab's position before a tab switch, when a tab closes, and when the app exits.
- Persist a normalized continuous-row fraction alongside the raw scroll offset. On restore, reconstruct the Y position from the tab's remembered page row, the current row stride, and the saved fraction. This is more robust if the user changes window size or zoom between visits. Older `settings.json` files remain readable because the new field uses `#[serde(default)]`.
- Retain path-keyed page textures in the bounded LRU across tab switches. Switching PDF still releases the previous PDFium document; returning to a recently visited tab can reuse cached bitmaps without holding multiple document handles in memory. Closing a tab and reloading a file evict that file's textures and links.
- Remove the full scan of up to 2,048 page dimensions from the document-details job. Page sizes are acquired from `PageRendered` as pages are viewed; unvisited pages use the first-page estimate. Auto-Rotate is re-evaluated when actual dimensions arrive and triggers a corrected render when required.
- Split the worker into bounded priority and background channels. Current/visible-page rendering, search, extraction and user-triggered operations are serviced before one-row-ahead prefetch and metadata/outline/attachment/signature details. Open/Close remains on the separate control channel and stale-generation jobs are discarded.
- Avoid copying all per-page geometry vectors for every rendered page; only the current page's dimensions are synchronized into the active tab.
- Keep one PDFium document open, Glow renderer, no additional runtime crate, and the speed-balanced `opt-level = 2` release profile. The 8-texture / 96 MiB estimate remains the only GPU texture cache budget; it is not represented as a total process-RAM cap.
- Added tests for old settings compatibility, tab-position serialization and worker priority selection.

### Verification status for v0.2.6

- Source package and static references have been inspected; Cargo/Rust is unavailable in the packaging environment. Run `cargo fmt --all`, `cargo fmt --all -- --check`, `cargo check`, `cargo test` and `cargo build --release` on Windows.
- Runtime checks must verify tab switching in Continuous and Single/Facing/Book modes, close/reopen, restart/session restore, long PDFs with mixed page sizes, Auto-Rotate, Search, attachments, export and priority behavior while scrolling quickly.

## M1.1 — Reader Interaction & Navigation Polish (source implementation)

- Pinch/Ctrl+wheel zoom is detected from native `Event::Zoom`, modified wheel events and egui's zoom factor. On Windows, a thread-specific `WH_CALLWNDPROC` observer captures the synthetic `MK_CONTROL` flag and signed delta from `WM_MOUSEWHEEL` before Winit 0.29 discards the flag. ScrollArea input remains locked until the raw/smoothed scroll stream is quiet for 15 consecutive frames; both public scroll accumulators are cleared and the exact viewport offset is re-applied on every locked frame. A fresh ScrollArea identity clears stale kinetic velocity. Zoom preserves the same top visible row/page position in Continuous and Single/Facing/Book layouts rather than shifting the view to the viewport centre. The 0.2.3 source also removed the two compiler warnings previously reported by the user (unused search occurrence field and implicit `f32` literal fallback).

- Search clear (`×`) or erasing the query removes the active hit, result list and highlight overlays. It increments the search request ID so a late worker response from the cleared query is ignored. `Esc` clears and closes Search.
- Rectangular text selection can be cleared with its on-selection `×`, `Esc`, by clicking outside its bounds, by navigating away from the selected page, or after the PDFium text extraction response completes.
- Added a Hand Tool toggle in the toolbar and View menu, plus `H`. In Hand Tool mode, left-drag is captured across the entire reader viewport and updates ScrollArea offsets, so the virtualized document pans through page boundaries and gaps rather than translating one painted page. Holding `Space` temporarily uses the same pan path; a quick Space tap continues to navigate pages. Existing right-button page pan remains. ScrollArea built-in drag-to-scroll is disabled to prevent competing drag handlers.
- Reduced horizontal page spacing to 12 points and vertical row spacing to 10 points.
- Added a lower-right viewport-fixed page counter (single page or spread range); removed the small page number that was painted underneath every page. Its screen position is independent of PDF zoom and scroll.
- Manual pan offset is clamped relative to the reader clip rectangle so the page remains reachable for reverse dragging.
- Source implementation only: this M1.1 snapshot has not been built or runtime-tested in this container. Verify on Windows with the exact commands in README.md and test mouse/touchpad interactions against single, facing, book and continuous layouts.

## M1 capabilities now present in source

| Area | Status | Implementation notes |
|---|---|---|
| Native PDF open | Implemented | Multi-select picker, multiple command-line file paths, drag-and-drop multiple PDFs |
| Tabs | Implemented | Tab switching and close; one active PDFium document is loaded at a time |
| Multiple windows | Implemented | Launches another DDpdf process with the current document |
| Recent/session | Implemented | Recent file menu, previous session restore, last page per file |
| Page layouts | Implemented | Single, Facing, Book, Continuous, Manga RTL, Facing step-one |
| Navigation | Implemented | Previous/next, first/last, Go To, page field, Back/Forward history |
| Zoom | Implemented in source; runtime verification pending | Fit Page/Width/Height, fixed steps, manual zoom, pinch/Ctrl-wheel lock until smoothed scroll tail drains, viewport anchoring in Continuous and Single/Facing/Book layouts, right-button+wheel zoom |
| Scroll/pan | Implemented in source; runtime verification pending | Virtualized rows, accelerated wheel input, Alt acceleration, Shift horizontal, right-button drag pan, document-wide Hand Tool/Space drag via ScrollArea offsets |
| Rotate/mirror | Implemented | Display-only rotation and horizontal mirror |
| Thumbnails | Implemented | `show_rows` virtualization and bounded shared texture cache |
| Outline | Implemented | Recursive bookmark extraction retains hierarchy depth; sidebar and Command Palette indent entries |
| Favorites | Implemented | File path + page stored in app settings |
| Search | Implemented | Per-occurrence search, Match Case, Whole Word, glyph-bounds highlights, next/previous, explicit clear and Esc dismissal |
| Hyperlinks | Implemented | Internal destinations and safe HTTP(S)/mailto external URLs |
| Embedded attachments | Partial | Lists document-level attachments and exports one or all files on the PDFium worker; page annotation attachments and open-in-tab are not implemented |
| Signature information | Partial | Shows signing date, reason and signature payload size; cryptographic verification, certificate trust and revocation checks are not implemented |
| Text copy | Partial | Left-drag rectangular selection and PDFium area extraction; Ctrl+A selects current page area; selection has explicit dismissal and auto-clears after extraction |
| Document text export | Implemented | Exports all pages as UTF-8 `.txt` through the worker; no page-range selector yet |
| Properties | Partial | Common metadata, file size, modified time, current page dimensions and displayed page dimensions |
| Save As | Partial | Copies original PDF unchanged; annotation editing is not available yet |
| Print | Partial | Dispatches to Windows shell print verb or `lp`; no built-in print preview/dialog |
| Presentation/fullscreen | Implemented | Basic mode and keyboard shortcuts |
| Command Palette | Implemented | `>` commands, `@` tabs, `#` history, `$` favorites, `%` outline, `&` pages, `=` quick settings and `:` combined results |
| Keyboard | Partial | Common reader shortcuts implemented; not every Sumatra command is mapped |

## Additional M1 changes in this continuation

- Added Save As (copy unchanged), Print dispatch, Reload, New Window and their File-menu/Command Palette entries.
- Added `Ctrl+P`, `Ctrl+S`, `Ctrl+N`/`Ctrl+Shift+N`, `R`, `Ctrl+Q`, `q`, and `Ctrl+F4` workflows.
- Added `Ctrl+T` to open additional document(s), and `Alt+1…9` tab selection.
- Added Fit Height (`Ctrl+4`) and Facing step-one-page mode.
- Added right-button drag-to-pan and page context menu actions.
- Search highlight now displays all matches on a visible page and emphasizes the active match.
- Drag/drop now processes every PDF path in the drop payload, not only the first.
- Document properties now report current-page PDF dimensions and displayed dimensions.
- Implemented per-page auto-rotate for wide landscape pages; hyperlink hit regions now use the same transform as search highlights and text-selection geometry.
- Preserved nested bookmark outline depth in the worker, sidebar and Command Palette.
- Added Command Palette quick-settings (`=`) and combined (`:`) modes, with toggles for page orientation, view behavior and color options.
- Added `Shift+F12` to open the document outline.
- Changed text-area selection to ordinary left-button drag; right-button drag remains pan, matching a conventional reader gesture.
- Added a Files sidebar for document-level PDF attachments, showing file names/sizes and saving one or all attachments through worker requests; attachment filenames are sanitized, and bulk export avoids overwriting duplicate names.
- Added a Signatures sidebar using PDFium signature introspection; it displays available date/reason/payload size and explicitly labels signatures as unverified (no cryptographic or certificate validation).
- Added full-document UTF-8 text extraction to `.txt`, performed on the PDF worker and available from File menu and Command Palette.
- Fixed Manga continuous-view status/navigation to track the lowest logical page index in a reversed spread.
- Updated `PLAN.md`, `README.md`, and `M1_FEATURE_MATRIX.md` to match source behavior and limitations.

## Still missing before M1 can be called complete

- Native print preview/dialog, page range, copies and printer selection.
- Page-range selection for text extraction.
- Accurate Fit Content / trim empty margins.
- More robust mixed-size page layout and exact per-page virtual row heights.
- Expand/collapse controls for nested outline branches.
- Glyph/word/line selection and visual-order extraction for complex layouts.
- PDF layers / optional content group controls.
- Interactive form field editing/filling UI.
- Annotation create/edit/delete/save and undo/redo.
- Signature verification, certificate chain/trust, timestamp trust and revocation checks; current sidebar is metadata-only.
- Page-level file-attachment annotations, opening embedded PDFs in a tab, page labels and deeper document diagnostics.
- Full keyboard caret browsing and link-hint navigation.
- Runtime tests with text-only, image-heavy, scanned, large and malformed PDFs.

## M2 color engine status

- Original, Smart Dark, Warm Paper, Full Invert and Custom bitmap transformations are in source.
- Preserve saturated-color pixels and custom foreground/background colors are in source.
- All transformations are display-only; the PDF is not modified.
- Semantic distinction of text/vector/image objects is not implemented. The current algorithms operate on RGBA page bitmaps and may alter grayscale photographs or scans.

## Windows compiler-diagnostic patch

- Applied the source changes listed in `CHANGELOG.md` for the `rfd 0.15`, `egui 0.29.1`, and `pdfium-render 0.8.37` API/type diagnostics reported by the user.
- The corrected source has not been executed through Cargo in this packaging environment because the Rust toolchain is unavailable here. Treat Windows `cargo check` as the next verification step; this patch is not being represented as build-verified.

## Verification record

- Cargo manifest edited to version `0.2.1` and `ddpdf` executable name retained.
- Source edits are present; Markdown feature matrix records the partial/unimplemented capabilities.
- `cargo fmt`, `cargo check`, `cargo test`, and `cargo build --release` have **not** been run in this container because Rust toolchain binaries are unavailable here.
- Windows runtime behavior has not been tested for this snapshot; the user's next verification step is to run the commands in `README.md` with a PDFium API 7543 DLL.
- Do not describe this snapshot as build-verified until the above commands pass on Windows.

## Next actions

1. Run format, check, test and release build on Windows.
2. Fix compiler diagnostics from that exact source snapshot.
3. Test all reading layouts, touchpad/mouse interactions, search, links and session restore.
4. Implement native form interaction and annotation editing/save.
5. Add PDF layers, page-level attachments, page labels, trim and richer document properties.
6. Move the color pipeline toward page-object-aware recoloring.

## v0.2.5 — M1.2 pointer-anchored zoom and memory-bounded cache

- Mouse-wheel, Ctrl+wheel and Windows Precision Touchpad pinch zoom preserve the document point under the pointer in both horizontal and vertical directions.
- Zoom anchoring accounts for page-centering margins, layout row strides, the fixed spread inset and the reader's optional page-pan translation. The viewport centre is the fallback when the pointer is outside the reader.
- Zoom exits Fit Height as well as Fit Page/Fit Width so a manual gesture always changes the actual page dimensions.
- Page texture caching is bounded by eight textures and an estimated 96 MiB RGBA budget. Cache hits refresh recency; old high-resolution textures are evicted first.
- The release profile stays speed-balanced (`opt-level = 2`, thin LTO, single codegen unit, no debug info and stripped symbols). A size-only optimization level was deliberately avoided because it could reduce PDF rendering responsiveness.

### Verification status for v0.2.5

- Added unit tests for pointer anchoring in Continuous and spread layouts, centering margins, fixed page-pan offsets and invalid geometry.
- Cargo is not installed in the packaging environment. Run `cargo fmt --all`, `cargo fmt --all -- --check`, `cargo check`, `cargo test` and `cargo build --release` on Windows.
- Runtime checks should cover zoom at all four viewport quadrants, near page edges, while the PDF is horizontally scrolled, and while Fit Height is active.
- Measure actual `ddpdf.exe` size, packaged `pdfium.dll` size and peak working-set memory on the target machine before making quantitative claims about app size or RAM use.
