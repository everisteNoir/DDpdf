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

## Split columns

**Split columns** (Settings → Reading, View → Split columns, or the `V` key)
turns each two-column page into virtual pages, and treats every one as a page:

- A title, abstract or wide figure across both columns is one full-width page;
  the columns below it are a left and a right page. Pages without two columns
  stay whole.
- The page counter shows the page label with `L` or `R` (`5L`, `5R`); a
  full-width part shows `5`. Go To accepts these labels.
- Continuous scrolls as if the document had one column. Single, Facing and
  Book work on the virtual pages; Facing and Book pair consecutive ones.
- Search, links, text selection and the reading position follow the parts.
- A running header and footer are not part of the parts (Smart Margin keeps
  them in the unsplit views). The part sizes use Smart Margin's Auto analysis
  when Smart Margin is off.
- The reading position saved with a document is the physical page, and the
  thumbnails show whole pages.

## Page labels

When a PDF defines page labels, the page counter, the status bar, Go To and
Properties show them: `i`, `ii`, `iii` for front matter, `Cover`, appendix
pages with a prefix. Go To takes a label or a plain page number.

## Colour profiles

Set in the Appearance menu or the command palette ("Cycle PDF color mode").

- **Smart Dark** — light text on a dark surface; coloured lines and terms go
  where the same lightness of gray goes and keep their hue (a dark blue line
  turns light blue, a pale yellow fill turns dim yellow, red stays red).
  Colour photographs are put back as the PDF draws them: DDpdf reads which
  images a page draws and leaves the colour ones alone (not scanned pages,
  gray images or masks). Warm Paper and Custom do the same. It absorbed the
  former Math Dark and Adaptive Inversion.
- **Warm Paper** — dark text on warm paper; colours kept. (It absorbed the
  former Math Paper.)
- Original, Full Invert and Custom as before.

Settings saved with Math Dark, Adaptive Inversion or Math Paper load as Smart Dark or Warm Paper.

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
