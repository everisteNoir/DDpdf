# Third-party notices

This file records the principal third-party components of DDpdf and the notices that travel with them. It is not a complete Software Bill of Materials: the full list of Rust crates and their licence texts is the generated `THIRD_PARTY_LICENSES.html` (`cargo about generate about.hbs --config about.toml`). The audit behind this file is `COPYRIGHT_AUDIT.md`; the origin of the logo and icons is in `ASSET_SOURCES.md`.

## Hayro (PDF engine)

- Project: <https://github.com/LaurenzV/hayro> (crates `hayro`, `hayro-syntax`, `hayro-interpret`, `hayro-font`, `hayro-cmap`, `hayro-jpeg2000`, `hayro-jbig2`, `hayro-ccitt`, `hayro-postscript`) and its rasterizer `vello_cpu` from the Linebender project.
- Version selected: `hayro 0.9.0`, `vello_cpu 0.3.0`.
- License: MIT OR Apache-2.0. The crates' own licence is in the generated `THIRD_PARTY_LICENSES.html`. The `embed-fonts` and `embed-cmaps` features compile data into the executable that has notices of its own, listed in the next section.

## Data compiled into the executable by Hayro

This is data, not Rust code, so the crate licence list does not show it. The notices are kept in `licenses/`.

- **Standard-font substitutes** (`hayro-font`, `embed-fonts`): the 14 standard PDF fonts as Foxit Type 1 files extracted from PDFium. BSD-3-Clause, Copyright 2014 PDFium Authors. Text: `licenses/PDFIUM-FOXIT-FONTS-BSD-3-Clause.txt`.
- **Predefined CMaps** (`hayro-cmap`, `embed-cmaps`): Adobe's CMap resources as a compressed blob. BSD-3-Clause, Copyright 1990-2023 Adobe. Text: `licenses/ADOBE-CMAP-RESOURCES-BSD-3-Clause.txt`.
- **ICC colour profiles** (`hayro-interpret`): a CMYK profile from Compact-ICC-Profiles and a Lab profile generated with LCMS2, both CC0-1.0 according to the crate. CC0 asks for no notice; they are named here for completeness.

## eframe / egui

- Project: <https://github.com/emilk/egui>
- Version selected: `0.29.1`
- License: MIT OR Apache-2.0.

## Fonts bundled by egui

`epaint_default_fonts` 0.29.1 (enabled by the `default_fonts` feature) bundles four fonts under licences other than the crate's own:

| Font | Licence | Notice |
| --- | --- | --- |
| Ubuntu Light | Ubuntu Font Licence 1.0 (Canonical Ltd., Dalton Maag Ltd.) | `licenses/UBUNTU-FONT-LICENCE-1.0.txt` |
| Hack Regular | MIT (Source Foundry Authors) and Bitstream Vera / DejaVu terms | `licenses/EGUI-DEFAULT-FONTS-NOTICES.txt` |
| emoji-icon-font | MIT (John Slegers) | `licenses/EGUI-DEFAULT-FONTS-NOTICES.txt` |
| Noto Emoji Regular | SIL Open Font License 1.1 | `licenses/EGUI-DEFAULT-FONTS-NOTICES.txt` |

The Ubuntu Font Licence requires the fonts and any derivatives to stay under that licence; it does not reach documents made with them. Official text: <https://canonical.com/legal/font-licence>.

## Other Rust dependencies

The manifest also uses `bytemuck`, `directories`, `rfd`, `serde`, `serde_json` and `sysinfo`, and `winres` as a Windows build tool. Their licences and those of all resolved transitive dependencies are in the generated `THIRD_PARTY_LICENSES.html`, which the release workflows regenerate before packaging.

One dependency is under the Mozilla Public License 2.0: `option-ext` 0.2.0 (through `directories`). It is used unmodified, as an ordinary crate; the duty is to keep its licence text with the distribution (it is in `THIRD_PARTY_LICENSES.html`) and to make its source available, which is the published crate at <https://github.com/soc/option-ext>. None of DDpdf's own code is covered by the MPL.

## image

- Project: <https://github.com/image-rs/image>
- Version selected: `0.25.2` (PNG and ICO features only, default features disabled).
- License: MIT OR Apache-2.0.
- Purpose: decode the embedded DDpdf PNG brand assets for the application icon and the welcome-screen mark. Hayro depends on the same crate.

## SumatraPDF and Okular

Both are acknowledged as references in `ACKNOWLEDGEMENTS.md`. No source code or artwork of either is included in this repository.
