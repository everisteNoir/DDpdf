# Third-party notices

This file records the principal third-party components selected for the DDpdf 0.1.1 source drop. It is not a complete generated Software Bill of Materials; a full dependency/license audit is required before redistributing a packaged application.

## Hayro (default PDF engine)

- Project: <https://github.com/LaurenzV/hayro> (crates `hayro`, `hayro-syntax`, `hayro-interpret`, `hayro-font`, `hayro-cmap`, `hayro-jpeg2000`, `hayro-jbig2`, `hayro-ccitt`, `hayro-postscript`) and its rasterizer `vello_cpu` from the Linebender project.
- Version selected: `hayro 0.9.0`, `vello_cpu 0.3.0`.
- License: MIT OR Apache-2.0. The `embed-fonts` feature compiles standard-font data into the executable (Foxit CFF fonts); `embed-cmaps` embeds the predefined CMaps. Their license terms are covered by the generated `THIRD_PARTY_LICENSES.html`.

## PDFium (optional comparison engine)

This section applies only to builds made with `--features pdfium`; the default build does not use PDFium.

- Project: <https://pdfium.googlesource.com/pdfium/> / <https://github.com/chromium/pdfium>
- License: BSD 3-Clause (see the upstream `LICENSE` file).
- Binary: DDpdf does not include `pdfium.dll` in this source archive. When distributing the DLL, include the required PDFium copyright/license notice and comply with the upstream redistribution terms.

## pdfium-render

- Project: <https://github.com/ajrcarey/pdfium-render>
- Version selected: `0.8.37`
- License: MIT (verify exact crate metadata for the resolved package during dependency audit).

## eframe / egui

- Project: <https://github.com/emilk/egui>
- Version selected: `0.29.1`
- License: MIT OR Apache-2.0.

## Other Rust dependencies

The manifest also uses `directories`, `rfd`, `serde`, and `serde_json`. Their respective licenses and all resolved transitive dependencies must be included in a generated license inventory before a binary release.

## SumatraPDF

SumatraPDF is acknowledged as the product reference in `ACKNOWLEDGEMENTS.md`. No SumatraPDF source code or artwork is included in this repository snapshot.


## image

- Project: <https://github.com/image-rs/image>
- Version selected: `0.25.2` (PNG feature only, default features disabled).
- License: MIT OR Apache-2.0.
- Purpose: decode the two embedded DDpdf PNG brand assets for the application icon and toolbar mark. It is already present in the PDFium rendering dependency graph through `pdfium-render`'s image integration; DDpdf enables only the PNG format directly.

## Ubuntu Font Licence 1.0

Dependency: epaint_default_fonts 0.29.1
Parent dependencies: epaint / egui / eframe

Bundled font:
- Ubuntu Light
- Font symbol: UBUNTU_LIGHT
- Copyright holder: Canonical Ltd.
- Designer: Dalton Maag Ltd.

License:
- Ubuntu Font Licence Version 1.0
- SPDX identifier: Ubuntu-font-1.0
- Upstream crate identifier: LicenseRef-UFL-1.0

The complete license text is provided in:

licenses/UBUNTU-FONT-LICENCE-1.0.txt

Official license:
https://canonical.com/legal/font-licence