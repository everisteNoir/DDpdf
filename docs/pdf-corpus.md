# PDF test corpus

The roadmap asks for a local, legally redistributable corpus with the source
and licence of every file recorded. DDpdf's corpus is **generated**, not
collected: `examples/make_corpus.rs` writes every file from scratch, using only
the Rust standard library. There is therefore no third-party content, nothing
to attribute, and no binary file in the repository. All output is covered by
the repository's MIT licence and is deterministic.

```powershell
cargo run --release --example make_corpus -- target\corpus
```

| File | Covers |
|---|---|
| `simple-text.pdf` | Plain text pages (Helvetica), search words |
| `math-pages.pdf` | Mathematics-style pages for Smart Margin: wide margins with running header and page number, two columns, coloured graph curves on a grid, a 4 pt superscript at the edge of the content |
| `two-column.pdf` | A two-column article for Split columns: title and abstract across the page, columns, a wide figure across both columns, columns again |
| `page-labels.pdf` | Ten pages with `/PageLabels`: `Cover`, roman front matter, arabic pages, a prefixed appendix |
| `fonts-mixed.pdf` | The 12 Latin standard fonts, Symbol, ZapfDingbats, WinAnsi accents, a `/Differences` encoding, a Type 3 font |
| `fonts-nonembedded.pdf` | Named but not embedded fonts: Arial, Times New Roman, Courier New, Verdana, Calibri, and CJK (Japan1, GB1, CNS1, Korea1) with predefined CMaps |
| `vector-heavy.pdf` | 4 000 stroked curves with dashes, caps and joins; axial and radial shadings, stitching function; tiling and shading patterns; clipping; even-odd fills; 40 000 tiny rectangles |
| `image-heavy.pdf` | A 2480×3508 one-bit scan-like page with an invisible OCR text layer; a 1500×1000 RGB image; indexed 4-bit, CMYK, 16-bit gray, soft-masked, stencil-mask, inverted `/Decode` and inline images |
| `page-geometry.pdf` | A 14 400 × 14 400 pt page, a 20 × 20 pt page, crop box, negative-origin media box, `/Rotate` 90/180/270, `/UserUnit`, a 40 × 14 000 pt page |
| `transparency.pdf` | Constant alpha, all 16 blend modes, a luminosity soft mask, isolated and knockout groups |
| `annotations-forms.pdf` | Link (URI and internal), highlight, text note, square, free text, stamp; AcroForm text field, combo box, check box, radio button, push button |
| `outline-names-attachments.pdf` | A three-level outline with Vietnamese UTF-16 titles, named destinations (name tree and old-style dictionary), a GoTo action, two embedded files, document information, a signature field |
| `encrypted-empty-password.pdf` | RC4 128-bit encryption that opens with the empty user password |
| `encrypted-user-password.pdf` | RC4 128-bit encryption that needs the password `ddpdf` |
| `long-3000-pages.pdf` | 3 000 pages of text (about 10 MB) |
| `bad-*.pdf` | Truncated file, missing xref, wrong `startxref`, garbage in the middle, empty file, header only, not a PDF, wrong stream length, invalid Flate data, self-referencing page tree, catalog without `/Pages` |
| `hostile-*.pdf` | 50 000 nested `q`, 100 000 nested `[`, a form XObject that draws itself, a page of 10⁹ pt, a 1 × 10⁸ pt page, a zero-sized media box, text of size 10⁹, an undefined font |
| `odd-zero-pages.pdf` | A valid document with no pages |

Not covered, because they cannot be produced without an encoder in the
standard library: JPEG, JPEG 2000, JBIG2 and CCITT image filters, embedded
TrueType/CFF subset fonts and AES encryption. Real-world files of those kinds
were exercised locally and are not distributed.
