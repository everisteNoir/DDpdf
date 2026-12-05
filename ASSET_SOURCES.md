# Asset sources

What each non-code asset in the repository is, where it came from, and under what terms. Only facts that can be shown from the repository are written as facts; everything else says **unknown** and waits for the owner.

Status words: ORIGINAL (made for DDpdf), THIRD-PARTY (taken from outside), AI-GENERATED (made with an AI tool, where documented), UNKNOWN (origin cannot be shown from the repository).

## DDpdf dragon logo and icon variants

| File | Use | Status |
| --- | --- | --- |
| `assets/ddpdf-icon.png`, `assets/ddpdf-icon-256.png`, `assets/ddpdf-icon-preview.png`, `assets/ddpdf-logo-transparent.png` | application and window icon, welcome screen | AI-GENERATED (Gemini), per the owner |
| `assets/dragon-head.png`, `assets/dragon-head-256.png` | welcome-screen mark | AI-GENERATED (Gemini), per the owner |
| `assets/ddpdf.ico` | Windows executable and installer icon (16 to 256 px) | made from the logo (not stated; assumed) |
| `assets/ddpdf-logo-variants-preview.jpg` | contact sheet of the variants, review only | made from the logo (not stated; assumed) |
| `assets/icons/ddpdf-{primary,obsidian,ivory,frost,ember,christmas}.png` with `-256` and `-preview` copies | the built-in icon choices in Settings | AI-GENERATED (Gemini), per the owner |

What the repository shows: the files were first committed on 2026-11-27 and 2026-11-28 by the project owner (`847f042`, `c91de92`, `e00bd4e`). The PNG files carry no author or tool metadata (no text, EXIF or XMP chunks), so the origin below rests on the owner's statement, not on anything in the files.

**Owner's statement (recorded 2026-12-05):** the dragon logo was generated for the owner with Google's Gemini, and the owner considers it their own and part of the project. DDpdf's maintainers therefore treat the logo and its colour variants as the project's own artwork, to be distributed with the project under the project's licence.

Limits of this record, so nobody over-reads it: this audit did not read Gemini's terms and cannot say what they allow; the legal status of AI-generated images differs between countries; and the prompts, dates and original outputs are not in the repository. A short private note of the date and prompt used, and a copy of the terms of use in force when the images were made, is the useful evidence to keep. If the owner wants to protect the artwork, one option is to license the code under MIT and keep the DDpdf name and dragon logo out of the licence for modified distributions. That is a choice, not a requirement.

## Fonts

DDpdf adds no font file of its own. Fonts reach the program in two ways, both from crates:

| Font | Where | Licence | Notice |
| --- | --- | --- | --- |
| Ubuntu Light, Hack Regular, Noto Emoji Regular, emoji-icon-font | `epaint_default_fonts` 0.29.1 (egui) | UFL 1.0; MIT + Bitstream Vera; OFL 1.1; MIT | `licenses/` |
| Foxit standard-14 substitutes (`FoxitSans`, `FoxitSerif`, `FoxitFixed`, `FoxitSymbol`, `FoxitDingbats`, with bold and italic) | `hayro-font` 0.5.0 (`embed-fonts`) | BSD-3-Clause, PDFium Authors | `licenses/PDFIUM-FOXIT-FONTS-BSD-3-Clause.txt` |

The program also reads system fonts at run time for file names; those are the user's and are not redistributed.

## Other embedded data

| Data | Where | Licence |
| --- | --- | --- |
| Predefined CMaps | `hayro-cmap` 0.1.1 (`embed-cmaps`) | BSD-3-Clause, Adobe: `licenses/ADOBE-CMAP-RESOURCES-BSD-3-Clause.txt` |
| CMYK and Lab ICC profiles | `hayro-interpret` 0.9.0 | CC0-1.0 |

## Other binary files in the repository

`web/site/ddpdf.wasm` is not committed (it is built by `web/build.ps1` and the Pages workflow). `examples/` and the test corpus generator create their PDFs from code; the private test PDFs in `pdf-test/` are git-ignored and are not part of the repository or of any release.
