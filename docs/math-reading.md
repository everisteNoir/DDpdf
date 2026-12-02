# Reading mathematics in DDpdf

DDpdf is a light PDF reader tuned for reading mathematics. Everything below
changes what is shown on screen; the PDF is never modified. There is no OCR, no
formula recognition and no separate "math view": these options work inside the
ordinary Single, Continuous, Facing and Book views.

Most of them are in **Settings → Reading** (also **View → Margins**).

## Smart Margin

Trims the blank margins of each page so the text fills the window.

| Mode | What it does |
|---|---|
| Off | Shows the whole page. |
| Auto | Trims margins, keeping 2 % of the content width as padding. |
| Tight | Like Auto with less padding. |
| Manual | Trims the margins you set with the sliders. |

- A running header and the page number are kept (option), and Facing and Book
  views keep the gutter side of each page.
- One margin box is shared by the whole document so the page size does not jump
  from page to page; a page with wider content grows its own box.
- "Fit width to the content" off trims only the top and bottom.
- "Preview the crop" shows the whole page with the crop outlined.
- Search highlights, links and text selection stay aligned on cropped pages.
- Pages around the reading position are analysed first (40 pages on each side);
  the result of each document is remembered between sessions in the
  configuration folder (`margins/`), keyed by the file's path, size and
  modification time, so a book you return to is cropped at once.

## Two-column pages

**Two-column pages** (Settings → Reading, or the `V` key and the command
palette) shows the left or the right column, filling the width.

- With a column in focus, Page Down and the arrow keys read column by column:
  left column, right column, then the left column of the next page (and back).
- A title or abstract across both columns is left out of a single column's view.
- A page with a figure or equation across both columns keeps showing the whole
  page, so nothing is cut.
- The keys step through columns in the Single and Continuous views; in Facing and Book they turn pages as usual.

## Colour profiles

Set in the Appearance menu or the command palette ("Cycle PDF color mode").

- **Math Dark** — light text on a dark surface; dark graph lines and coloured
  terms are lifted until they read, bright fills are dimmed.
- **Math Paper** — dark text on warm paper; colours kept.
- **Adaptive Inversion** — flips lightness only, so red stays red.
- Original, Smart Dark, Warm Paper, Full Invert and Custom as before.

## Per-document settings

"Keep appearance and margins for this document" (Settings → Reading) gives the
open document its own colour profile, Smart Margin mode and manual margins,
zoom and fit mode. Other documents keep the global ones.

## Speed and quality

- Mouse wheel and touchpad speed: Settings → Reading → Scrolling (0.5× to 4×).
- High-quality zoom, fine-stroke preservation and prefetch can be switched off
  in Settings → Reading → Rendering quality.

## Checking and tuning

```text
ddpdf --bench file.pdf --margins [--width 900]
```

prints, for every page, the content box that Smart Margin found and how many
pixels of ink lie outside it (`ink_outside_px`; `margins_leaking_pages` counts
the pages with any). `examples/make_corpus.rs` writes a mathematics test PDF
(`math-pages.pdf`) that CI checks this way, and `examples/math-corpus/` holds
LaTeX sources for calculus, linear algebra, geometry, graphs, two-column and
book layouts (`scripts/build-math-corpus.ps1` builds them).
