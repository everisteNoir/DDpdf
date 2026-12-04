# Web reader prototype (M9)

Opens a PDF with Hayro, renders a page, recolours it with `src/color.rs` and
extracts a page's text, as raw `extern "C"` exports for `wasm32-unknown-unknown`.
It has its own `[workspace]`, so it never touches the app's `Cargo.lock`.

```powershell
cd web/proto
cargo build --release --target wasm32-unknown-unknown --target-dir D:\some\target
```

Exports: `alloc`, `free_buf`, `open`, `page_size`, `render`, `out_len`,
`page_text`, `text_len`, `page_boxes`, `box_count`, `page_links`, `links_len`.

The page that uses it is `web/site` (`index.html`, `app.js`, `worker.js`).
Run `web/build.ps1` to build the wasm into `web/site/ddpdf.wasm` (git-ignored),
then serve `web/site` with any static server, for example
`python -m http.server` in that folder. `?url=/some.pdf` opens a PDF from the
same server (a development aid).

The build turns on WebAssembly SIMD (`.cargo/config.toml`), which every current browser supports and which makes drawing two to three times faster.
`page_boxes` and `box_count` give a box for every character of the text of `page_text`, which the page uses to highlight matches.
