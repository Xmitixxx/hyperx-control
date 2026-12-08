//! Native driver for the HP Cloud Alpha Wireless (03f0:098d).
//! Other IDs are inventoried only; a similar name is not a protocol guarantee.
use anyhow::{Context, Result, bail, ensure};
use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};
use std::{
    ffi::CString,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub path: String,
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub native_alpha: bool,
}

pub fn headset_usb_name(id: &str) -> Option<&'static str> {
    match id {
        "0951:16a4" => Some("HyperX Cloud II"),
        "03f0:098d" => Some("HyperX Cloud Alpha Wireless"),
        _ => None,
    }
}

pub fn is_hyperx_headset(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("hyperx")
        && [
            "cloud",
            "flight",
            "stinger",
            "orbit",
            "revolver",
            "amp",
            "7.1 audio",
            "virtual surround sound",
        ]
        .iter()
        .any(|family| name.contains(family))
}

pub fn scan() -> Result<Vec<Device>> {
    let api = HidApi::new().context("Initialisation HID impossible")?;
    let mut list = Vec::new();
    for d in api.device_list() {
        let name = d.product_string().unwrap_or("Périphérique sans nom");
        let native_alpha = d.vendor_id() == 0x03f0
            && d.product_id() == 0x098d
            && d.usage_page() == 0xff43
            && d.usage() == 0x0202;
        let usb_id = format!("{:04x}:{:04x}", d.vendor_id(), d.product_id());
        let name = headset_usb_name(&usb_id).unwrap_or(name);
        if !native_alpha && !is_hyperx_headset(name) {
            continue;
        }
        list.push(Device {
            path: d.path().to_string_lossy().into(),
            name: name.into(),
            vendor_id: d.vendor_id(),
            product_id: d.product_id(),
            interface: d.interface_number(),
            usage_page: d.usage_page(),
            usage: d.usage(),
            native_alpha,
        });
    }
    list.sort_by(|a, b| {
        b.native_alpha
            .cmp(&a.native_alpha)
            .then(a.path.cmp(&b.path))
    });
    Ok(list)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlphaStatus {
    pub connected: Option<bool>,
    pub battery: Option<u8>,
    pub battery_raw: Option<Vec<u8>>,
    pub charging: Option<bool>,
    pub sidetone_enabled: Option<bool>,
    pub sidetone_level: Option<u8>,
    pub sleep_minutes: Option<u8>,
    pub voice_prompts: Option<bool>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
}

pub fn packet(command: u8, value: u8) -> [u8; 31] {
    let mut bytes = [0; 31];
    bytes[..4].copy_from_slice(&[0x21, 0xbb, command, value]);
    bytes
}

impl AlphaStatus {
    /// Returns the response code only for a complete vendor report.
    pub fn ingest(&mut self, data: &[u8]) -> Option<u8> {
        if data.len() < 4 || data[0..2] != [0x21, 0xbb] {
            return None;
        }
        let value = data[3];
        match data[2] {
            0x03 | 0x24 if matches!(value, 1 | 2) => {
                self.connected = Some(value == 2);
                if value == 1 {
                    *self = Self {
                        connected: Some(false),
                        ..Self::default()
                    };
                }
            }
            0x0b | 0x25 => {
                self.battery_raw = Some(data.to_vec());
                // Byte 3 is the percentage, including reports with additional
                // telemetry. The observed 1% was confirmed in NGENUITY on
                // the same Cloud Alpha Wireless. Trailing fields are retained
                // for diagnostics, without guessing their meaning.
                self.battery = (value <= 100).then_some(value);
            }
            0x0c | 0x26 if value <= 1 => self.charging = Some(value == 1),
            0x05 | 0x10 | 0x22 if value <= 1 => self.sidetone_enabled = Some(value == 1),
            0x06 | 0x11 if value <= 128 => self.sidetone_level = Some(value),
            0x07 | 0x12 => self.sleep_minutes = Some(value),
            0x09 | 0x13 if value <= 1 => self.voice_prompts = Some(value == 1),
            0x0a | 0x15 | 0x23 if value <= 1 => self.mic_muted = Some(value == 1),
            0x08 | 0x20 if value <= 1 => self.mic_attached = Some(value == 1),
            _ => return None,
        }
        Some(data[2])
    }
}

pub trait Transport {
    fn write(&self, bytes: &[u8]) -> Result<usize>;
    fn read(&self, bytes: &mut [u8], timeout_ms: i32) -> Result<usize>;
}

impl Transport for HidDevice {
    fn write(&self, bytes: &[u8]) -> Result<usize> {
        Ok(HidDevice::write(self, bytes)?)
    }
    fn read(&self, bytes: &mut [u8], timeout_ms: i32) -> Result<usize> {
        Ok(self.read_timeout(bytes, timeout_ms)?)
    }
}

pub struct Alpha<T: Transport = HidDevice> {
    io: T,
    pub status: AlphaStatus,
}

impl Alpha {
    pub fn open(path: &str) -> Result<Self> {
        // Validate the enumerated identity and endpoint even for CLI-supplied paths.
        let device = scan()?
            .into_iter()
            .find(|d| d.path == path && d.native_alpha)
            .context(
                "Ce chemin ne correspond pas à l'interface native Cloud Alpha Wireless 03f0:098d.",
            )?;
        let api = HidApi::new()?;
        let io = api.open_path(&CString::new(device.path)?)
            .context("Accès HID refusé ou périphérique retiré. Installez packaging/udev/70-hyperx-control.rules, puis rebranchez le dongle.")?;
        Ok(Self {
            io,
            status: AlphaStatus::default(),
        })
    }
}

#[derive(Clone, Debug)]
pub enum AlphaSetting {
    Sidetone(u8),
    Sleep(u8),
    VoicePrompts(bool),
}

impl<T: Transport> Alpha<T> {
    fn send(&self, command: u8, value: u8) -> Result<()> {
        let bytes = packet(command, value);
        ensure!(
            self.io.write(&bytes)? == bytes.len(),
            "Écriture HID incomplète."
        );
        Ok(())
    }

    fn query(&mut self, command: u8, replies: &[u8]) -> Result<()> {
        self.send(command, 0)?;
        let until = Instant::now() + Duration::from_millis(650);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let mut data = [0; 256];
            let len = self.io.read(&mut data, left.as_millis().max(1) as i32)?;
            if len == 0 {
                break;
            }
            if self
                .status
                .ingest(&data[..len])
                .is_some_and(|code| replies.contains(&code))
            {
                return Ok(());
            }
        }
        bail!("Le casque n'a pas répondu à la commande 0x{command:02x}.");
    }

    pub fn refresh(&mut self) -> Result<AlphaStatus> {
        self.status = AlphaStatus::default();
        self.query(0x03, &[0x03, 0x24])?;
        if self.status.connected != Some(true) {
            return Ok(self.status.clone());
        }
        // Optional state may be unavailable on some firmware versions. Never substitute
        // a saved preference for a missing hardware response.
        for (command, replies) in [
            (0x0b, &[0x0b, 0x25][..]),
            (0x0c, &[0x0c, 0x26][..]),
            (0x05, &[0x05, 0x22][..]),
            (0x06, &[0x06][..]),
            (0x07, &[0x07][..]),
            (0x09, &[0x09][..]),
            (0x0a, &[0x0a, 0x23][..]),
            (0x08, &[0x08, 0x20][..]),
        ] {
            let _ = self.query(command, replies);
        }
        if self.status.connected != Some(true) {
            self.status = AlphaStatus {
                connected: Some(false),
                ..Default::default()
            };
        }
        Ok(self.status.clone())
    }

    pub fn set(&mut self, setting: AlphaSetting) -> Result<()> {
        // Obtain fresh connection status before a write; cached battery is insufficient.
        self.query(0x03, &[0x03, 0x24])?;
        ensure!(
            self.status.connected == Some(true),
            "Allumez et connectez le casque."
        );
        match setting {
            AlphaSetting::Sidetone(level) => {
                ensure!(level <= 128, "Retour micro : 0 à 128.");
                self.send(0x10, u8::from(level > 0))?;
                if level > 0 {
                    self.send(0x11, level)?;
                }
                self.query(0x05, &[0x05, 0x22])?;
                ensure!(
                    self.status.sidetone_enabled == Some(level > 0),
                    "Le casque n'a pas confirmé le retour micro."
                );
                if level > 0 {
                    self.query(0x06, &[0x06])?;
                    ensure!(
                        self.status.sidetone_level == Some(level),
                        "Le casque n'a pas confirmé le niveau du retour micro."
                    );
                }
            }
            AlphaSetting::Sleep(minutes) => {
                ensure!(
                    matches!(minutes, 0 | 10 | 20 | 30),
                    "Veille : 0, 10, 20 ou 30 minutes."
                );
                self.send(0x12, minutes)?;
                self.query(0x07, &[0x07])?;
                ensure!(
                    self.status.sleep_minutes == Some(minutes),
                    "Veille non confirmée par le casque."
                );
            }
            AlphaSetting::VoicePrompts(enabled) => {
                self.send(0x13, u8::from(enabled))?;
                self.query(0x09, &[0x09])?;
                ensure!(
                    self.status.voice_prompts == Some(enabled),
                    "Annonces vocales non confirmées par le casque."
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory_only_includes_headsets() {
        assert!(is_hyperx_headset("HP, Inc HyperX Cloud Alpha Wireless"));
        assert!(is_hyperx_headset("Kingston HyperX Flight"));
        for name in [
            "HyperX Alloy Origins",
            "HyperX Pulsefire Haste",
            "HyperX QuadCast S",
            "Other Cloud headset",
        ] {
            assert!(!is_hyperx_headset(name));
        }
    }
    use std::{cell::RefCell, collections::VecDeque};
    struct Mock {
        reads: RefCell<VecDeque<Vec<u8>>>,
        writes: RefCell<Vec<Vec<u8>>>,
    }
    impl Transport for Mock {
        fn write(&self, b: &[u8]) -> Result<usize> {
            self.writes.borrow_mut().push(b.to_vec());
            Ok(b.len())
        }
        fn read(&self, b: &mut [u8], _: i32) -> Result<usize> {
            let Some(v) = self.reads.borrow_mut().pop_front() else {
                return Ok(0);
            };
            b[..v.len()].copy_from_slice(&v);
            Ok(v.len())
        }
    }
    #[test]
    fn rejects_bad_reports_and_clears_disconnected_battery() {
        let mut s = AlphaStatus::default();
        for data in [&[][..], &[0x21, 0xbb, 0x0b][..], &[0, 0, 0x0b, 70][..]] {
            assert!(s.ingest(data).is_none());
        }
        s.ingest(&packet(0x25, 82));
        assert_eq!(s.battery, Some(82));
        s.ingest(&packet(0x24, 1));
        assert_eq!(s.battery, None);
        assert_eq!(s.connected, Some(false));
    }
    #[test]
    fn extended_battery_report_matches_ngenuity_and_charge_is_independent() {
        let mut s = AlphaStatus::default();
        s.ingest(&packet(0x0b, 80));
        let mut extended = packet(0x0b, 1);
        extended[4..7].copy_from_slice(&[0x0d, 0x0d, 0x01]);
        s.ingest(&extended);
        assert_eq!(s.battery, Some(1));
        assert_eq!(s.battery_raw, Some(extended.to_vec()));
        s.ingest(&packet(0x0c, 1));
        assert_eq!(s.charging, Some(true));
        assert_eq!(s.battery, Some(1));
        s.ingest(&packet(0x0c, 0));
        assert_eq!(s.charging, Some(false));
        assert_eq!(s.battery, Some(1));
        s.ingest(&packet(0x0b, 255));
        assert_eq!(s.battery, None);
    }
    #[test]
    fn interleaved_events_do_not_count_as_query_reply() {
        let io = Mock {
            reads: RefCell::new(VecDeque::from([
                packet(0x23, 1).to_vec(),
                packet(0x03, 2).to_vec(),
                packet(0x09, 1).to_vec(),
            ])),
            writes: RefCell::new(vec![]),
        };
        let mut a = Alpha {
            io,
            status: AlphaStatus::default(),
        };
        a.set(AlphaSetting::VoicePrompts(true)).unwrap();
        assert_eq!(a.status.mic_muted, Some(true));
        assert_eq!(
            a.io.writes.borrow().as_slice(),
            &[packet(0x03, 0), packet(0x13, 1), packet(0x09, 0)]
        );
    }
    #[test]
    fn offline_and_missing_ack_fail_instead_of_reporting_success() {
        let io = Mock {
            reads: RefCell::new(VecDeque::from([packet(0x03, 1).to_vec()])),
            writes: RefCell::new(vec![]),
        };
        let mut a = Alpha {
            io,
            status: AlphaStatus::default(),
        };
        assert!(a.set(AlphaSetting::Sleep(10)).is_err());
        assert_eq!(a.io.writes.borrow().len(), 1);
        a.io.reads.borrow_mut().push_back(packet(0x03, 2).to_vec());
        assert!(a.set(AlphaSetting::Sleep(10)).is_err());
    }
}
