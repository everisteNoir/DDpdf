# Changes

## Branding
- Replaced the old cream-filled silhouette with the approved transparent black/crimson dragon emblem and amber eye.
- Added Obsidian, Ivory, Frost, Ember, and Christmas variants derived from the same approved master artwork.
- Created a multi-size Windows ICO.

## Application
- Added `AppIconVariant` to persistent settings with backward-compatible defaults.
- Added built-in icon selection in Settings while preserving custom PNG import.
- Restores the selected icon at startup.
- Kept the existing release-only Windows GUI subsystem configuration.

## Windows packaging
- Added a `winres` build script to embed the primary ICO and executable metadata.
- Updated Inno Setup icon and shortcut resources.
