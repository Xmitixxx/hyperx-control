#!/usr/bin/env bash
set -euo pipefail
admin=()
if (( EUID != 0 )); then admin=(sudo); fi
if command -v apt-get >/dev/null; then
    "${admin[@]}" apt-get update
    "${admin[@]}" apt-get install -y libxkbcommon0 libwayland-client0 libgl1 libegl1 libstdc++6 libhidapi-hidraw0 pulseaudio-utils pipewire-bin libpipewire-0.3-modules libspa-0.2-modules libnotify-bin swh-plugins python3 cmake g++ pkg-config libhidapi-dev
elif command -v dnf >/dev/null; then
    "${admin[@]}" dnf install -y libxkbcommon wayland-libs mesa-libGL mesa-libEGL libstdc++ hidapi pulseaudio-utils pipewire-utils pipewire-libs libnotify ladspa-swh-plugins python3 cmake gcc-c++ pkgconf-pkg-config hidapi-devel
elif command -v pacman >/dev/null; then
    "${admin[@]}" pacman -S --needed --noconfirm libxkbcommon wayland libglvnd gcc-libs hidapi libpulse pipewire pipewire-audio libnotify swh-plugins python cmake gcc pkgconf
elif command -v zypper >/dev/null; then
    "${admin[@]}" zypper --non-interactive install libxkbcommon0 libwayland-client0 Mesa-libGL1 Mesa-libEGL1 libstdc++6 libhidapi-hidraw0 pulseaudio-utils pipewire-tools pipewire-modules-0_3 pipewire-spa-plugins-0_2 libnotify-tools ladspa-swh-plugins python3 cmake gcc-c++ pkg-config libhidapi-devel
else
    printf 'Install the dependencies listed in README.md, then run this installer with --no-deps.\n' >&2
    exit 1
fi
