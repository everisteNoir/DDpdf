# Mathematics test documents

LaTeX sources written for DDpdf's own tests (MIT licensed, like the rest of
the repository). The PDFs are **not** committed; build them with MiKTeX or
TeX Live:

```powershell
pwsh scripts\build-math-corpus.ps1      # writes target\math-corpus\*.pdf
```

| Source | What it exercises |
|---|---|
| `calculus.tex` | Limits, derivatives, integrals, series; display math with fractions, radicals, large operators and limits |
| `linear-algebra.tex` | Matrices, determinants, vectors, `align` blocks |
| `geometry.tex` | TikZ-free figures drawn with `picture`, markers close to the edges |
| `graphs.tex` | Coloured function graphs with a fine grid (PGF plots without extra packages) |
| `twocolumn-paper.tex` | A two-column paper in small type with footnotes |
| `facing-book.tex` | `twoside` book with wide inner margins, running headers and page numbers |
| `margins-notes.tex` | Margin notes, a wide table and a figure that runs into the margin |
