use crate::{Observation, Port, Source, SourceRef};
use serde::Deserialize;

#[derive(Deserialize)]
struct Interfaces {
    interfaces: InterfaceList,
}

#[derive(Deserialize)]
struct InterfaceList {
    interface: Vec<Interface>,
}

#[derive(Deserialize)]
struct Interface {
    name: String,
    neighbors: Option<Neighbors>,
}

#[derive(Deserialize)]
struct Neighbors {
    #[serde(default)]
    neighbor: Vec<Neighbor>,
}

#[derive(Deserialize)]
struct Neighbor {
    state: State,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct State {
    system_name: Option<String>,
    port_id: Option<String>,
    port_id_type: Option<String>,
}

/// Read offline OpenConfig LLDP interface-neighbor state. Only observations
/// with a named remote port and system name can identify an endpoint here.
pub fn openconfig_lldp(
    source: &Source,
    local_device: &str,
) -> Result<Vec<Observation>, serde_json::Error> {
    use serde::de::Error;
    if local_device.trim().is_empty() {
        return Err(serde_json::Error::custom(
            "expected the capture's local device identifier",
        ));
    }
    let mut data: serde_json::Value = serde_json::from_str(&source.text)?;
    let mut root = "";
    if let Some(object) = data.as_object_mut() {
        for key in ["openconfig-lldp:lldp", "lldp"] {
            if let Some(inner) = object.remove(key) {
                root = key;
                data = inner;
                break;
            }
        }
    }
    let value: Interfaces = serde_json::from_value(data)?;
    let root_pointer = if root.is_empty() {
        String::new()
    } else {
        format!("/{root}")
    };
    let mut output = Vec::new();
    for (i, interface) in value.interfaces.interface.into_iter().enumerate() {
        for (j, neighbor) in interface
            .neighbors
            .into_iter()
            .flat_map(|list| list.neighbor)
            .enumerate()
        {
            let State {
                system_name: Some(device),
                port_id: Some(port),
                port_id_type: Some(kind),
            } = neighbor.state
            else {
                continue;
            };
            if kind.rsplit(':').next() != Some("INTERFACE_NAME")
                || [&interface.name, &device, &port]
                    .iter()
                    .any(|value| value.trim().is_empty())
            {
                continue;
            }
            output.push(Observation {
                a: Port {
                    device: local_device.into(),
                    interface: interface.name.clone(),
                },
                b: Port {
                    device,
                    interface: port,
                },
                method: "openconfig_lldp".into(),
                reference: SourceRef {
                    source: source.name.clone(),
                    line: None,
                    pointer: Some(format!(
                        "{root_pointer}/interfaces/interface/{i}/neighbors/neighbor/{j}/state"
                    )),
                },
            });
        }
    }
    Ok(output)
}
