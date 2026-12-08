#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
export HYPERX_VERSION
HYPERX_VERSION=$(awk -F '"' '/^version = "/ {print $2; exit}' Cargo.toml)
export HYPERX_BIN=${1:-target/x86_64-unknown-linux-gnu/release/hyperx-control}
appimagetool_command=${APPIMAGETOOL:-appimagetool}

test -x "$HYPERX_BIN"
if ! readelf -h "$HYPERX_BIN" | awk '/Machine:/ && /X86-64/ {found=1} END {exit !found}'; then
    printf '%s\n' 'An x86_64 HyperX Control binary is required.' >&2
    exit 1
fi
required_glibc=$(readelf --version-info "$HYPERX_BIN" | sed -nE 's/.*Name: GLIBC_([0-9.]+).*/\1/p' | sort -Vu | tail -1)
if [[ -z "$required_glibc" || $(printf '%s\n' "$required_glibc" 2.28 | sort -V | tail -1) != 2.28 ]]; then
    printf 'The portable binary must target glibc 2.28 or earlier. Detected ABI version %s\n' "$required_glibc" >&2
    exit 1
fi

work=$(mktemp -d)
cleanup() { rm -r -- "$work"; }
trap cleanup EXIT
mkdir -p dist/release "$work/result"
name=hyperx-control
config=$work/nfpm.yaml
install -m755 "$HYPERX_BIN" "$work/hyperx-control"
template=$(<packaging/release/nfpm.yaml)
template=${template//\$\{HYPERX_VERSION\}/$HYPERX_VERSION}
template=${template//\$\{HYPERX_BIN\}/$work/hyperx-control}
printf '%s\n' "$template" > "$config"

nfpm package --config "$config" --packager deb --target "$work/result/${name}_${HYPERX_VERSION}-1_amd64.deb"
nfpm package --config "$config" --packager rpm --target "$work/result/${name}-${HYPERX_VERSION}-1.x86_64.rpm"
nfpm package --config "$config" --packager archlinux --target "$work/result/${name}-${HYPERX_VERSION}-1-x86_64.pkg.tar.zst"

appdir=$work/HyperX_Control.AppDir
install -Dm755 "$HYPERX_BIN" "$appdir/usr/bin/$name"
install -Dm644 packaging/hyperx-control.desktop "$appdir/$name.desktop"
install -Dm644 packaging/hyperx-control.svg "$appdir/$name.svg"
rsvg-convert -w 256 -h 256 -o "$appdir/$name.png" "$appdir/$name.svg"
ln -s "$name.png" "$appdir/.DirIcon"
install -Dm644 packaging/udev/70-hyperx-control.rules "$appdir/usr/share/hyperx-control/70-hyperx-control.rules"
install -Dm644 LICENSE "$appdir/usr/share/doc/$name/LICENSE"
install -Dm644 THIRD_PARTY.md "$appdir/usr/share/doc/$name/THIRD_PARTY.md"
install -Dm644 packaging/assets/HEADSET_PHOTOS.md "$appdir/usr/share/doc/$name/packaging/assets/HEADSET_PHOTOS.md"
cat > "$appdir/AppRun" <<'RUN'
#!/bin/sh
app_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
exec "$app_dir/usr/bin/hyperx-control" "$@"
RUN
chmod 755 "$appdir/AppRun"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$appimagetool_command" --no-appstream "$appdir" "$work/result/${name}-${HYPERX_VERSION}-x86_64.AppImage"

tar --exclude=.git --exclude=target --exclude=dist -czf "$work/result/${name}-${HYPERX_VERSION}-source.tar.gz" .
(
    cd "$work/result"
    sha256sum ./* > SHA256SUMS
)
cp -p "$work/result/"* dist/release/
