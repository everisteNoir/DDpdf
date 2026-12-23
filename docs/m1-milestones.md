# DDpdf M1 — feature matrix and verification checklists

The M1 (essential reader) feature matrix and the Windows verification checklist of each M1 milestone, in one file. The checklists were written for the source snapshots named in each section; run the one for the milestone you are verifying.

## Contents

- [Feature matrix](#ddpdf-m11--essential-pdf-reader-feature-matrix)
- Checklists: M1.1, M1.3, M1.4, M1.5, M1.6 (below, in order)


---

## DDpdf M1.1 — Essential PDF Reader Feature Matrix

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
| Print | Done | Own dialog with a preview of each sheet, paper, page list, copies, two-sided, pages per sheet, scale, colour and orientation; pictures through `System.Drawing` on Windows, `lp` elsewhere |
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

### Known implementation caveats

1. DDpdf uses `pdfium-render 0.8.37` and requires a matching 64-bit PDFium API 7543 DLL at runtime.
2. Tabs are presented in the UI, but the worker keeps one active PDFium document open. Switching tabs reloads that tab's PDFium document rather than keeping all documents resident. Per-document page state and a small path-keyed texture cache are retained to make returning to a recent tab faster without increasing the number of open PDFium documents.
3. Print has no booklet layout, custom margins or driver settings (tray, quality).
4. `Fit Content` is not content-bound trimming yet.
5. Page dimensions are resolved lazily as pages are rendered. Unvisited pages initially use the first-page dimensions for virtual-scroll estimates; newly rendered pages update geometry and may be re-rendered for Auto-Rotate.
6. Rectangular selection extracts text within a region; complex multi-column layouts may return text in PDF object order rather than visual reading order.
7. The color engine remains bitmap heuristic; M2 will work toward semantic PDF-object recoloring.
8. Attachment support currently covers document-level embedded files only. PDFium does not currently support embedded file attachment annotations, so page-level paperclip attachments are not enumerated or opened.
9. Auto-rotate wide pages is display-only. It does not alter the source PDF page rotation metadata.


### M1.2 additions (source implementation; requires Windows runtime verification)

- Zoom is anchored to the current pointer position in both axes, including centered-page offsets and fixed spread/page-pan origins.
- Page textures use an eight-entry LRU cache with an estimated 96 MiB RGBA budget.
- Release profile remains speed-oriented with `opt-level = 2`, thin LTO, one codegen unit and stripped symbols.


### M1.3 additions (source implementation; requires Windows runtime verification)

- Per-tab reading position now records the current page and scroll offset every reader frame; the saved state includes a normalized within-row fraction for Continuous mode and remains backward-compatible with older settings files.
- The path-keyed eight-texture / 96 MiB estimated RGBA LRU survives tab changes; closing or reloading a file evicts its cached textures and link regions.
- Visible render/search/extraction requests use a priority queue; next-row prefetch and ancillary document details use a separate bounded background queue.
- Full 2,048-page dimension probing was removed from the details task. Per-page dimensions are learned during rendering; Auto-Rotate reissues the page render after actual orientation is known.

### M1.4 additions (source implementation; requires Windows runtime verification)

- Each in-memory tab now retains its page count and per-page measured geometry. Re-activating a tab can immediately show retained path-keyed textures and restore its saved scroll anchor while the one active PDFium document is reopened. Cache-miss render jobs are gated until the correct document reports opened, avoiding stale-generation jobs being lost during fast tab switches.
- Outline, document metadata, embedded-file listing and signature metadata are split into separate bounded background jobs. They are requested when the relevant sidebar/properties UI is opened, and one task is queued per app frame so visible renders can preempt between tasks.
- Raster oversampling is 1.15× display pixel ratio with a 2,400 px target-width ceiling to reduce page raster and upload work; features and page content are not removed.
- The one-PDFium-document model, Glow renderer, 8-texture / estimated 96 MiB LRU and speed-balanced release profile are retained.


### M1.5 rendering additions

| Capability | Status | Notes |
|---|---|---|
| Multi-resolution zoom preview | Implemented in source; runtime verification pending | Scales the closest cached raster immediately while zoom changes, then asynchronously renders the settled resolution after 140 ms. Exact cached zoom variants are reused. Cache matching is strict across document/page/color/rotation/mirror; total texture cache remains limited to 8 entries / estimated 96 MiB. |
| Dragon-head application branding | Implemented in source; runtime verification pending | Embedded transparent black dragon mark in the welcome screen and native window/taskbar icon. No logo is placed beside File in the toolbar, preserving document/tab-name width; PNG-only image decoding. |


### M1.6 tile-rendering additions (source implementation; requires Windows runtime verification)

| Capability | Status | Notes |
|---|---|---|
| Low-resolution page fallback | Implemented in source; runtime verification pending | At high zoom, a 960 px full-page raster remains visible under the high-resolution tile layer. |
| Viewport-only high-resolution rendering | Implemented in source; runtime verification pending | Only 512×512 tile cells intersecting the viewport are submitted to PDFium; the worker allocates a tile-sized bitmap and applies a complete-page matrix plus a tile-sized clipping rectangle to render the crop. |
| Visible tile scheduling | Implemented in source; runtime verification pending | Tile cells nearest the visible region centre are requested first; at most 16 requests are in flight and at most 64 candidates are generated per page/frame. |
| Tile texture cache | Implemented in source; runtime verification pending | 48-entry tile LRU shares the estimated 96 MiB RGBA budget with the page-preview cache; tiles are evicted before previews under combined memory pressure. |
| Toolbar logo placement | Implemented in source | Dragon image is absent beside File to preserve document/tab width; welcome-screen and native window/taskbar branding remain. |

---

## DDpdf M1.1 — Windows Verification Checklist

This checklist is for the 0.2.4 M1.1 source snapshot. The previous M1 0.2.1 source was built by the project owner; the 0.2.4 Windows Precision Touchpad hook, pinch/scroll lock and document-wide Hand Tool changes need a fresh Windows build and runtime verification.

### Build

Run from the extracted project directory in PowerShell:

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check
cargo test
cargo build --release
```

The executable should be `target\release\ddpdf.exe`. A matching 64-bit PDFium API 7543 DLL is still required to run the application.

### Search and selection

- [ ] Search for a word with several matches; confirm all result highlights are shown.
- [ ] Click the search bar's `×`; confirm the query, result count, active match and all highlights disappear.
- [ ] Erase the complete query with Backspace; confirm highlights disappear too.
- [ ] Start a search and clear it while it is still running; confirm a late result does not restore old highlights.
- [ ] Press `Esc` in the search bar; confirm results clear and the search bar closes.
- [ ] Drag a rectangular area on a page; confirm text is copied when extractable and the blue selection disappears after extraction.
- [ ] Use the selection's small `×`, press `Esc`, and click outside the selected rectangle; each should dismiss the selection.
- [ ] Use `Ctrl+A` and confirm the full-page selection can also be dismissed.

### Hand Tool and navigation

- [ ] Toggle `✋ Hand` on the toolbar and use `H`; confirm both enable/disable the tool.
- [ ] In Hand Tool mode, left-drag horizontally and vertically; confirm the document follows the pointer and cursor changes from open hand to grabbing hand.
- [ ] In Continuous mode, begin dragging on one page, cross the gap into another page, and continue dragging; confirm the pan remains continuous and the virtualized rows follow the hand.
- [ ] Begin dragging in the blank gap between pages; confirm Hand Tool still pans the document. Continue the same drag over the next page without releasing the mouse.
- [ ] Confirm Hand Tool does not make the ScrollArea perform a second, competing drag-scroll movement.
- [ ] Confirm ordinary clicks on PDF hyperlinks still open their targets when Hand Tool is enabled.
- [ ] Turn Hand Tool off, hold `Space` and left-drag; confirm temporary panning works.
- [ ] Tap `Space` without dragging; confirm next-page navigation still works. `Shift+Space` should go to the previous page.
- [ ] Confirm right-button drag still pans and wheel/touchpad scrolling still works.
- [ ] Confirm hyperlinks remain clickable when Hand Tool is enabled.

### Pinch zoom and scroll isolation

- [ ] With the pointer over a PDF page, pinch out; confirm the page zooms in without the document moving to another page.
- [ ] Pinch in; confirm the page zooms out without a vertical or horizontal scroll jump.
- [ ] Repeat while the Search field still has keyboard focus; zoom must still work and must not scroll the document.
- [ ] Repeat in Continuous, Single, Facing and Book layouts. Confirm zoom keeps the top visible page row in place instead of jumping to the page at the viewport centre.
- [ ] Pinch repeatedly with short pauses; confirm residual scroll smoothing never carries the document to another page after the pinch has ended.
- [ ] After pinch, immediately use ordinary two-finger scrolling; confirm normal scrolling resumes after the zoom gesture's residual input has drained.
- [ ] Confirm ordinary two-finger scrolling still scrolls normally when no pinch zoom is occurring.
- [ ] Confirm Ctrl+wheel and right-button+wheel zoom without also scrolling the document.

### Layout and page indicator

- [ ] Confirm adjacent pages have reduced, consistent gaps in Continuous, Facing and Book layouts.
- [ ] Zoom to 50%, 100%, 200% and 400%; confirm the page counter remains in the lower-right of the reader viewport.
- [ ] Scroll through a long document; confirm the counter updates with the visible page/spread and does not move with the PDF content.
- [ ] Confirm the counter does not cover the central reading area or overlap the bottom status bar.

### Regression checks

- [ ] Open multiple PDFs in tabs, switch tabs, and verify tool state does not break page navigation.
- [ ] Verify Single, Facing, Book, Manga and Continuous layouts.
- [ ] Verify Auto-Rotate Wide Pages, search highlights and hyperlinks still align with the rendered page.


### Windows Precision Touchpad regression

- Pinch out over a PDF page: zoom increases while the current reading position remains anchored; no page scrolling occurs.
- Pinch in over a PDF page: zoom decreases while the current reading position remains anchored; no page scrolling occurs.
- Repeat pinch while Search or another text field is focused.
- Repeat pinch in Continuous, Single, Facing and Book layouts.
- Confirm ordinary one-finger mouse-wheel scrolling still scrolls pages.
- Confirm physical Ctrl+mouse-wheel still zooms and does not double-apply the native hook delta.
- Drag with Hand Tool from one page across the inter-page gap onto another page; the full document viewport should pan continuously.
- Drag near the viewport edges and verify release/capture does not leave the hand stuck in the Grabbing state.

### M1.2 pointer zoom and memory budget

- [ ] Zoom with the cursor near the upper-left, upper-right, lower-left and lower-right of a page; the PDF point under the cursor should remain stationary.
- [ ] Repeat in Continuous, Single, Facing and Book layouts.
- [ ] Repeat while pages are horizontally scrolled and after using right-button page pan.
- [ ] Verify Ctrl+wheel and Precision Touchpad pinch use the same pointer anchor and do not scroll the document.
- [ ] Enable Fit Height, then zoom; manual zoom should leave Fit Height and change the page size.
- [ ] Open and scroll a long PDF at high zoom; confirm textures are evicted under the 96 MiB estimated cache budget and pages re-render correctly when revisited.
- [ ] Record `ddpdf.exe` size, packaged `pdfium.dll` size and peak working-set memory on the test machine.

---

## DDpdf M1.3 — Tab restoration and responsive loading test checklist

Run from the extracted project folder on Windows:

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check
cargo test
cargo build --release
```

A matching 64-bit PDFium API 7543 DLL is required at runtime.

### Per-tab reading position

- [ ] Open PDF A and switch to Continuous mode.
- [ ] Scroll several pages down, including a partial-page position near the middle of a row.
- [ ] Open PDF B, navigate to a different page, then return to PDF A.
- [ ] Confirm PDF A returns to the same page and approximately the same within-row position.
- [ ] Repeat in Single, Facing and Book layouts; confirm page index and spread scroll position are retained.
- [ ] Resize the window and change zoom before switching back; Continuous mode should restore the same page-relative position rather than an unrelated absolute offset.
- [ ] Close a tab, reopen that same PDF from Recent, and verify its page state is restored.
- [ ] Exit DDpdf with multiple tabs open, relaunch, and verify the active session file and each document's last page/position are restored.
- [ ] Test an older `settings.json` page-state entry that has `path` and `page_index` but no scroll fields; it must load with safe defaults.

### Loading and rendering responsiveness

- [ ] Open a long PDF (500+ pages). Confirm the first visible page starts rendering without waiting for a full-document page-size scan.
- [ ] Navigate quickly through several pages while the next-row prefetch is running; visible pages should be processed before background prefetch.
- [ ] Switch to PDF B while PDF A has queued prefetch work; stale A requests must not delay B's visible page requests beyond the render already in progress.
- [ ] Return to PDF A while its page textures remain in the bounded LRU; recently viewed pages should appear without an unnecessary rerender when the cache entry still fits.
- [ ] Scroll to a page with a different aspect ratio; its actual dimensions should update when rendered.
- [ ] With Auto-Rotate enabled, visit an unmeasured landscape page; verify the page is corrected after its real dimensions arrive and its links/search/selection geometry stays aligned.

### Feature regression checks

- [ ] Search, Match Case, Whole Word, clear search and next/previous matches.
- [ ] Area selection, text copy and Escape dismissal.
- [ ] Hand Tool and Space+drag across page gaps and multiple virtualized rows.
- [ ] Native touchpad pinch in/out remains zoom-only; two-finger scroll remains scroll-only.
- [ ] Bookmarks, internal/external links, attachments, signature metadata and text export still work.
- [ ] Original, Smart Dark, Warm Paper, Full Invert and Custom color modes still work.

### Lightweight behavior measurements

Record the release executable and runtime memory on the target PC:

```powershell
(Get-Item .\target\release\ddpdf.exe).Length
Get-Process ddpdf | Select-Object ProcessName, WorkingSet64, PrivateMemorySize64
```

Measure at idle, with one long PDF open, with two tabs after switching back and forth, while scrolling continuously, and at high zoom. The 96 MiB RGBA cache budget is not a hard cap on total process memory; PDFium and the graphics driver allocate memory outside it.

---

## DDpdf M1.4 — Fast Tab Reactivation & Progressive Loading Test Checklist

Run from the extracted project folder on Windows:

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check
cargo test
cargo build --release
```

A matching 64-bit PDFium API 7543 DLL is required at runtime.

### Tab switching and reading-position restore

- [ ] Open PDF A, navigate to a non-first page and scroll to a partial-page position in Continuous mode.
- [ ] Open PDF B, navigate elsewhere, then switch back to A. Confirm the same page and approximately the same within-row position are restored.
- [ ] If A's page texture is still in the LRU, confirm it paints immediately while PDFium reopens A; then scroll to a page not in cache and confirm it renders after the document-open event.
- [ ] Repeat for Single, Facing and Book layouts.
- [ ] Resize the window or change zoom before switching back; Continuous should restore the same page-relative anchor.
- [ ] Close one tab and reopen it from Recent; confirm its saved location remains available.
- [ ] Exit with multiple tabs and relaunch; confirm the session's active file and saved page/scroll position are restored.
- [ ] Rapidly switch A → B → A while pages are still rendering. Confirm no page stays on a placeholder because of a request sent to the previous PDFium generation.

### Progressive details loading

- [ ] Open a large PDF and begin reading immediately; page rendering should not wait for outline/metadata/attachment/signature scans.
- [ ] Open Outline; bookmarks should load.
- [ ] Open Document Properties; metadata should load.
- [ ] Open Files/Attachments; embedded-file listing should load and exports should still work.
- [ ] Open Signatures; signature metadata should load.
- [ ] While any details panel is loading, navigate quickly; visible render requests should run before remaining background jobs.
- [ ] Leave the Thumbnails sidebar open while opening a large PDF; confirm thumbnail rendering does not delay the full-resolution page in the main viewport.

### Render speed and memory

- [ ] Compare first-page time and next-page response on the same large PDF against v0.2.5 using the same machine and PDFium DLL.
- [ ] Scroll quickly through a 500+ page document; pages in view should be requested before speculative prefetch.
- [ ] Switch among several PDFs and confirm the 8-entry / estimated 96 MiB texture LRU evicts older pages instead of growing without bound.
- [ ] Revisit cached pages and confirm they do not need a fresh PDFium render while their texture remains in cache.
- [ ] Inspect fine text at 100%, 200% and 400% zoom after the 1.15× raster sampling change; confirm readability remains acceptable.
- [ ] Measure process Working Set and Private Memory while idle, with one long PDF, with two open tabs and while scrolling at high zoom.

```powershell
(Get-Item .\target\release\ddpdf.exe).Length
Get-Process ddpdf | Select-Object ProcessName, WorkingSet64, PrivateMemorySize64
```

### Feature regression

- [ ] Search, Match Case, Whole Word, clear search and next/previous matches.
- [ ] Area selection and text copy.
- [ ] Hand Tool and Space+drag across page gaps and virtualized rows.
- [ ] Pinch in/out remains zoom-only; two-finger scroll remains scroll-only.
- [ ] Hyperlinks, favorites, color modes, text export, Save As, printing and presentation/fullscreen.

### Worker lifetime regression (v0.2.8)

- [ ] Open a PDF and wait idle for at least 30 seconds; the worker must remain available.
- [ ] After the idle wait, scroll to an uncached page; it must render without restarting the app.
- [ ] Open a second PDF after the first document has finished rendering; it must open normally.
- [ ] Switch back to the first PDF after another idle interval; it must reopen and render.
- [ ] Close the final tab and exit the application; the worker must shut down cleanly.
- [ ] Confirm that no `PDF worker is unavailable: sending on a closed channel` message appears during normal use.

---

## DDpdf v0.2.9 — M1.5 test checklist

Run from the project root on Windows:

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check
cargo test
cargo build --release
```

### Multi-resolution zoom cache

- [ ] Open a PDF at the default zoom and wait for the visible page to render.
- [ ] Zoom in one or more steps. The previous bitmap should scale immediately; there should not be a blank/reloading page while the gesture is active.
- [ ] Stop zooming. After roughly 140 ms, the final-resolution render should replace the scaled preview without moving the page or losing pointer anchoring.
- [ ] Zoom back to a resolution already visited. It should be displayed from the exact cached texture without waiting for PDFium.
- [ ] Repeat using Precision Touchpad pinch, Ctrl+wheel, toolbar +/−, and zoom presets.
- [ ] Confirm zooming does not move/scroll the document independently of the pointer anchor.

### Cache isolation and memory

- [ ] Open two PDFs with visually different pages; verify no cached image leaks between documents.
- [ ] Switch Original / Smart Dark / Warm Paper; ensure an old color-mode texture is never used as a preview.
- [ ] Rotate and mirror pages; ensure old orientation textures are not shown as previews.
- [ ] Zoom across several pages and tabs; verify the cache remains bounded to eight texture entries and its estimated RGBA budget remains 96 MiB (a single current texture may exceed the estimate by design).
- [ ] Scroll quickly while zooming; confirm background prefetch does not compete with the final visible-page render.
- [ ] Revisit cached pages after zoom and verify rendering is not unnecessarily repeated.

### Branding

- [ ] Verify the toolbar has no dragon image beside File and document/tab names retain their width. Verify the dragon remains on the empty-document screen and as the native window/taskbar icon.
- [ ] Verify the native window/taskbar icon is the matching dragon emblem.
- [ ] Confirm the app starts when its embedded PNG assets are present in the executable (no external logo files should be required).

### Regression coverage

- [ ] Tab switching and per-document reading-position restore.
- [ ] Search highlights, area selection and text copy.
- [ ] Hand Tool/Space pan across page boundaries.
- [ ] Hyperlinks, outline, metadata, attachment export and signature information.
- [ ] Pinch zoom does not become document scrolling.

---

## DDpdf v0.3.2 — M1.6 tile-rendering test checklist

Run from the project root on Windows:

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check
cargo test
cargo build --release
```

### Toolbar and dragon placement

- [ ] Confirm there is no dragon image beside File or before the document tabs/name area.
- [ ] Confirm document/tab names have the recovered horizontal space.
- [ ] Confirm the empty-document welcome screen still displays the dragon mark.
- [ ] Confirm the native window/taskbar icon still uses the dragon emblem.

### Normal zoom and high-zoom transition

- [ ] At normal zoom / target width <= 1,600 px, confirm the existing full-page renderer behaves as before.
- [ ] Zoom above 1,600 px target width (test approximately 200%, 400%, 600% and 800%).
- [ ] Confirm a low-resolution full-page preview appears first and remains visible under unfinished detail regions.
- [ ] Confirm only tiles intersecting the visible viewport are rendered at high resolution.
- [ ] Confirm the region around the centre of the visible page sharpens before visible edge tiles.
- [ ] Scroll or pan to another area; newly visible tiles should be requested and sharpen without rendering the full page at high resolution.
- [ ] Scroll back to an already visited region; retained tile textures should be reused when still cached.
- [ ] Confirm no large blank/white holes appear while tiles are still loading.
- [ ] Confirm tile seams are not visible at 100% display scaling; check boundaries at x/y multiples of 512 output pixels.
- [ ] Compare tile crops against the same page at 0°, 90°, 180° and 270° to confirm transform/clipping alignment.
- [ ] Test a PDF containing AcroForm/XFA widgets. DDpdf should detect widget-bearing pages and deliberately skip high-resolution tile overlays for those pages; the low-resolution full-page preview remains visible so fields are not hidden by opaque tile bitmaps. Confirm no error toast appears and ordinary non-form pages still receive tiles.

### Geometry and visual variants

- [ ] Test portrait, landscape, unusually tall and unusually wide PDFs.
- [ ] Test rotation 90°, 180° and 270°.
- [ ] Test Mirror on and off, including mirror + rotation together.
- [ ] Test Original, Smart Dark, Warm Paper, Full Invert and Custom color modes.
- [ ] Confirm search highlights, text-area selection, page links and page indicator remain aligned over preview and tile layers.
- [ ] Confirm switching color/rotation/mirror never reuses tiles from an old render variant.

### Scheduling and memory

- [ ] Scroll quickly through a long PDF at high zoom. Confirm off-screen tiles are not queued as high-resolution work.
- [ ] Confirm no more than 16 tile requests are pending at once.
- [ ] Confirm the tile cache never exceeds 48 entries and the combined estimated RGBA cache remains around the 96 MiB budget (except a single retained preview when necessary).
- [ ] Open multiple PDFs, visit high-zoom regions, switch tabs and return. Confirm document paths isolate tile caches.
- [ ] Close a tab and verify its tile textures and pending-key records are discarded.
- [ ] Confirm ordinary zoom, fit modes, pinch, Ctrl+wheel, Hand Tool, Space+drag, page navigation, search, outline, attachments and text export still work.

### Report actual behavior

Record app version, Windows version, display scaling, PDF type/page size, zoom level, time until the first preview appears, time until visible tiles sharpen, `ddpdf.exe` working set, and packaged `pdfium.dll` size. Do not infer total process RAM from the texture-cache estimate.


### v0.3.2 rotated-tile regression checks

- Run `cargo test tile_matrix_preserves_raster_bounds_for_all_quarter_turns -- --nocapture`.
- Open PDFs with intrinsic rotations 0°, 90°, 180° and 270°; inspect visible tiles at 400%, 600% and 800%.
- Repeat with display mirror enabled; check tile boundaries have no gaps, overlap, translation or swapped axes.
- Scroll across tile boundaries and verify tiles remain aligned with the low-resolution preview and search/link overlays.
