use super::*;

fn member_names(words: &[&str]) -> Option<Vec<String>> {
    match words {
        [kind, start, "to", end] => {
            let (left, a) = start.rsplit_once('/')?;
            let (right, b) = end.rsplit_once('/')?;
            let (a, b) = (a.parse::<u16>().ok()?, b.parse::<u16>().ok()?);
            if left != right || b < a || b - a > 255 {
                return None;
            }
            Some((a..=b).map(|i| format!("{kind}{left}/{i}")).collect())
        }
        [kind, number] => Some(vec![format!("{kind}{number}")]),
        [name] => Some(vec![name.to_string()]),
        _ => None,
    }
}

pub(super) fn parse(src: &Source, dev: &mut Device, d: &mut Vec<Diagnostic>) {
    let (mut port, mut vpn, mut bgp) = (None::<String>, "", None);
    let mut bgp_ctx = "";
    let mut routes = BTreeMap::new();
    for (i, line) in src.text.lines().enumerate() {
        let r = src.at(i + 1);
        let words = line.split_whitespace().collect::<Vec<_>>();
        let w = words.as_slice();
        if w.is_empty() || line.trim_start().starts_with('!') {
            continue;
        }
        let command = w.strip_prefix(&["undo"]).unwrap_or(w);
        let member = port.is_some()
            && matches!(
                command,
                ["ip" | "ipv6", "address" | "binding", ..]
                    | [
                        "port"
                            | "trunkport"
                            | "eth-trunk"
                            | "shutdown"
                            | "mode"
                            | "dot1q"
                            | "vlan-type"
                            | "source"
                            | "destination"
                            | "tunnel-protocol"
                            | "gre",
                        ..
                    ]
            );
        if (!line.starts_with(char::is_whitespace) && !member)
            || matches!(w, ["quit" | "return" | "exit"])
        {
            (port, vpn, bgp, bgp_ctx) = (None, "", None, "");
        }
        match w {
            ["sysname", name] => hostname(dev, name, &r),
            ["interface", name, rest @ ..] => {
                let id = match rest {
                    [idx, ..] if idx.starts_with(|c: char| c.is_ascii_digit()) => {
                        format!("{name}{idx}")
                    }
                    _ => name.to_string(),
                };
                let p = interface(dev, &id, &r);
                if let Some(v) = id.to_ascii_lowercase().strip_prefix("vlanif") {
                    attribute(p, "svi_vlan", v, &r)
                }
                if let Some((parent, _)) = id.split_once('.') {
                    attribute(p, "parent", parent, &r);
                }
                port = Some(id)
            }
            ["ip", "vpn-instance", name] => vpn = name,
            ["vpn-target", rt, how] if !vpn.is_empty() => route_target(
                dev,
                vpn,
                match *how {
                    "export-extcommunity" => "export",
                    "import-extcommunity" => "import",
                    "both" => "both",
                    _ => {
                        warn(d, "vrp_target", &r);
                        continue;
                    }
                },
                rt,
                r,
            ),
            ["ip", "route-static", tail @ ..] | ["undo", "ip", "route-static", tail @ ..] => {
                let (v, t) = match tail {
                    ["vpn-instance", v, t @ ..] => (*v, t),
                    _ => ("", tail),
                };
                if let [ip, mask, next, ..] = t
                    && let Some(prefix) = cidr(ip, Some(mask))
                {
                    let key = (v, prefix, *next);
                    if w[0] == "undo" {
                        routes.remove(&key);
                    } else {
                        routes.insert(key, r);
                    }
                } else {
                    warn(d, "vrp_route", &r)
                }
            }
            ["bgp", local, ..] => bgp = asn(local).map(|n| (n, r)),
            ["ipv4-family" | "ipv6-family", "vpn-instance", v] => bgp_ctx = v,
            ["ipv4-family" | "ipv6-family", "unicast"] => bgp_ctx = "",
            ["peer", neighbor, "as-number", remote] => {
                if let Some((local_as, start)) = &bgp
                    && let Some(ip) = fixed(neighbor)
                    && let Some(remote) = asn(remote)
                {
                    dev.peers.push(Peer {
                        local_as: *local_as,
                        remote_as: Some(remote),
                        neighbor: ip,
                        vrf: bgp_ctx.into(),
                        local_source: None,
                        disabled: false,
                        references: vec![start.clone(), r],
                    })
                } else {
                    warn(d, "vrp_bgp_peer", &r)
                }
            }
            ["trunkport", members @ ..] | ["undo", "trunkport", members @ ..] if port.is_some() => {
                let trunk = interface_key(port.as_deref().unwrap());
                if let Some(n) = trunk.strip_prefix("eth-trunk")
                    && let Some(names) = member_names(members)
                {
                    for name in names {
                        let p = interface(dev, &name, &r);
                        if w[0] == "undo" {
                            if p.attributes.get("eth_trunk").is_some_and(|f| f.value == n) {
                                p.attributes.remove("eth_trunk");
                            }
                        } else {
                            attribute(p, "eth_trunk", n, &r)
                        }
                    }
                } else {
                    warn(d, "vrp_trunk_range", &r)
                }
            }
            _ if port.is_some() => {
                let p = interface(dev, port.as_deref().unwrap(), &r);
                match w {
                    ["ip" | "ipv6", "address", ip, mask @ ..] => {
                        if let Some(len) = mask.first().filter(|len| len.parse::<u8>().is_ok()) {
                            address(p, &format!("{ip}/{len}"), None, &r, d)
                        } else {
                            address(p, ip, mask.first().copied(), &r, d)
                        }
                    }
                    ["shutdown"] => p.disabled = true,
                    ["undo", "shutdown"] => p.disabled = false,
                    ["ip", "binding", "vpn-instance", v] => context(p, v, &r),
                    ["port", "link-type", m] => attribute(p, "switchport_mode", m, &r),
                    ["port", "default", "vlan", v] => attribute(p, "access_vlan", v, &r),
                    ["port", "trunk", "allow-pass", "vlan", vs @ ..] => {
                        attribute(p, &format!("trunk_allowed:{}", i + 1), &vs.join(" "), &r)
                    }
                    ["dot1q", "termination", "vid", v] | ["vlan-type", "dot1q", v] => {
                        attribute(p, "dot1q", v, &r)
                    }
                    ["eth-trunk", n] => attribute(p, "eth_trunk", n, &r),
                    [
                        "mode",
                        mode @ ("lacp-static" | "lacp-dynamic" | "manual"),
                        ..,
                    ] => attribute(p, "bundle_mode", mode, &r),
                    ["ospf", "enable", _, "area", area] => attribute(p, "ospf_area", area, &r),
                    ["mpls", "ldp"] => attribute(p, "mpls", "enabled", &r),
                    ["tunnel-protocol", "gre"] => attribute(p, "tunnel_mode", "gre ip", &r),
                    ["source", v] if p.name.to_ascii_lowercase().starts_with("tunnel") => {
                        attribute(p, "tunnel_source", v, &r)
                    }
                    ["destination", v] if p.name.to_ascii_lowercase().starts_with("tunnel") => {
                        target(p, v, &r)
                    }
                    ["gre", "key", key] => attribute(p, "tunnel_key", key, &r),
                    ["tunnel-protocol", ..] => {
                        p.disabled = true;
                        warn(d, "unsupported_tunnel_mode", &r)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    for ((v, prefix, next), r) in routes {
        route(dev, v, &prefix, next, &r)
    }
    source_context(dev)
}
