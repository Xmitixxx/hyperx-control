#!/usr/bin/env bash
set -euo pipefail
install_prefix=${HOME}/.local
if [[ ${1:-} == --prefix && -n ${2:-} && $# == 2 ]]; then
    install_prefix=$2
elif (( $# > 0 )); then
    printf 'Usage: %s [--prefix /usr/local]\n' "$0" >&2
    exit 2
fi
[[ $install_prefix == /* ]] || exit 2
rm -f -- "$install_prefix/libexec/hyperx-control/headsetcontrol" "$install_prefix/bin/hyperx-control" \
    "$install_prefix/share/applications/hyperx-control.desktop" \
    "$install_prefix/share/icons/hicolor/256x256/apps/hyperx-control.png" \
    "$install_prefix/share/icons/hicolor/scalable/apps/hyperx-control.svg" \
    "$install_prefix/share/hyperx-control/70-hyperx-control.rules" \
    "$install_prefix/share/licenses/hyperx-control/LICENSE" \
    "$install_prefix/share/doc/hyperx-control/README.md" \
    "$install_prefix/share/doc/hyperx-control/THIRD_PARTY.md"
printf 'Application removed. Your profiles are still available.\n'
