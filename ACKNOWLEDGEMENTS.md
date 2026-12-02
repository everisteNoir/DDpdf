# Acknowledgements

## SumatraPDF

DDpdf acknowledges **[SumatraPDF](https://github.com/sumatrapdfreader/sumatrapdf)**, its original author Krzysztof Kowalczyk, and the wider contributor community.

SumatraPDF is the principal product reference for DDpdf's compact document-reader direction and its practical reading workflow. Its public documentation informed the feature roadmap for viewing modes, scrolling, zooming, navigation, thumbnails, search, hyperlinks, tabs, and document handling.

This acknowledgement is not an endorsement by the SumatraPDF project. DDpdf is an independent Rust implementation. The initial DDpdf source drop does not copy or redistribute SumatraPDF source files, icons, logos, or other artwork.

Upstream project and documentation:

- Repository: <https://github.com/sumatrapdfreader/sumatrapdf>
- Documentation: <https://www.sumatrapdfreader.org/docs/SumatraPDF-documentation>
- Scrolling and zooming reference: <https://www.sumatrapdfreader.org/docs/Scrolling-and-zooming>
- Upstream authors and licensing notes: <https://github.com/sumatrapdfreader/sumatrapdf/blob/master/AUTHORS>

The upstream SumatraPDF repository describes its codebase as (A)GPLv3 with some BSD-licensed components and notes additional AGPLv3 implications due to MuPDF. Anyone incorporating upstream code or assets into DDpdf must reassess the relevant licenses and comply with their terms. Merely acknowledging the project does not grant permission to copy its code or artwork.

## Hayro and the Rust ecosystem

DDpdf renders PDF pages with **[Hayro](https://github.com/LaurenzV/hayro)** by Laurenz Stampfl and its rasterizer `vello_cpu` from the Linebender project, both MIT OR Apache-2.0; see `THIRD_PARTY_NOTICES.md`. Earlier versions used Google's PDFium engine through `pdfium-render`. The eframe/egui UI framework is MIT OR Apache-2.0.


## Okular

DDpdf also acknowledges **[Okular](https://github.com/KDE/okular)** as a reference for document-rendering architecture and memory management. Its public developer documentation describes page generators that return page pictures at requested sizes, while its document core tracks cached pixmap memory and can prioritize eviction by distance from the current viewport, including cleanup of non-visible tiles.

DDpdf uses these public design ideas as architectural guidance only: scaled cached previews during zoom, final-size asynchronous rendering, bounded LRU texture memory, and priority for visible pages. No Okular source code, artwork, icons or other project assets are copied into DDpdf. Okular is a KDE project; see its repository for the applicable GPL-2.0-or-later licensing information.

References:

- Repository: <https://github.com/KDE/okular>
- Generator/rendering design: <https://github.com/KDE/okular/blob/master/Mainpage.dox>
- Pixmap cache and memory cleanup: <https://github.com/KDE/okular/blob/master/core/document.cpp>
