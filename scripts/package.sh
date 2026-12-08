#!/usr/bin/env bash
set -euo pipefail
project_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$project_dir"
portable_build=0
appimage_build=0
package_arch=$(uname -m)
while (( $# > 0 )); do
    case $1 in
        --portable) portable_build=1; shift ;;
        --appimage) appimage_build=1; shift ;;
        --arch)
            [[ ${2:-} == x86_64 || ${2:-} == aarch64 ]] || { printf 'Expected architecture x86_64 or aarch64.\n' >&2; exit 2; }
            package_arch=$2; shift 2 ;;
        *) printf 'Usage: %s [--portable] [--arch x86_64|aarch64] [--appimage]\n' "$0" >&2; exit 2 ;;
    esac
done
package_name=hyperx-control-0.1.1-$package_arch
binary_path=target/release/hyperx-control
if (( portable_build )); then
    rust_target=$package_arch-unknown-linux-gnu
    cargo zigbuild --release --locked --target "$rust_target.2.28"
    binary_path=target/$rust_target/release/hyperx-control
    package_name=$package_name-glibc2.28
    # Check the result; requesting an ABI version is not sufficient evidence.
    required_glibc=$(readelf --version-info "$binary_path" | sed -nE 's/.*Name: GLIBC_([0-9.]+).*/\1/p' | sort -Vu | tail -1)
    [[ -n $required_glibc && $(printf '2.28\n%s\n' "$required_glibc" | sort -V | tail -1) == 2.28 ]] || {
        printf 'The binary requires a glibc version newer than 2.28. %s\n' "$required_glibc" >&2; exit 1;
    }
else
    [[ $package_arch == "$(uname -m)" ]] || { printf 'Use --portable to build for another architecture.\n' >&2; exit 2; }
    cargo build --release --locked
fi
mkdir -p dist
staging_dir=$(mktemp -d "$project_dir/dist/stage.XXXXXX")
trap 'rm -rf -- "$staging_dir"' EXIT
package_dir=$staging_dir/$package_name
mkdir -p "$package_dir/bin"
install -m755 "$binary_path" "$package_dir/bin/hyperx-control"
cp -r packaging scripts docs "$package_dir/"
cp README.md LICENSE THIRD_PARTY.md Cargo.lock "$package_dir/"
tar -czf "dist/$package_name.tar.gz" -C "$staging_dir" "$package_name"
# Corresponding source accompanies the binary for GPL compliance.
tar --exclude=.git --exclude=target --exclude=dist -czf dist/hyperx-control-0.1.1-source.tar.gz .
if (( appimage_build )); then
    command -v appimagetool >/dev/null || { printf 'Install appimagetool and try again.\n' >&2; exit 1; }
    app_dir=$staging_dir/HyperX_Control.AppDir
    mkdir -p "$app_dir/usr/bin"
    cp "$binary_path" "$app_dir/usr/bin/"
    cp packaging/hyperx-control.desktop "$app_dir/"
    cp packaging/icons/hyperx-control.png "$app_dir/"
    printf '#!/bin/sh\napp_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)\nexec "$app_dir/usr/bin/hyperx-control" "$@"\n' > "$app_dir/AppRun"
    chmod +x "$app_dir/AppRun"
    ARCH=$package_arch appimagetool "$app_dir" "dist/$package_name.AppImage"
fi
printf 'Archives created in %s/dist\n' "$project_dir"
