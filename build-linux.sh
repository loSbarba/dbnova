#!/usr/bin/env bash
# Builds Dbnova for Linux (x86_64) and packs it in dist/:
#   Dbnova-<version>-linux-x86_64.tar.gz   (any distribution: unpack and run ./install.sh)
#   dbnova_<version>_amd64.deb             (Debian / Ubuntu / Mint, when dpkg-deb is present)
# Needs: Rust (rustup), a C compiler, make, perl (OpenSSL is compiled into the program),
# pkg-config and the fontconfig headers (system fonts). Window, keyboard and Wayland/X11
# libraries are loaded while the program runs, so they aren't needed to compile.
#   Debian/Ubuntu: sudo apt install build-essential perl pkg-config libfontconfig1-dev
#   Fedora:        sudo dnf install gcc make perl pkg-config fontconfig-devel
# From Windows, build-linux.ps1 runs this same script inside Docker.
set -euo pipefail
cd "$(dirname "$0")"

# rust-toolchain.toml pins the Windows toolchain; on Linux use the normal stable one
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
TARGET_DIR="${CARGO_TARGET_DIR:-target/linux}"

version=$(grep -m1 -E '^version\s*=' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
echo "Building Dbnova $version for Linux (release)..."
cargo build --release --target-dir "$TARGET_DIR"
bin="$TARGET_DIR/release/dbnova"
strip "$bin" 2>/dev/null || true

mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
pkg="$stage/Dbnova-$version"
mkdir -p "$pkg"
cp "$bin" "$pkg/dbnova"
cp installer/app.png "$pkg/dbnova.png"

cat > "$pkg/dbnova.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Dbnova
Comment=Database client: SQLite, PostgreSQL, MySQL, SQL Server, MongoDB
Comment[it]=Client per database: SQLite, PostgreSQL, MySQL, SQL Server, MongoDB
Exec=dbnova
Icon=dbnova
Terminal=false
Categories=Development;Database;
EOF

cat > "$pkg/install.sh" <<'EOF'
#!/usr/bin/env sh
# Installs Dbnova for this user only (no administrator password needed).
set -e
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/1024x1024/apps"
install -m 755 "$here/dbnova" "$HOME/.local/bin/dbnova"
install -m 644 "$here/dbnova.png" "$HOME/.local/share/icons/hicolor/1024x1024/apps/dbnova.png"
sed "s|^Exec=.*|Exec=$HOME/.local/bin/dbnova|" "$here/dbnova.desktop" > "$HOME/.local/share/applications/dbnova.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" || true
case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in
    it*) echo "Dbnova installato: lo trovi tra le applicazioni (oppure lancia ~/.local/bin/dbnova)." ;;
    *) echo "Dbnova is installed: you'll find it among your applications (or run ~/.local/bin/dbnova)." ;;
esac
EOF
chmod 755 "$pkg/install.sh" "$pkg/dbnova"

tarball="dist/Dbnova-$version-linux-x86_64.tar.gz"
tar -C "$stage" -czf "$tarball" "Dbnova-$version"
echo "Ready: $tarball"

if command -v dpkg-deb >/dev/null 2>&1; then
    deb="$stage/deb"
    mkdir -p "$deb/DEBIAN" "$deb/usr/bin" "$deb/usr/share/applications" "$deb/usr/share/icons/hicolor/1024x1024/apps"
    install -m 755 "$bin" "$deb/usr/bin/dbnova"
    install -m 644 installer/app.png "$deb/usr/share/icons/hicolor/1024x1024/apps/dbnova.png"
    install -m 644 "$pkg/dbnova.desktop" "$deb/usr/share/applications/dbnova.desktop"
    cat > "$deb/DEBIAN/control" <<EOF
Package: dbnova
Version: $version
Section: database
Priority: optional
Architecture: amd64
Depends: libc6, libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libx11-xcb1, libxcursor1, libxrandr2, libxi6, libfontconfig1, xdg-utils
Recommends: libwayland-client0, libwayland-egl1, mesa-vulkan-drivers, fonts-dejavu-core, xdg-desktop-portal
Maintainer: Dbnova
Description: Client per database
 SQLite, PostgreSQL, MySQL/MariaDB, SQL Server e MongoDB (anche le versioni vecchie).
EOF
    dpkg-deb --root-owner-group --build "$deb" "dist/dbnova_${version}_amd64.deb" >/dev/null
    echo "Ready: dist/dbnova_${version}_amd64.deb"
fi
