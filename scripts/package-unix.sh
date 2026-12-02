#!/usr/bin/env bash
# Packages the Linux and macOS releases of DDpdf.
#
#   scripts/package-unix.sh linux [VERSION]   needs target/release/ddpdf
#   scripts/package-unix.sh macos [VERSION]   needs the universal binary, by
#                                             default target/universal/ddpdf
#                                             (override with BINARY=path)
#
# Output goes to dist/: a .tar.gz (Linux) or a .zip holding DDpdf.app (macOS),
# and a checksum file. VERSION defaults to the version in Cargo.toml.
set -euo pipefail

platform="${1:-}"
case "$platform" in
  linux | macos) ;;
  *)
    echo "usage: $0 linux|macos [VERSION]" >&2
    exit 2
    ;;
esac

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="${2:-$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Invalid release version '$version'. Expected MAJOR.MINOR.PATCH." >&2
  exit 1
fi

if [ ! -f THIRD_PARTY_LICENSES.html ]; then
  echo "THIRD_PARTY_LICENSES.html is missing. Run cargo-about before packaging." >&2
  exit 1
fi

# Documentation and the licence inventory that go beside the program.
copy_documents() {
  local destination="$1" document
  for document in README.md LICENSE ACKNOWLEDGEMENTS.md THIRD_PARTY_NOTICES.md THIRD_PARTY_LICENSES.html; do
    if [ -f "$document" ]; then cp "$document" "$destination/"; fi
  done
  if [ -d licenses ]; then
    mkdir -p "$destination/licenses"
    cp -R licenses/. "$destination/licenses/"
  fi
}

mkdir -p dist

if [ "$platform" = linux ]; then
  binary="${BINARY:-target/release/ddpdf}"
  [ -f "$binary" ] || { echo "Release executable not found: $binary" >&2; exit 1; }
  name="DDpdf-$version-linux-x64"
  stage="dist/$name"
  rm -rf "$stage" "dist/$name.tar.gz"
  mkdir -p "$stage"

  install -m 755 "$binary" "$stage/ddpdf"
  cp assets/ddpdf-icon-256.png "$stage/ddpdf.png"
  cat > "$stage/ddpdf.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=DDpdf
GenericName=PDF reader
Comment=A lightweight PDF reader for reading mathematics
Exec=ddpdf %f
Icon=ddpdf
Terminal=false
Categories=Office;Viewer;
MimeType=application/pdf;
DESKTOP
  cat > "$stage/INSTALL.txt" <<'INSTALL'
DDpdf for Linux (x86-64)

Run it from here:      ./ddpdf file.pdf

Install for yourself:  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons
                       cp ddpdf ~/.local/bin/
                       cp ddpdf.png ~/.local/share/icons/
                       cp ddpdf.desktop ~/.local/share/applications/

DDpdf needs the GTK 3 and xkbcommon libraries and an X11 or Wayland session,
which every common desktop has. On Debian and Ubuntu:

    sudo apt install libgtk-3-0 libxkbcommon0 libxkbcommon-x11-0
INSTALL
  copy_documents "$stage"
  tar -czf "dist/$name.tar.gz" -C dist "$name"
  (cd dist && sha256sum "$name.tar.gz" > SHA256SUMS-linux.txt)
  echo "Created dist/$name.tar.gz"
else
  binary="${BINARY:-target/universal/ddpdf}"
  [ -f "$binary" ] || { echo "Release executable not found: $binary" >&2; exit 1; }
  name="DDpdf-$version-macos-universal"
  stage="dist/$name"
  rm -rf "$stage" "dist/$name.zip"
  app="$stage/DDpdf.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

  install -m 755 "$binary" "$app/Contents/MacOS/ddpdf"

  # The application icon, from the 1024-pixel source.
  iconset="$(mktemp -d)/ddpdf.iconset"
  mkdir -p "$iconset"
  for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/ddpdf-icon.png --out "$iconset/icon_${size}x${size}.png" > /dev/null
    sips -z "$((size * 2))" "$((size * 2))" assets/ddpdf-icon.png --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
  done
  iconutil -c icns "$iconset" -o "$app/Contents/Resources/ddpdf.icns"

  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>DDpdf</string>
  <key>CFBundleDisplayName</key><string>DDpdf</string>
  <key>CFBundleIdentifier</key><string>com.darkdragon.ddpdf</string>
  <key>CFBundleExecutable</key><string>ddpdf</string>
  <key>CFBundleIconFile</key><string>ddpdf</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
</dict>
</plist>
PLIST

  cat > "$stage/INSTALL.txt" <<'INSTALL'
DDpdf for macOS (Apple Silicon and Intel)

Drag DDpdf.app to the Applications folder.

The application is not signed with an Apple developer certificate, so macOS
asks for confirmation the first time: right-click DDpdf.app, choose Open, then
Open again. Or, once, in Terminal:

    xattr -dr com.apple.quarantine /Applications/DDpdf.app

To open a file from Terminal:

    /Applications/DDpdf.app/Contents/MacOS/ddpdf file.pdf
INSTALL
  copy_documents "$stage"

  # Ad-hoc signature: Apple Silicon refuses to run an unsigned program, and
  # joining the two architectures invalidates the linker's own signature.
  codesign --force --deep --sign - "$app"

  ditto -c -k --keepParent "$stage" "dist/$name.zip"
  (cd dist && shasum -a 256 "$name.zip" > SHA256SUMS-macos.txt)
  echo "Created dist/$name.zip"
fi
