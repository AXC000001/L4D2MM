#!/usr/bin/env bash
# Compila L4D2MM para Linux y arma lo que se publica, en target/dist/:
#   L4D2MM-x86_64.AppImage        → doble clic y abre (Steam Deck, Ubuntu, Fedora, Arch, Mint…)
#   L4D2MM-linux-x86_64.tar.gz    → el mismo programa suelto, para quien no quiera AppImage
#   *.sha256                      → sus huellas
#
# Igual que tools/release.ps1, cambia las rutas de la PC que Rust guarda dentro del programa por nombres
# genéricos. Para que corra en distros viejas hay que compilarlo en una distro vieja (la glibc más vieja
# con la que se compila es la más vieja que acepta): GitHub Actions lo hace en Debian 11 (glibc 2.31).
#
# Uso (desde la carpeta del proyecto, en Linux):  bash tools/release.sh
# Necesita appimagetool; si no está en el PATH ni en $APPIMAGETOOL, lo descarga a target/tools/.

set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
arch="$(uname -m)"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"

export RUSTFLAGS="--remap-path-prefix=$cargo_home=cargo --remap-path-prefix=$rustup_home=rustup --remap-path-prefix=$root=l4d2mm"
cargo build --release --locked -p l4d2mm-gui
unset RUSTFLAGS
bin="target/release/L4D2MM"
for p in "$HOME" "$root"; do
    if grep -qaF "$p" "$bin"; then
        echo "El programa todavía contiene la ruta $p" >&2
        exit 1
    fi
done

dist="target/dist"
rm -rf "$dist" target/AppDir
mkdir -p "$dist"

# --- tar.gz: solo el programa ---
tar -C target/release -czf "$dist/L4D2MM-linux-$arch.tar.gz" L4D2MM

# --- AppImage ---
appdir="target/AppDir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"
cp "$bin" "$appdir/usr/bin/L4D2MM"
cp crates/gui/assets/l4d2mm.desktop "$appdir/usr/share/applications/l4d2mm.desktop"
cp crates/gui/assets/l4d2mm.desktop "$appdir/l4d2mm.desktop"
cp crates/gui/assets/icon.png "$appdir/usr/share/icons/hicolor/256x256/apps/l4d2mm.png"
cp crates/gui/assets/icon.png "$appdir/l4d2mm.png"
cp crates/gui/assets/icon.png "$appdir/.DirIcon"
# No se meten librerías: el programa solo usa la glibc y abre las del escritorio (X11/Wayland, OpenGL)
# al arrancar, que tienen que ser las del sistema para que funcionen con su tarjeta de video.
cat > "$appdir/AppRun" <<'APPRUN'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/L4D2MM" "$@"
APPRUN
chmod +x "$appdir/AppRun" "$appdir/usr/bin/L4D2MM"

tool="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [ -z "$tool" ]; then
    tool="target/tools/appimagetool-$arch.AppImage"
    if [ ! -x "$tool" ]; then
        mkdir -p target/tools
        curl -fsSL -o "$tool" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$arch.AppImage"
        chmod +x "$tool"
    fi
fi
# Sin FUSE (por ejemplo dentro de Docker) appimagetool se descomprime y corre igual.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$arch" "$tool" --no-appstream "$appdir" "$dist/L4D2MM-$arch.AppImage"

cd "$dist"
for f in *.AppImage *.tar.gz; do
    sha256sum "$f" > "$f.sha256"
done
ls -lh
echo "Listo: $root/$dist"
