#!/usr/bin/env bash
# Builds Dbnova for macOS (Apple Silicon and Intel in one program) and packs it in dist/:
#   Dbnova-<version>-macos.dmg   (open it and drag Dbnova into Applications)
# Run it on a Mac: Apple's tools (lipo, iconutil, hdiutil) only exist there.
# Needs: Xcode command line tools (xcode-select --install) and Rust (https://rustup.rs).
# Without a paid Apple developer certificate the app isn't signed by Apple. The first time:
#   macOS 15 and later: open Dbnova once and close the warning, then System Settings > Privacy &
#     Security, at the bottom, "Open Anyway" (it's there only after trying to open the app, for
#     about an hour);
#   macOS 14 and earlier: right-click Dbnova > Open;
#   any version: xattr -dr com.apple.quarantine /Applications/Dbnova.app
# Set SIGN_ID="Developer ID Application: ..." to sign it with your certificate instead.
set -euo pipefail
cd "$(dirname "$0")"

# rust-toolchain.toml pins the Windows toolchain; on the Mac use the normal stable one
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
TARGET_DIR="${CARGO_TARGET_DIR:-target/macos}"
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null

version=$(grep -m1 -E '^version\s*=' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
echo "Building Dbnova $version for macOS (release)..."
# 10.13 is the oldest macOS the program supports
export MACOSX_DEPLOYMENT_TARGET=10.13
cargo build --release --target aarch64-apple-darwin --target-dir "$TARGET_DIR"
cargo build --release --target x86_64-apple-darwin --target-dir "$TARGET_DIR"

mkdir -p dist
# $stage becomes the dmg as it is: whatever is only needed to build goes in $work
stage=$(mktemp -d)
work=$(mktemp -d)
trap 'rm -rf "$stage" "$work"' EXIT
app="$stage/Dbnova.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/dbnova" \
    "$TARGET_DIR/aarch64-apple-darwin/release/dbnova" \
    "$TARGET_DIR/x86_64-apple-darwin/release/dbnova"

# In CI the build folder is kept: the compilation cache of the release workflow saves it at the
# end of the job (GitHub's macOS runners had ~97 GB free after the build in November 2026; the
# old "No space left on device" came from hdiutil's sizing, handled below). Only if the disk is
# really short (< 10 GB free) is it deleted: the binary is already in the app.
if [ -n "${CI:-}" ]; then
    free_kb=$(df -Pk . | awk 'NR == 2 { print $4 }')
    if [ "${free_kb:-0}" -lt $((10 * 1024 * 1024)) ]; then
        echo "Poco spazio libero: cancello $TARGET_DIR (la cache di compilazione non verrà salvata)"
        rm -rf "$TARGET_DIR"
    fi
    df -h / | tail -1
fi

# icon: every size Apple asks for, from the 1024 px PNG build.rs draws
iconset="$work/Dbnova.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
    sips -z $s $s installer/app.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    sips -z $d $d installer/app.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Dbnova.icns"

# CFBundleLocalizations: the languages of the app (src/i18n.rs), so the Mac's own windows (open,
# save, permissions) follow the user's language. CFBundleDevelopmentRegion is the one for every
# other language: English, as in the app
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Dbnova</string>
    <key>CFBundleDisplayName</key><string>Dbnova</string>
    <key>CFBundleIdentifier</key><string>app.dbnova.client</string>
    <key>CFBundleExecutable</key><string>dbnova</string>
    <key>CFBundleIconFile</key><string>Dbnova</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleLocalizations</key><array><string>it</string><string>en</string></array>
    <key>LSMinimumSystemVersion</key><string>10.13</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

# sign: with your certificate if given, otherwise "ad hoc" (needed on Apple Silicon)
codesign --force --deep --options runtime --sign "${SIGN_ID:--}" "$app"

dmg="dist/Dbnova-$version-macos.dmg"
rm -f "$dmg"
ln -s /Applications "$stage/Applications"

# hdiutil sizes the image by itself and on some runners fails with "No space left on device"
# even with plenty of free disk. So: give it an explicit size (the tools that make dmg files do
# the same), build a writable image and compress it; if that fails, try the plain way once.
echo "Contenuto del dmg:"; du -sm "$stage"; ls -la "$stage"
size_mb=$(( $(du -sm "$stage" | cut -f1) + 100 ))
rw="$(mktemp -u).dmg"
if hdiutil create -volname "Dbnova $version" -srcfolder "$stage" -ov -fs HFS+ -size "${size_mb}m" -format UDRW "$rw" \
   && hdiutil convert "$rw" -format UDZO -imagekey zlib-level=9 -ov -o "$dmg" >/dev/null; then
    rm -f "$rw"
else
    echo "Creazione con dimensione esplicita fallita: riprovo nel modo semplice"
    rm -f "$rw" "$dmg"
    hdiutil create -volname "Dbnova $version" -srcfolder "$stage" -ov -format UDZO "$dmg" >/dev/null
fi
echo "Ready: $dmg"
