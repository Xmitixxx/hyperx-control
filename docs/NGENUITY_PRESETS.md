# Cloud Alpha Wireless NGENUITY presets

The seven curves were measured from user-provided screenshots. Gains are rounded to 0.1 dB, with estimated precision of ±0.2 dB.

Balanced boosts 1 and 4 kHz. Use the flat curve for zero gain across all bands. You can save local changes to built-in presets and use **Restore original** to return to the values below.

| Preset | 32 Hz | 64 Hz | 125 Hz | 250 Hz | 500 Hz | 1 kHz | 2 kHz | 4 kHz | 8 kHz | 16 kHz |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Balanced | 0 | 0 | 0 | 0 | 0 | +4.4 | 0 | +4.4 | 0 | 0 |
| Bass Boost | +4.1 | +4.1 | +1.8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Bass Cut | -3.8 | -3.8 | -1.6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Treble Boost | 0 | 0 | 0 | 0 | 0 | 0 | +1.9 | +4.6 | +4.7 | +2.3 |
| Treble Cut | 0 | 0 | 0 | 0 | 0 | 0 | -2.1 | -4.9 | -4.9 | -2.5 |
| Voice Chat | -8.5 | -4.5 | -1.1 | +4.0 | +7.2 | +10.0 | +5.7 | +1.4 | -7.5 | -8.9 |
| Gaming | +1.1 | -1.5 | -1.5 | +0.9 | +2.0 | +3.4 | +4.3 | +2.5 | 0 | -2.8 |

All gains are in dB. The values used by the app are defined in `NGENUITY_PRESETS` in `src/config.rs`.

## Measurement method

The grid is 138 pixels high, spanning +10 to −10 dB, or 6.9 pixels per dB. The center line represents 0 dB. For each of the ten points, the gain is the vertical distance from the center line to the center of the white marker, divided by 6.9 and rounded to one decimal place. The Voice Chat peak at 1 kHz is capped at +10 dB.

PipeWire applies the gains through built-in filters. The PulseAudio backend interpolates them onto the 15-band LADSPA plugin. Gain compensation provides headroom for boosts. The screenshots supply approximate gains, while the actual filter response depends on the Linux audio backend.

## Source screenshots

These hashes identify the screenshots used to measure the curves.

| Screenshot | SHA-256 |
| --- | --- |
| balanced.png | `b2921ccbec4a8a0fedd59608c331161d14b9a929ba36bc1b26b9f18e3d512418` |
| bassboost.png | `79b085c82892e670ab7efe43af509efba492224abc7f71dd4f0fc8ac59e0a29f` |
| basscut.png | `50375ed125b230b5f778d7968d9df70f83a5735f3baa8317f4d4ff674080149a` |
| trebleboost.png | `48f244e14448b58d859207cf33befb5725cc8ecb77b3ecd328d047922a732c45` |
| treblecut.png | `954bc57ae0931c2a5b359e8a97eff1feeba9d4b4b36a30df876872c83c0f4f37` |
| voicechat.png | `b76982ffaacea597810b46501fba73c0129866b1980031641bbf62e26686ae5f` |
| gaming.png | `6728743733096ea4549f574205046afb8c538c03211f48bdac20ad3a3dbd72ce` |
