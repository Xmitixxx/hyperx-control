# Validation for 0.1.0

## Test environment

- EndeavourOS (Arch Linux), x86_64, KDE.
- Rust and Cargo 1.100.0. PipeWire-Pulse 1.6.12.
- HP HyperX Cloud Alpha Wireless `03f0:098d`, interface 3, HID usage `ff43:0202`.

## Checks

- GUI and CLI-only builds, formatting, Clippy, and automated tests covering HID report parsing, write confirmation, profile validation and migration, headset discovery, equalizer routing, and subprocess handling.
- Real device discovery and status for the Cloud Alpha Wireless. Linux and NGENUITY on Windows both reported 1% in the reported low-battery case. The extended USB report is covered by a regression test. Battery percentage and charging status are read separately.
- Linux playback and capture discovery. A 35% output profile was applied to the HyperX sink and its initial channel volumes were restored.
- PipeWire's equalizer was loaded and removed using a dedicated virtual output. With a −12 dB cut at 1 kHz, the measured attenuation was 12.00 dB at 1 kHz and 0.02 dB at 50 Hz on both channels. The test also covered the seven presets, a return to a flat curve, and routing of existing streams. The LADSPA route was exercised separately using a test PipeWire-Pulse socket and the SWH plugin.
- GUI launch and captures under Wayland and X11. English and French language preferences, localized notification messages, battery alert thresholds, suppression of duplicate alerts, and runtime estimation were checked. Battery runtime estimation has yet to be compared against a full discharge on hardware.
- Desktop launcher, udev rule, and installer syntax validation. The installer and uninstaller were tested in a prefix containing spaces and special characters.
- Portable x86_64 and aarch64 builds targeting glibc 2.28. The x86_64 binary and AppImage were run on the Arch host. The aarch64 binary was built and inspected.
- Debian, RPM, and Arch packages were built and inspected. All release artifact checksums were verified. Native installation on Debian-based and RPM-based distributions still needs testing.

Hardware support through HeadsetControl and native hardware writes still need further testing across headset models. The source-installer's apt path was tested with simulated commands. Its distribution-specific system installations need further testing.
