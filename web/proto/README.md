# Web reader prototype (M9)

Opens a PDF with Hayro, renders a page, recolours it with `src/color.rs` and
extracts a page's text, as raw `extern "C"` exports for `wasm32-unknown-unknown`.
It has its own `[workspace]`, so it never touches the app's `Cargo.lock`.

```powershell
cd web/proto
cargo build --release --target wasm32-unknown-unknown --target-dir D:\some\target
```

Exports: `alloc`, `free_buf`, `open`, `page_size`, `render`, `out_len`,
`page_text`, `text_len`.
