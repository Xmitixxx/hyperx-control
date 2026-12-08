#!/usr/bin/env bash
set -euo pipefail
project_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
install_prefix=${HOME}/.local
install_deps=1
while (( $# )); do
    case $1 in
        --prefix) [[ -n ${2:-} ]] || exit 2; install_prefix=$2; shift 2 ;;
        --no-deps) install_deps=0; shift ;;
        *) printf 'Usage: %s [--prefix /usr/local] [--no-deps]\n' "$0" >&2; exit 2 ;;
    esac
done
if [[ $install_prefix != /* || $install_prefix == *$'\n'* ]]; then
    printf 'The install prefix must be an absolute path without line breaks.\n' >&2
    exit 2
fi
binary_path=$project_dir/bin/hyperx-control
if [[ ! -x $binary_path ]]; then
    binary_path=$project_dir/target/release/hyperx-control
fi
if [[ ! -x $binary_path ]]; then
    printf 'Build the application first with cargo build --release --locked\n' >&2
    exit 1
fi
if (( install_deps )); then "$project_dir/scripts/install-dependencies.sh"; fi
python3 "$project_dir/scripts/install-headsetcontrol.py" "$install_prefix"
install -Dm755 "$binary_path" "$install_prefix/bin/hyperx-control"
install -Dm644 "$project_dir/packaging/icons/hyperx-control.png" "$install_prefix/share/icons/hicolor/256x256/apps/hyperx-control.png"
rm -f -- "$install_prefix/share/icons/hicolor/scalable/apps/hyperx-control.svg"
install -Dm644 "$project_dir/packaging/udev/70-hyperx-control.rules" "$install_prefix/share/hyperx-control/70-hyperx-control.rules"
install -Dm644 "$project_dir/LICENSE" "$install_prefix/share/licenses/hyperx-control/LICENSE"
install -Dm644 "$project_dir/README.md" "$install_prefix/share/doc/hyperx-control/README.md"
install -Dm644 "$project_dir/THIRD_PARTY.md" "$install_prefix/share/doc/hyperx-control/THIRD_PARTY.md"
install -Dm644 "$project_dir/packaging/hyperx-control.desktop" "$install_prefix/share/applications/hyperx-control.desktop"
# Desktop Exec syntax uses its own escaping; no shell is used to launch the app.
desktop_exec=$install_prefix/bin/hyperx-control
desktop_exec=${desktop_exec//\\/\\\\}
desktop_exec=${desktop_exec//\"/\\\"}
desktop_exec=${desktop_exec//\$/\\\$}
desktop_exec=${desktop_exec//\`/\\\`}
desktop_exec=${desktop_exec//%/%%}
# Desktop value escaping is applied before the Exec command-line parser runs.
desktop_exec=${desktop_exec//\\/\\\\}
desktop_tmp=$(mktemp)
trap 'rm -f -- "$desktop_tmp"' EXIT
while IFS= read -r line; do
    if [[ $line == Exec=* ]]; then printf 'Exec="%s"\n' "$desktop_exec"; else printf '%s\n' "$line"; fi
done < "$project_dir/packaging/hyperx-control.desktop" > "$desktop_tmp"
install -m644 "$desktop_tmp" "$install_prefix/share/applications/hyperx-control.desktop"
if command -v update-desktop-database >/dev/null; then update-desktop-database "$install_prefix/share/applications" || true; fi
printf 'Installed %s/bin/hyperx-control\n' "$install_prefix"
if (( install_deps )); then
    admin=()
    if (( EUID != 0 )); then admin=(sudo); fi
    "${admin[@]}" install -Dm644 "$project_dir/packaging/udev/70-hyperx-control.rules" /etc/udev/rules.d/70-hyperx-control.rules
    "${admin[@]}" install -Dm644 "$install_prefix/share/doc/hyperx-control/headsetcontrol/70-headsetcontrol.rules" /etc/udev/rules.d/70-headsetcontrol.rules
    "${admin[@]}" udevadm control --reload-rules
    printf 'USB permission rules installed. Reconnect the dongle.\n'
fi
