# Compatibility and troubleshooting

| Headset family | Driver | Requirements |
| --- | --- | --- |
| HP Cloud Alpha Wireless `03f0:098d` | Native Rust driver and `pactl` | USB HID usage `ff43:0202`, plus access to the dongle |
| Cloud II / II Wireless, wired Cloud III, Cloud Flight, Cloud Alpha S / Alpha 2 | HeadsetControl where supported | Available controls depend on the USB revision and HeadsetControl version |
| Cloud III Wireless / III S, Core, Stinger, and other revisions | Standard USB audio and optional headset backend | Hardware controls depend on the detected model and backend |
| 3.5 mm analog headsets | Playback and recording through the selected sound card | Hardware identification and battery status require a headset with a compatible USB interface |

## HID access denied

USB detection can succeed even if Linux blocks access to `/dev/hidrawN`. Install `packaging/udev/70-hyperx-control.rules` using `sudo ./scripts/install-udev.sh`, then reconnect the dongle. The rule grants the active local desktop user access to the native driver's USB dongle. On a systemd-logind session, check the device's access permissions with `getfacl /dev/hidrawN`.

## Unknown battery status

Turn the headset on, wait for it to connect, and refresh. The dongle can be present while the headset is disconnected. Close other programs polling the same device if the battery reading keeps timing out.

## Audio or equalizer unavailable

Run `pactl info` to verify that PulseAudio or PipeWire-Pulse is running. PipeWire uses `pw-cli` and `libpipewire-module-filter-chain`. PulseAudio needs the SWH LADSPA package containing `mbeq_1197.so` and support for `module-ladspa-sink`. The app looks for the plugin in standard LADSPA locations and `LADSPA_PATH`.

Select the physical output in **Equalizer**, then enable the filter. Choose a preset or edit the ten gain points and click **Done**. **Cancel** retains the previous curve. **Restore original** resets a modified built-in preset. The equalizer applies to streams routed to its filtered output. Gain compensation can reduce the perceived volume.

If the microphone is missing, open **Audio devices** from **Audio** and select a card profile with both playback and capture. Changing the card profile may interrupt audio.

The filter keeps running after the window closes. Disable it in the app to restore routing. After a forced stop using the LADSPA backend, inspect `pactl list short modules` and `pactl list short sinks`. If a stale HyperX Control filter remains, select your physical output and use `pactl unload-module ID` with the ID of the `module-ladspa-sink` entry whose `sink_name` starts with `hyperx_control_eq_`.

## Selecting a headset

Detected HyperX headsets appear under **Headset**, with a selector when more than one device is present. For headset-specific controls outside the native driver, install HeadsetControl and its permission rules. The controls shown depend on what the installed backend reports.
