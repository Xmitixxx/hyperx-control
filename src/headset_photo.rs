use crate::inventory::{Headset, model};

macro_rules! asset {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!("../packaging/assets/", $name, ".png")),
        )
    };
}

pub fn for_headset(headset: &Headset) -> Option<(&'static str, &'static [u8])> {
    let name = model(&headset.name);
    let name = ["gamingheadset", "gamingheadphones", "headset", "stereo"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(&name);
    let name = match headset.id.as_str() {
        "03f0:098d" | "03f0:0b8d" => "cloudalphawireless",
        "03f0:08be" | "03f0:0abe" => "cloudalpha2wireless",
        "0951:16ed" => "cloudalphas",
        "0951:1718" | "03f0:0696" | "03f0:018b" => "cloudiiwireless",
        "03f0:089d" | "03f0:03cc" => "cloudiii",
        _ => name,
    };
    Some(match name {
        "cloudiii" | "cloud3" | "cloudiiiwired" | "cloud3wired" | "cloudiiifilaire" => {
            asset!("cloud-iii")
        }
        "cloudiiiwireless" | "cloud3wireless" => asset!("cloud-iii-wireless"),
        "cloudiiiswireless" | "cloud3swireless" => asset!("cloud-iii-s-wireless"),
        "cloudalpha2wireless" | "cloudalpha2" => asset!("cloud-alpha-2-wireless"),
        "cloudalphaair" => asset!("cloud-alpha-air"),
        "cloudalphawireless" => asset!("cloud-alpha-wireless"),
        "cloudalphas" => asset!("cloud-alpha-s"),
        "cloudflight2wireless" | "cloudflight2" => asset!("cloud-flight-2-wireless"),
        "cloudflights" | "cloudflightswireless" => asset!("cloud-flight-s"),
        "cloudiiwireless"
        | "cloudiiwirelessdts"
        | "cloudiiwirelesskingston"
        | "cloud2wireless"
        | "cloud2wirelessdts" => asset!("cloud-ii-wireless"),
        "cloudiicorewireless" | "cloud2corewireless" => asset!("cloud-ii-core-wireless"),
        "cloudstingers" => asset!("cloud-stinger-s"),
        "cloudstinger2wireless" => asset!("cloud-stinger-2-wireless"),
        "cloudstingercore71" => asset!("cloud-stinger-core-71"),
        "cloudstingercorewireless71" | "cloudstingercore71wireless" => {
            asset!("cloud-stinger-core-wireless-71")
        }
        "cloudxstinger3wireless" | "cloudxstinger3wirelessxbox" => {
            asset!("cloudx-stinger-3-wireless")
        }
        "cloudmixbuds" => asset!("cloud-mix-buds"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn requested_models_have_decodable_photos_and_keep_their_variants() {
        let models = [
            "Cloud III (filaire)",
            "Cloud III Wireless",
            "Cloud III S Wireless",
            "Cloud Alpha 2 Wireless",
            "Cloud Alpha Air",
            "Cloud Alpha Wireless",
            "Cloud Alpha S",
            "Cloud Flight 2 Wireless",
            "Cloud Flight S",
            "Cloud II Wireless",
            "Cloud II Wireless DTS",
            "Cloud II Core Wireless",
            "Cloud Stinger S",
            "Cloud Stinger 2 Wireless",
            "Cloud Stinger Core + 7.1",
            "Cloud Stinger Core Wireless + 7.1",
            "CloudX Stinger 3 Wireless",
            "Cloud MIX Buds",
        ];
        let mut keys = BTreeSet::new();
        let mut headset = Headset {
            id: "audio:test".into(),
            name: String::new(),
            native_index: None,
            sink: None,
            source: None,
        };
        for name in models {
            headset.name = format!("HP, Inc HyperX {name}");
            let (key, bytes) =
                for_headset(&headset).unwrap_or_else(|| panic!("missing photo for {name}"));
            assert!(keys.insert(key) || name == "Cloud II Wireless DTS");
            assert!(
                image::load_from_memory(bytes).is_ok(),
                "invalid photo for {name}"
            );
        }
        headset.name = "HyperX Cloud MIX Buds 2".into();
        assert!(for_headset(&headset).is_none());
    }
}
