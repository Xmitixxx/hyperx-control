# References and dependencies

The app icon was created for this project. Product photographs are credited in the [headset photo catalog](packaging/assets/HEADSET_PHOTOS.md).

- [HyperX NGENUITY](https://hyperx.com/pages/ngenuity) documents the features of the official Windows software.
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), GPL-3.0, is an optional external program and a reference for Cloud Alpha Wireless protocol and device capabilities.
- [HyperHeadset](https://github.com/LennardKittner/HyperHeadset/blob/main/src/devices/cloud_alpha_wireless.rs) is a reference for Cloud Alpha Wireless request, response, and event codes.
- [hidapi-rs](https://github.com/ruabmbua/hidapi-rs), MIT, provides HID access through its `linux-native-basic-udev` backend.
- [egui and eframe](https://github.com/emilk/egui), MIT or Apache-2.0, provide the interface and rendering.
- [PipeWire Filter-Chain](https://docs.pipewire.org/page_module_filter_chain.html), [pw-cli](https://docs.pipewire.org/page_man_pw-cli_1.html), and the [LADSPA module documentation](https://docs.pipewire.org/page_pulse_module_ladspa_sink.html) describe the equalizer backends.
- [SWH Plugins](https://github.com/swh/ladspa), GPL, provides the optional `mbeq_1197` LADSPA plugin.
- [WirePlumber stream configuration](https://pipewire.pages.freedesktop.org/wireplumber/daemon/configuration/stream.html) documents the properties used to disable automatic restoration for the equalizer's internal streams.

`Cargo.lock` lists the transitive dependencies and their versions. Their original licenses apply. Redistributed binaries should include this document, the GPL license text, and the corresponding sources with `Cargo.lock`.

The ten-band editor references the [HyperX NGENUITY Legacy guide](https://supportcenter.hyperx.com/fr_FR/articles/cloud-stinger-2-wireless/hyperx-cloud-stinger-2-wireless-ngenuity-controls/68d6e1041498c079f6b8f574) and the [ComputerBase Cloud Alpha Wireless review](https://www.computerbase.de/artikel/audio-video-foto/hyperx-cloud-alpha-wireless-headset-test.80207/seite-2). The [preset documentation](docs/NGENUITY_PRESETS.md) records the measurements taken from user-provided screenshots.
