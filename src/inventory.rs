use crate::{audio::Endpoint, devices::is_hyperx_headset, worker::Snapshot};

#[derive(Clone, Debug)]
pub struct Headset {
    pub id: String,
    pub name: String,
    pub native_index: Option<usize>,
    pub sink: Option<String>,
    pub source: Option<String>,
}

pub(crate) fn model(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let name = lower
        .split_once("hyperx")
        .map_or(lower.as_str(), |(_, model)| model);
    name.chars().filter(char::is_ascii_alphanumeric).collect()
}

fn entry<'a>(list: &'a mut Vec<Headset>, id: &str, name: &str) -> &'a mut Headset {
    if let Some(index) = list.iter().position(|headset| headset.id == id) {
        return &mut list[index];
    }
    list.push(Headset {
        id: id.into(),
        name: name.into(),
        native_index: None,
        sink: None,
        source: None,
    });
    list.last_mut().unwrap()
}

fn audio_entry<'a>(list: &'a mut Vec<Headset>, endpoint: &Endpoint) -> &'a mut Headset {
    let name = &endpoint.product_name;
    let key = model(name);
    let id = endpoint
        .usb_id
        .clone()
        .unwrap_or_else(|| format!("audio:{key}"));
    if let Some(index) = list.iter().position(|h| h.id == id) {
        return &mut list[index];
    }
    // A Bluetooth endpoint may lack a USB ID. Match it by name only when
    // exactly one entry has that model, never by a partial name.
    if endpoint.usb_id.is_none() {
        let mut matches = list
            .iter()
            .enumerate()
            .filter(|(_, h)| model(&h.name) == key);
        if let Some((index, _)) = matches.next()
            && matches.next().is_none()
        {
            return &mut list[index];
        }
    }
    entry(list, &id, name)
}

pub fn collect(snapshot: &Snapshot) -> Vec<Headset> {
    let mut list = Vec::new();
    for (index, native) in snapshot.native.iter().enumerate() {
        let d = &native.device;
        let id = format!("{:04x}:{:04x}", d.vendor_id, d.product_id);
        entry(&mut list, &id, &d.name)
            .native_index
            .get_or_insert(index);
    }
    for d in &snapshot.devices {
        let id = format!("{:04x}:{:04x}", d.vendor_id, d.product_id);
        if id == "03f0:0b8d"
            && list
                .iter()
                .any(|h| h.native_index.is_some() && model(&h.name) == model(&d.name))
        {
            continue; // Charging interface of the Alpha already represented by its radio receiver.
        }
        entry(&mut list, &id, &d.name);
    }
    for headset in &snapshot.headsets {
        entry(&mut list, &headset.id, &headset.name);
    }
    for (sources, endpoints) in [
        (false, &snapshot.audio.sinks),
        (true, &snapshot.audio.sources),
    ] {
        for endpoint in endpoints
            .iter()
            .filter(|e| is_hyperx_headset(&e.product_name))
        {
            let headset = audio_entry(&mut list, endpoint);
            let target = if sources {
                &mut headset.source
            } else {
                &mut headset.sink
            };
            target.get_or_insert_with(|| endpoint.name.clone());
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio, devices::Device, integrations, worker::NativeState};
    use serde_json::json;

    fn endpoint(name: &str, vid: Option<&str>, pid: Option<&str>) -> Endpoint {
        audio::parse_endpoints(&json!([{
            "index": 1, "name": format!("output.{name}"),
            "description": format!("{name} Stéréo analogique"),
            "properties": {"device.product.name": name, "device.vendor.id": vid, "device.product.id": pid}
        }]), false).pop().unwrap()
    }

    #[test]
    fn cloud_ii_with_audio_only_has_its_own_primary_entry() {
        let mut snapshot = Snapshot::default();
        let cloud_ii = endpoint("HyperX 7.1 Audio", Some("0x0951"), Some("0x16a4"));
        snapshot.audio.sinks.push(cloud_ii.clone());
        let inventory = collect(&snapshot);
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory[0].name, "HyperX Cloud II");
        assert_eq!(inventory[0].sink.as_ref(), Some(&cloud_ii.name));
        assert!(inventory[0].native_index.is_none());
    }

    #[test]
    fn combines_sources_without_mixing_different_headset_models() {
        let mut snapshot = Snapshot::default();
        let alpha = Device {
            name: "HyperX Cloud Alpha Wireless".into(),
            native_alpha: true,
            vendor_id: 0x03f0,
            product_id: 0x098d,
            path: "/dev/hidraw1".into(),
            interface: 3,
            usage_page: 0xff43,
            usage: 0x0202,
        };
        snapshot.native.push(NativeState {
            device: alpha.clone(),
            status: None,
            error: None,
        });
        snapshot.devices.push(alpha);
        snapshot.headsets = integrations::parse_headsets(json!({"devices":[{
            "device": "HyperX Cloud II Wireless", "id_vendor":"0951", "id_product":"1718"
        }]}));
        snapshot.audio.sinks.push(endpoint(
            "HyperX Cloud Alpha Wireless",
            Some("03f0"),
            Some("098d"),
        ));
        snapshot
            .audio
            .sources
            .push(endpoint("HyperX Cloud II Wireless", None, None));
        snapshot
            .audio
            .sinks
            .push(endpoint("HyperX Cloud III S Wireless", None, None));

        let inventory = collect(&snapshot);
        assert_eq!(inventory.len(), 3);
        assert_eq!(inventory[0].native_index, Some(0));
        assert!(inventory[0].source.is_none());
        assert_eq!(inventory[1].id, "0951:1718");
        assert!(inventory[1].source.is_some());
        assert!(inventory[1].sink.is_none());
        assert!(inventory[2].sink.is_some());
    }
}
