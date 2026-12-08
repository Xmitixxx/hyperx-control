# HyperX Control for Linux

HyperX Control is an independent Rust desktop app for managing HyperX headsets on Linux. It runs on Wayland and X11 and offers headset controls, a software equalizer, audio profiles, and low-battery notifications.

![HyperX Control Audio screen in English](docs/screenshots/overview-en.png)

## Install

Download the x86_64 package for your distribution from [GitHub Releases](https://github.com/Xmitixyt/hyperx-control/releases).

| Distribution | Install HyperX Control 0.1.0 |
| --- | --- |
| Debian, Ubuntu, Linux Mint | `sudo apt install ./hyperx-control_0.1.0-1_amd64.deb` |
| Fedora | `sudo dnf install ./hyperx-control-0.1.0-1.x86_64.rpm` |
| openSUSE | `sudo zypper install ./hyperx-control-0.1.0-1.x86_64.rpm` |
| Arch Linux, EndeavourOS | `sudo pacman -U ./hyperx-control-0.1.0-1-x86_64.pkg.tar.zst` |

The native packages install a desktop launcher and a udev rule for the Cloud Alpha Wireless. Reconnect its USB dongle after installation. Keep your normal desktop user when running the app.

To run the AppImage:

```bash
chmod +x hyperx-control-0.1.0-x86_64.AppImage
./hyperx-control-0.1.0-x86_64.AppImage
```

If FUSE is unavailable, pass `--appimage-extract-and-run`. The AppImage uses the host's graphics libraries and audio services. If the Cloud Alpha Wireless is detected but access is denied, use [install-udev.sh](scripts/install-udev.sh) from the source archive, then reconnect the dongle.

Use the release's `SHA256SUMS` to check your download with `sha256sum --ignore-missing -c SHA256SUMS`.

## Headset support

The native driver supports the HP HyperX Cloud Alpha Wireless USB dongle (`03f0:098d`). It reads battery and charging status, and controls mic monitoring, auto sleep, and voice prompts. The app can also control Linux playback and microphone levels, mute, and audio card profiles through `pactl`.

For other models, hardware controls depend on the capabilities reported by [HeadsetControl](https://github.com/Sapd/HeadsetControl). Install it with its udev rules if your package manager has it, or use the source installer below. Detected HyperX headsets appear under **Headset**, with a selector when more than one device is present. See the [compatibility guide](docs/COMPATIBILITY.md) for model coverage and troubleshooting.

Version 0.1.0 has no firmware updater and has no DTS Headphone:X processing. The AppImage and native package contents were checked on Arch Linux. Installation on the Debian and RPM families still needs testing. See the [validation record](docs/VALIDATION.md).

## Equalizer and profiles

The ten-band software equalizer covers 32 Hz to 16 kHz. It includes Balanced, Bass Boost, Bass Cut, Treble Boost, Treble Cut, Voice Chat, and Gaming. The preset gains were measured from NGENUITY screenshots, with an estimated precision of ±0.2 dB. See the [preset values](docs/NGENUITY_PRESETS.md).

- **PipeWire-Pulse** uses `pw-cli` and PipeWire's built-in filters.
- **PulseAudio** uses the SWH LADSPA plugin `mbeq_1197.so` and `module-ladspa-sink`.
- The filter stays active after the window closes. Reopen the app and turn off the equalizer to restore audio routing. You may need to enable it again after restarting the audio server or starting a new login session.
- The app saves the active preset choice and custom curves in `eq-presets.json`. Audio profiles can be imported and exported as JSON. Loading a profile lets you review it before applying its playback and microphone levels.

## Language and battery alerts

On first launch, choose **English** or **French**. The choice applies to the interface and notifications and can be changed in **Settings → Language**.

On the native Cloud Alpha Wireless, the app sends alerts at 10%, 5%, and 2% while the headset is connected and discharging. It estimates the remaining time after observing a drop of at least three percentage points over at least 30 minutes. Keep the app open or minimized to receive alerts. Use **Settings** to change the first threshold, disable alerts, or send a test notification. Desktop notifications use `notify-send`.

## Build from source

Build with Rust 1.88 or later, a C compiler, `pkg-config`, and the Wayland/X11 and OpenGL libraries used by your desktop.

```bash
cargo build --release --locked
./target/release/hyperx-control
```

To install for the current user, run `./scripts/install.sh` from the source tree. It detects apt, dnf, pacman, or zypper and can install system dependencies, the udev rule, and HeadsetControl 4.3.0. It uses administrator privileges for system changes. Use `--no-deps` to skip system dependencies and udev setup. HeadsetControl installation is handled separately by the script. `./scripts/uninstall.sh` removes the app and keeps your profiles under `${XDG_CONFIG_HOME:-~/.config}/hyperx-control`.

| Distribution | Build dependencies |
| --- | --- |
| Arch, EndeavourOS, Manjaro | `sudo pacman -S --needed rust base-devel pkgconf libxkbcommon wayland libglvnd libpulse` |
| Debian, Ubuntu, Linux Mint | `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libgl1-mesa-dev libx11-dev libxi-dev libxrandr-dev libxcursor-dev pulseaudio-utils` |
| Fedora | `sudo dnf install gcc gcc-c++ pkgconf-pkg-config libxkbcommon-devel wayland-devel mesa-libGL-devel libX11-devel libXi-devel libXrandr-devel libXcursor-devel pulseaudio-utils` |
| openSUSE | `sudo zypper install gcc gcc-c++ pkg-config libxkbcommon-devel wayland-devel Mesa-libGL-devel libX11-devel libXi-devel libXrandr-devel libXcursor-devel pulseaudio-utils` |

## Command line

```bash
hyperx-control devices
hyperx-control status --all
hyperx-control doctor
hyperx-control headset status
hyperx-control profile create my-profile.json
hyperx-control profile check my-profile.json
hyperx-control profile apply-audio my-profile.json
```

Use `hyperx-control --help` for all commands. Build without the desktop interface with `cargo build --release --locked --no-default-features`.

## Build release packages

Install [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) and Zig. The portable builds were tested with cargo-zigbuild 0.24.1 and Zig 0.14.1. The packaging script also needs `nfpm`, `appimagetool`, and `rsvg-convert` on your PATH.

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
./scripts/package.sh --portable --arch x86_64
./scripts/package-release.sh
```

The four x86_64 packages target glibc 2.28 or later. Find the installers, sources, and SHA-256 checksums in `dist/release/`. Source builds and portable binaries for other architectures have separate system requirements. NixOS and musl distributions have not been validated.

## License

HyperX Control is independent of HP and HyperX. The code is licensed under [GPL-2.0-only](LICENSE). See [third-party credits](THIRD_PARTY.md) and [headset photo sources](packaging/assets/HEADSET_PHOTOS.md).
