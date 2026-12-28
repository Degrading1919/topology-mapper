//! Rules consume only tokens already scoped to one interface. No raw-line
//! matching, and no search across unrelated sections of a configuration.
use super::{address, attribute};
use crate::model::{Diagnostic, Interface, SourceRef};

#[derive(Clone, Copy)]
pub(super) enum Field {
    Address,
    ExactAddress,
    AddressWithMask,
    AddressWithLengthOrMask,
    Vrf,
    Vlan(&'static str),
    VlanWithOptions(&'static str),
    Scalar(&'static str),
}
use Field::*;

pub(super) type Rules = &'static [(&'static [&'static str], Field)];

pub(super) const IOS: Rules = &[
    (&["ip", "address"], AddressWithMask),
    (&["ipv4", "address"], AddressWithMask),
    (&["ipv6", "address"], Address),
    (&["vrf", "member"], Vrf),
    (&["vrf", "forwarding"], Vrf),
    (&["ip", "vrf", "forwarding"], Vrf),
    (&["vrf"], Vrf),
    (&["encapsulation", "dot1q"], VlanWithOptions("dot1q")),
    (&["switchport", "mode"], Scalar("switchport_mode")),
    (&["switchport", "access", "vlan"], Vlan("access_vlan")),
    (
        &["switchport", "trunk", "native", "vlan"],
        Vlan("native_vlan"),
    ),
    (&["mtu"], Scalar("mtu")),
];
pub(super) const JUNOS: Rules = &[
    (&["family", "inet", "address"], Address),
    (&["family", "inet6", "address"], Address),
    (&["vlan-id"], Vlan("dot1q")),
    (
        &["family", "ethernet-switching", "interface-mode"],
        Scalar("switchport_mode"),
    ),
    (
        &["family", "ethernet-switching", "port-mode"],
        Scalar("switchport_mode"),
    ),
    (&["mtu"], Scalar("mtu")),
];
pub(super) const VRP: Rules = &[
    (&["ip", "address"], AddressWithLengthOrMask),
    (&["ipv6", "address"], AddressWithLengthOrMask),
    (&["ip", "binding", "vpn-instance"], Vrf),
    (&["port", "link-type"], Scalar("switchport_mode")),
    (&["port", "default", "vlan"], Vlan("access_vlan")),
    (&["dot1q", "termination", "vid"], Vlan("dot1q")),
    (&["vlan-type", "dot1q"], Vlan("dot1q")),
    (&["mtu"], Scalar("mtu")),
];
pub(super) const PANOS: Rules = &[
    (&["ip"], ExactAddress),
    (&["ipv6", "address"], Address),
    (&["tag"], Vlan("dot1q")),
    (&["aggregate-group"], Scalar("aggregate_group")),
    (&["mtu"], Scalar("mtu")),
];
pub(super) const ROUTEROS: Rules = &[
    (&["default-name"], Scalar("factory_name")),
    (&["interface"], Scalar("parent")),
    (&["vlan-id"], Vlan("dot1q")),
    (&["slaves"], Scalar("bond_members")),
    (&["vlan-filtering"], Scalar("vlan_filtering")),
    (&["mtu"], Scalar("mtu")),
];
pub(super) const FORTIOS: Rules = &[
    (&["type"], Scalar("interface_kind")),
    (&["interface"], Scalar("parent")),
    (&["vlanid"], Vlan("dot1q")),
    (&["role"], Scalar("interface_role")),
    (&["vdom"], Scalar("vdom")),
    (&["secondary-IP"], Scalar("secondary_enabled")),
    (&["mtu"], Scalar("mtu")),
];

pub(super) fn apply(
    rules: Rules,
    port: &mut Interface,
    words: &[&str],
    r: &SourceRef,
    d: &mut Vec<Diagnostic>,
) -> bool {
    for &(path, field) in rules {
        let Some([value, rest @ ..]) = words.get(path.len()..) else {
            continue;
        };
        // Fold command keywords only. Preserve case in all arguments.
        if value.is_empty()
            || !path
                .iter()
                .zip(words)
                .all(|(keyword, token)| keyword.eq_ignore_ascii_case(token))
        {
            continue;
        }
        if !rest.is_empty()
            && !matches!(
                field,
                Address | AddressWithMask | AddressWithLengthOrMask | VlanWithOptions(_)
            )
        {
            continue;
        }
        match field {
            Address | ExactAddress => address(port, value, None, r, d),
            AddressWithLengthOrMask if rest.first().is_some_and(|v| v.parse::<u8>().is_ok()) => {
                address(port, &format!("{value}/{}", rest[0]), None, r, d)
            }
            AddressWithLengthOrMask | AddressWithMask => {
                address(port, value, rest.first().copied(), r, d)
            }
            Vrf => {
                port.vrf = (*value).into();
                attribute(port, "vrf", value, r);
            }
            Vlan(key) | VlanWithOptions(key) => {
                if let Ok(id @ 1..=4094) = value.parse::<u16>() {
                    if key == "dot1q" {
                        port.attributes.remove("invalid_dot1q");
                    }
                    attribute(port, key, &id.to_string(), r);
                } else {
                    port.attributes.remove(key);
                    if key == "dot1q" {
                        attribute(port, "invalid_dot1q", "true", r);
                    }
                    d.push(Diagnostic::new(
                        "invalid_vlan",
                        "Expected a single VLAN ID from 1 through 4094.",
                        vec![r.clone()],
                    ));
                }
            }
            Scalar(key) => attribute(port, key, value, r),
        }
        return true;
    }
    false
}
