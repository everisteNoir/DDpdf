# Changes

- Fixed egui 0.29.1 font registry insertion: pass `egui::FontData` directly instead of `Arc<egui::FontData>`.
- Added an explicit `Self` type to `AppSettings::load()` deserialization result.
- Preserved the existing `Arc` usage for egui viewport window icons.
- Preserved the existing source tree and previously retained continuous-scroll/pinch correction.
