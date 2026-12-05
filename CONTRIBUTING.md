# Contributing to DDpdf

DDpdf is a personal open-source project under the [MIT License](LICENSE). Contributions are welcome: bug reports, test PDFs that show a problem (only files you may share), fixes and features.

## Licence of contributions

By sending a pull request you confirm that:

- you wrote the contribution, or you have the right to submit it under the MIT License;
- it does not contain code, text, fonts, images or other files copied from a project whose licence does not allow that (for example GPL, LGPL or AGPL code, since DDpdf is MIT), unless the licence is stated in the pull request and the owner agrees to it first;
- if it adds or changes a dependency, font, icon or other asset, you say where it comes from and under what licence, and the pull request updates `THIRD_PARTY_NOTICES.md` (and `ASSET_SOURCES.md` for assets).

There is no contributor licence agreement to sign. Your contribution stays yours, licensed to everyone under MIT, like the rest of the project.

## Ideas from other readers

Looking at how other PDF readers behave, and at their public documentation, is fine. Do not copy their source code, icons or artwork. Say in the pull request when an idea comes from somewhere, as `ACKNOWLEDGEMENTS.md` does.

## Before a pull request

```
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

Add a line to `CHANGELOG.md` under "Unreleased". Do not commit private or copyrighted test PDFs; `pdf-test/` is git-ignored for that reason.
