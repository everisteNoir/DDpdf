# DDpdf copyright and licence audit

Audit of the repository at `e10fa6a` (version 1.3.0, tag `v1.3.0`). An evidence-based review of an open-source project, not a legal opinion. Facts shown by the repository are stated as facts; what cannot be shown is listed under *Unresolved questions*.

Method: the committed files, `Cargo.toml`/`Cargo.lock`, `cargo metadata --locked`, `cargo tree --locked` for the Windows, Linux and macOS targets, `cargo about` (0.9.3, the version the release workflows use), the licence files of the crates that ship data, the packaging scripts and workflows, the git history, and a search of the source for copyright markers and for the names of other readers. Previous reports were not relied on.

## 1. Executive summary

- DDpdf can stay MIT. No dependency in the shipped graph is GPL, LGPL or AGPL, and nothing found requires DDpdf's own code to be under another licence.
- The audit found three gaps in the *notices* shipped with the program, all fixed in this change: the BSD-3-Clause notices of the PDFium/Foxit standard fonts and of Adobe's CMap resources (both compiled into the executable by Hayro) were not in the desktop distribution, and the MIT/Bitstream Vera and OFL notices of three egui fonts were not in the generated report.
- The origin of the dragon logo and the icon variants cannot be established from the repository. This needs the owner's answer (see `ASSET_SOURCES.md`).
- No sign of copied third-party source code was found. Two small ideas from SumatraPDF are used and are described in section 5.
- The published `v1.3.0` packages were built before these fixes, so they lack the new files in `licenses/`. The next release will carry them.

Final status: **MINOR ISSUES REMAIN** (section 11).

## 2. Main MIT licence assessment

- `LICENSE` is the standard MIT text, "Copyright (c) 2026 DarkDragon / DDpdf contributors". `Cargo.toml` says `license = "MIT"`; the README badge and licence section say MIT. No file declares another licence for DDpdf's own code. MIT applies correctly.
- The publisher name differs between files: `LICENSE` "DarkDragon / DDpdf contributors", the installer script "DDpdf Project", the Windows resource `CompanyName` "EveristeNoir". These are not legal conflicts, but the owner should choose the names to use (section 9). Not changed.
- Versions: `Cargo.toml`, `Cargo.lock`, `DDpdf-Setup.iss`, the CHANGELOG heading, README and PLAN all say 1.3.0. The generated licence report named the package as `ddpdf 0.3.4` and `THIRD_PARTY_NOTICES.md` still spoke of a "0.1.1 source drop"; both fixed.
- DDpdf's own source files carry no per-file licence header. That is normal for an MIT project whose `LICENSE` covers the repository; it is stated here so it is a choice, not an oversight.
- Own code, generated files and bundled data are separate: own code is under `src/`, `examples/`, `web/`, `scripts/`; generated files are `THIRD_PARTY_LICENSES.html` and the web report; bundled data comes from crates (section 4) and the `assets/` folder (section 6).

## 3. Dependency licence inventory

Run: `cargo metadata --locked` lists 448 packages for all platforms and features. The dependencies of the three release targets (`cargo tree --locked -e normal,build`) are 233 (Windows), 347 (Linux) and 232 (macOS) lines of crate and version. `cargo about generate about.hbs --config about.toml` succeeds and the committed report matches the current graph (same 387 entries; only the `ddpdf` version line was stale, now regenerated).

Licences in the shipped graph, with the exception noted:

| Licence | Crates (examples) | Duty |
| --- | --- | --- |
| MIT, Apache-2.0, MIT OR Apache-2.0 (the large majority) | egui, hayro, vello_cpu, serde, image | keep copyright and licence text (the report does) |
| Unicode-3.0 | `icu_*` and related | keep the notice (in the report) |
| BSD-3-Clause, BSD-2-Clause (often dual) | `brotli`, `alloc-stdlib`, `moxcms`, `pic-scale`, `pxfm`, `zerocopy` | reproduce the notice in binary form (in the report) |
| ISC | `libloading` | notice (in the report) |
| BSL-1.0 | `clipboard-win`, `error-code` (Windows) | none for binaries |
| 0BSD, Zlib, Unlicense | `adler2`, `memchr`, `byteorder-lite` | none or minimal (all dual with MIT) |
| **MPL-2.0** | `option-ext` 0.2.0 (via `directories`) | see below |
| Composite: MIT OR Apache-2.0, AND OFL-1.1, AND Ubuntu Font Licence | `epaint_default_fonts` 0.29.1 | see section 4 |

Special attention:

- **MPL-2.0 (`option-ext`).** MPL is a file-level copyleft. The crate is used unmodified and linked as an ordinary dependency. The duties are to provide its licence text (done, in the report) and to make the source of that crate available (it is the published crate at the repository named in its manifest). DDpdf's own files are not affected by the MPL. Nothing to change.
- **LGPL.** `r-efi` 5.3.0 and 6.0.0 are `MIT OR Apache-2.0 OR LGPL-2.1-or-later`; the LGPL is one option of three, so MIT or Apache is taken. They are UEFI-target crates and are not in the Windows, Linux or macOS trees.
- **CC0.** `hexf-parse` (CC0-1.0) is not in the three release trees either.
- **No GPL, AGPL or "NONE" licences** appear in the metadata of any package.
- Development-only and build-only: `winres` (Windows build script) is a build tool, not part of the executable. Test code uses no extra crates beyond the dependencies above.
- `about.toml` accepts exactly the licences above plus OFL-1.1 and Ubuntu-font-1.0; it would fail the report if a new licence appeared.

## 4. PDF engine and native components

- **Engine:** Hayro 0.9.0 and its sibling crates, with `vello_cpu` 0.3.0 as rasterizer, all MIT OR Apache-2.0, pure Rust. PDFium was removed (the repository no longer builds or ships it). The committed tree has no `.dll`, `.so`, `.dylib`, `.exe` or other precompiled binary, and the packaging scripts copy only `ddpdf.exe` and documents. Nothing is downloaded at run time.
- **Data compiled into the executable by Hayro's default features (`embed-fonts`, `embed-cmaps`, plus the ICC profiles).** A crate's licence does not cover this data, which has its own terms:
  - 14 Foxit standard-font substitutes extracted from PDFium: BSD-3-Clause, Copyright 2014 PDFium Authors. The notice was in the web edition but not in the desktop distribution. **Fixed:** `licenses/PDFIUM-FOXIT-FONTS-BSD-3-Clause.txt`.
  - Adobe CMap resources: BSD-3-Clause, Copyright 1990-2023 Adobe. Not in any notice. **Fixed:** `licenses/ADOBE-CMAP-RESOURCES-BSD-3-Clause.txt`, and added to the web edition's `NOTICES.txt` (the web build uses the same defaults).
  - CMYK and Lab ICC profiles: CC0-1.0 per the crate; no notice needed, now named in `THIRD_PARTY_NOTICES.md`.
- **egui's bundled fonts** (`epaint_default_fonts`): Ubuntu Light (UFL, already in `licenses/`), Hack Regular (MIT, Source Foundry; Bitstream Vera/DejaVu terms), emoji-icon-font (MIT, John Slegers) and Noto Emoji Regular (OFL 1.1). The report covered UFL and OFL but the Hack and emoji-icon-font MIT notices were not in it. **Fixed:** `licenses/EGUI-DEFAULT-FONTS-NOTICES.txt` (the crate's own files, unchanged).
- **System libraries.** The program links the operating system's libraries (Windows APIs, the C library, X11/Wayland and the system file-dialog portal on Linux). They are not redistributed. The dependency tree has no GTK crate (file dialogs go through `rfd`'s portal backend); CI installs `libgtk-3-dev`, which is a build package.
- **Build tools in CI:** `cargo-about` (installed from crates.io), Inno Setup (`choco install innosetup`) for the installer, `winres`. None is redistributed inside the packages.

## 5. Third-party code assessment (independence)

- Search of `src/`, `examples/`, `web/proto/`, `web/site/*.js`, scripts and `build.rs` for copyright or SPDX markers, "copied from/ported from/adapted from", and for SumatraPDF, Okular, MuPDF, Poppler, PDFium and (A)GPL: no copyright marker of another party; no vendored third-party source directory.
- Mentions found: `src/app/memory.rs` and one test say the cache release rule is "modelled on SumatraPDF's `CachedObjects`" (a percentage computed as memory load + saving level − 100), and `src/settings/mod.rs` takes SumatraPDF's default saving level (50). This is a formula and a default value, not code; the implementation is DDpdf's own Rust. Risk: low. The owner may wish to say in `ACKNOWLEDGEMENTS.md` that this rule follows SumatraPDF's documented behaviour (it currently says "architectural guidance only").
- `web/proto/src/links.rs` is "adapted from the app's `objects.rs`", i.e. from DDpdf's own code.
- The Okular and SumatraPDF acknowledgements say no code or artwork was copied, and the search is consistent with that. The search was by names and markers; the sources were not diffed against SumatraPDF or Okular, so this is "no evidence found", not a proof.

## 6. Asset provenance

See `ASSET_SOURCES.md`. Summary: the 26 logo and icon files are **UNKNOWN**: first committed by the owner on 2026-11-27/28, no embedded author or tool metadata, no statement of origin in any document. No font is added by DDpdf itself; fonts and data come from crates and are documented. No image, font or icon from SumatraPDF or Okular is in the repository.

## 7. Git history and contributors

- 166 commits. Authors: `everisteNoir` and `Éveriste` (same GitHub noreply address) and, for 22 commits, `Cao Lê Phúc Thịnh` / `Thinh` (a second address). The latter set includes the merges of pull requests #2 and #3 from branches of the `everisteNoir` repository, which suggests the same person with a second git identity, but the repository cannot prove it. **Owner to confirm.**
- No third-party source import, vendored code or externally sourced asset was found in the history other than the logo files (section 6). One stash commit (`764261f`) touches a `DDpdf-session-restore/session-restore.patch`; it is not on a branch and not in the tree.
- `CONTRIBUTING.md` did not exist. **Added:** a short page asking contributors to confirm they have the right to submit under MIT, to avoid copying code from incompatible licences, and to document new dependencies and assets. No CLA.

## 8. Release compliance

Checked from the scripts and workflows (`release-windows.yml`, `release-unix.yml`, `scripts/package-*`, `build-installer.ps1`, `DDpdf-Setup.iss`):

- Every package is built after `cargo about generate` creates `THIRD_PARTY_LICENSES.html`; the build fails if it is missing.
- Portable ZIP, Linux archive and macOS archive copy `README.md`, `LICENSE`, `ACKNOWLEDGEMENTS.md`, `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES.html` and the whole `licenses/` folder; the portable package also copies `assets/`.
- The Windows installer packs the whole portable folder, so it carries the same files. `build-installer.ps1` insists on the report and notices before compiling.
- The web edition (GitHub Pages) serves `NOTICES.txt` and its own generated report (checked: same 81 entries as the current web dependency graph).
- The new `licenses/` files are picked up by all of these scripts without any change to them.

**Not checked:** the contents of the published `v1.3.0` archives were not downloaded and opened (the assets are listed: Windows portable ZIP and installer, Linux tar.gz, macOS ZIP and checksums). The conclusion above is from the scripts. Those archives predate this change, so they do not yet include the three added notice files.

## 9. Unresolved questions

1. **Logo and icons:** who made them, with what tool, and under what terms (section 6). Needed before the logo can be called verified.
2. **Name of the copyright holder** to use consistently in `LICENSE`, the installer and the Windows resources.
3. **Second git identity:** confirm that "Cao Lê Phúc Thịnh" / "Thinh" is the owner or a contributor who agrees to MIT.
4. Whether to keep the SumatraPDF acknowledgement as it is or add the memory-release rule (section 5).
5. Whether the dragon logo should be covered by the MIT licence or reserved (a common choice: code under MIT, name and logo not licensed for a modified distribution to use). Not a requirement.

## 10. Recommended actions

- Merge this change and publish the next release (1.3.1 or later) so the downloads include the new notices.
- Answer questions 1 to 3 in `ASSET_SOURCES.md` and here, then change UNKNOWN to ORIGINAL (or the true source).
- When a Hayro, egui or `epaint_default_fonts` version changes, re-read the `assets/` licence files of the new crate versions (the audit found that the data licences are not shown by `cargo about`), and rerun `cargo about`.
- Optionally add a CI step that runs `cargo about generate` and fails on a diff, so the committed report cannot go stale.

## 11. Final assessment

Findings by level:

| Level | Finding | State |
| --- | --- | --- |
| MEDIUM | Foxit/PDFium BSD-3 notice missing from the desktop distribution | fixed |
| MEDIUM | Adobe CMap BSD-3 notice missing everywhere | fixed |
| MEDIUM | Hack and emoji-icon-font MIT notices missing from the report | fixed |
| MEDIUM | Origin of logo and icon variants unknown | open, needs owner |
| LOW | Stale `THIRD_PARTY_NOTICES.md` text and licence report version | fixed |
| LOW | No `CONTRIBUTING.md` | fixed |
| LOW | Inconsistent publisher names; second git identity | open, needs owner |
| LOW | Published v1.3.0 archives predate the notice fixes | open until the next release |
| INFORMATIONAL | MPL-2.0 `option-ext`; LGPL option of `r-efi`; SumatraPDF formula and default | no action required |

Answers: (1) yes, MIT can continue. (2) Yes for the shipped graph, subject to the notice fixes above. (3) Only `option-ext` (MPL-2.0), used unmodified; no GPL, LGPL or AGPL in the shipped graph. (4) Yes, now. (5) Fonts yes; logo and icons not verified. (6) No evidence of copied third-party source. (7) Now, with `CONTRIBUTING.md`; contributor identities need one confirmation. (8) The scripts are compliant; the published 1.3.0 files predate the fixes and were not opened. (9) Fixed: sections 3, 4, 7. (10) Open: section 9.

**MINOR ISSUES REMAIN.** This is a statement about the evidence available, not a formal legal opinion.
