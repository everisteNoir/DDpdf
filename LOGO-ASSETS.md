# DDpdf logo assets

All primary and variant PNG files are RGBA with transparent backgrounds. The dragon emblem has no white or cream canvas behind it.

## Master / application assets

- `assets/ddpdf-icon.png` — primary Crimson icon used by `main.rs` and the application window at startup.
- `assets/dragon-head.png` — same transparent primary mark for the toolbar/logo image embedded by `app.rs`.
- `assets/ddpdf.ico` — Windows multi-resolution icon (16, 24, 32, 48, 64, 128, 256 px) for Explorer and the executable resource.

## Built-in Settings variants

- `assets/icons/ddpdf-primary.png` — Crimson, default black/crimson with amber eye.
- `assets/icons/ddpdf-obsidian.png` — monochrome charcoal.
- `assets/icons/ddpdf-ivory.png` — warm white monochrome.
- `assets/icons/ddpdf-frost.png` — icy blue/crimson-to-blue palette, amber eye retained.
- `assets/icons/ddpdf-ember.png` — amber/orange palette.
- `assets/icons/ddpdf-christmas.png` — seasonal Santa hat and snow accents.

The `*-preview.png` files are 256px previews. `assets/ddpdf-logo-variants-preview.jpg` is a contact sheet for review only.

The selected built-in icon changes the app window/taskbar icon immediately and is persisted in settings. The EXE/installer icon remains the primary Crimson design because Windows PE icon resources are embedded at build time.
