use super::*;

struct Row {
    menu: String,
    fields: BTreeMap<String, String>,
    r: SourceRef,
}
impl Row {
    fn get(&self, k: &str) -> &str {
        self.fields.get(k).map_or("", String::as_str)
    }
    fn off(&self) -> bool {
        matches!(self.get("disabled"), "true" | "yes")
    }
}

fn rows(src: &Source, d: &mut Vec<Diagnostic>) -> Vec<Row> {
    let mut menu = String::new();
    let mut out = vec![];
    let mut buf = String::new();
    let mut start = 0;
    let mut script_depth = 0usize;
    for (i, raw) in src.text.lines().enumerate() {
        let line = raw.trim();
        if buf.is_empty() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            start = i + 1;
        }
        if let Some(cont) = line.strip_suffix('\\') {
            buf.push_str(cont);
            continue;
        }
        buf.push_str(line);
        let r = src.at(start);
        // Multiline script bodies may themselves contain valid export
        // commands. They are not declarations in the current configuration.
        let nested = script_depth > 0;
        let (mut escaped, mut quoted) = (false, false);
        for c in buf.chars() {
            if escaped {
                escaped = false;
                continue;
            }
            match c {
                '\\' => escaped = true,
                '"' => quoted = !quoted,
                '{' if !quoted => script_depth += 1,
                '}' if !quoted => script_depth = script_depth.saturating_sub(1),
                '#' if !quoted => break,
                _ => {}
            }
        }
        if nested || script_depth > 0 {
            if !nested {
                warn(d, "routeros_script", &r)
            }
            buf.clear();
            continue;
        }
        let parsed = split(&buf);
        buf.clear();
        let Some(tokens) = parsed else {
            warn(d, "routeros_quotes", &r);
            continue;
        };
        let verb = tokens
            .iter()
            .position(|w| matches!(w.as_str(), "add" | "set" | "remove" | "disable" | "enable"));
        if tokens.first().is_some_and(|t| t.starts_with('/')) {
            menu = tokens[..verb.unwrap_or(tokens.len())]
                .join(" ")
                .trim_start_matches('/')
                .replace('/', " ");
        }
        let Some(v) = verb else { continue };
        if v != 0 && !tokens[0].starts_with('/') {
            continue;
        }
        if !matches!(tokens[v].as_str(), "add" | "set") {
            warn(d, "routeros_edit", &r);
            continue;
        }
        let mut fields = BTreeMap::new();
        for token in &tokens[v + 1..] {
            if token.starts_with('#') {
                break;
            }
            if let Some((k, value)) = token.split_once('=') {
                fields.insert(k.to_string(), value.to_string());
            } else if token == "blackhole" {
                fields.insert("blackhole".into(), "yes".into());
            }
        }
        out.push(Row {
            menu: menu.clone(),
            fields,
            r,
        });
    }
    if !buf.is_empty() {
        warn(d, "routeros_continuation", &src.at(start))
    }
    out
}

pub(super) fn parse(src: &Source, dev: &mut Device, d: &mut Vec<Diagnostic>) {
    let rows = rows(src, d);
    let mut instances = BTreeMap::new();
    let mut policies = BTreeMap::<&str, Vec<&Row>>::new();
    for row in &rows {
        let g = |k| row.get(k);
        let r = &row.r;
        match row.menu.as_str() {
            "system identity" if !g("name").is_empty() => hostname(dev, g("name"), r),
            "interface ethernet"
            | "interface bridge"
            | "interface vlan"
            | "interface bonding"
            | "interface gre"
            | "interface wireguard"
            | "interface loopback" => {
                let name = if g("name").is_empty() {
                    g("default-name")
                } else {
                    g("name")
                };
                if name.is_empty() {
                    warn(d, "routeros_interface_name", r);
                    continue;
                }
                let p = interface(dev, name, r);
                p.disabled = row.off();
                attribute(p, "interface_kind", &row.menu["interface ".len()..], r);
                for (k, attr) in [
                    ("default-name", "factory_name"),
                    ("interface", "parent"),
                    ("vlan-id", "dot1q"),
                    ("slaves", "bond_members"),
                    ("vlan-filtering", "vlan_filtering"),
                    ("mtu", "mtu"),
                ] {
                    if !g(k).is_empty() {
                        attribute(p, attr, g(k), r)
                    }
                }
                if row.menu == "interface gre" {
                    attribute(p, "tunnel_mode", "gre ip", r);
                    if let Some(ip) = fixed(g("local-address")) {
                        attribute(p, "tunnel_source", &ip.to_string(), r)
                    }
                    target(p, g("remote-address"), r);
                    if !g("ipsec-secret").is_empty() {
                        attribute(p, "ipsec", "configured", r)
                    }
                }
            }
            "ip address" | "ipv6 address" if !row.off() && !g("interface").is_empty() => {
                let p = interface(dev, g("interface"), r);
                let value = g("address");
                if value.parse::<Ipv4Addr>().is_ok() && g("network") == value {
                    address(p, &format!("{value}/32"), None, r, d);
                } else {
                    address(p, value, None, r, d);
                }
            }
            "ip dhcp-client" | "ip dhcp-server" if !row.off() && !g("interface").is_empty() => {
                let p = interface(dev, g("interface"), r);
                let role = if row.menu == "ip dhcp-client" {
                    "client"
                } else {
                    "server"
                };
                attribute(p, "dhcp_role", role, r);
                if !g("address-pool").is_empty() {
                    attribute(p, "dhcp_pool", g("address-pool"), r)
                }
            }
            "interface bridge port"
                if !row.off() && !g("interface").is_empty() && !g("bridge").is_empty() =>
            {
                let p = interface(dev, g("interface"), r);
                attribute(p, "bridge", g("bridge"), r);
                if !g("pvid").is_empty() {
                    attribute(p, "pvid", g("pvid"), r)
                }
            }
            "interface bridge vlan" if !row.off() && !g("bridge").is_empty() => {
                let p = interface(dev, g("bridge"), r);
                for k in ["vlan-ids", "tagged", "untagged"] {
                    if !g(k).is_empty() {
                        attribute(p, &format!("bridge_{k}:{}", r.line.unwrap()), g(k), r)
                    }
                }
            }
            "ip route" | "ipv6 route" if !row.off() => {
                let v = match g("routing-table") {
                    "main" => "",
                    v => v,
                };
                let next = if g("type") == "blackhole" || g("blackhole") == "yes" {
                    "Null0"
                } else {
                    g("gateway")
                };
                if let Some(prefix) = cidr(g("dst-address"), None)
                    && !next.is_empty()
                {
                    route(dev, v, &prefix, next, r)
                } else {
                    warn(d, "routeros_route", r)
                }
            }
            "routing bgp instance" | "routing bgp template" => {
                instances.insert(g("name"), row);
            }
            "ip ipsec policy"
                if !row.off()
                    && !g("peer").is_empty()
                    && !matches!(g("template"), "yes" | "true")
                    && matches!(g("action"), "" | "encrypt") =>
            {
                policies.entry(g("peer")).or_default().push(row)
            }
            "interface wireguard peers" | "ip firewall nat" | "ip firewall filter" => {
                warn(d, "unmodeled_policy", r)
            }
            _ => {}
        }
    }
    for row in &rows {
        let g = |k| row.get(k);
        let r = &row.r;
        match row.menu.as_str() {
            "ip vrf" if !row.off() && !matches!(g("name"), "main" | "") => {
                for name in g("interfaces").split(',') {
                    if let Some(p) = dev.interfaces.get_mut(&interface_key(name)) {
                        if p.vrf.is_empty() {
                            context(p, g("name"), r)
                        }
                    } else {
                        warn(d, "routeros_vrf_membership", r)
                    }
                }
            }
            "routing bgp connection" | "routing bgp peer" => {
                let template = instances
                    .get(g("instance"))
                    .or_else(|| instances.get(g("templates")));
                let local = asn(g("as")).or_else(|| template.and_then(|t| asn(t.get("as"))));
                if let (Some(local_as), Some(neighbor)) = (
                    local,
                    fixed(g("remote.address")).or_else(|| fixed(g("remote-address"))),
                ) {
                    let mut references = vec![r.clone()];
                    if let Some(t) = template {
                        references.push(t.r.clone())
                    }
                    dev.peers.push(Peer {
                        neighbor,
                        local_as,
                        remote_as: asn(g("remote.as")).or_else(|| asn(g("remote-as"))),
                        vrf: match if g("vrf").is_empty() {
                            template.map_or("", |t| t.get("vrf"))
                        } else {
                            g("vrf")
                        } {
                            "main" => "",
                            v => v,
                        }
                        .into(),
                        local_source: (!g("local.address").is_empty())
                            .then(|| g("local.address").into()),
                        disabled: row.off() || template.is_some_and(|t| t.off()),
                        references,
                    });
                } else {
                    warn(d, "routeros_bgp_peer", r)
                }
            }
            "ip ipsec peer" => {
                let p = interface(dev, &format!("@vpn/ros-{}", r.line.unwrap()), r);
                attribute(p, "record_kind", "vpn", r);
                attribute(p, "tunnel_mode", "ipsec policy", r);
                p.disabled = row.off();
                if let Some(ip) = fixed(g("local-address")) {
                    attribute(p, "tunnel_source", &ip.to_string(), r)
                }
                target(p, g("address"), r);
                if let Some(associated) = policies.get(g("name")) {
                    for (i, policy) in associated.iter().enumerate() {
                        if let (Some(a), Some(b)) = (
                            cidr(policy.get("src-address"), None),
                            cidr(policy.get("dst-address"), None),
                        ) {
                            attribute(
                                p,
                                &format!("tunnel_selector:{i}"),
                                &format!("{a} {b}"),
                                &policy.r,
                            );
                        } else {
                            warn(d, "routeros_selector", &policy.r)
                        }
                    }
                }
            }
            _ => {}
        }
    }
    ospf(&rows, dev, d);
}

// RouterOS v7 templates reference *named* areas. Only accept enabled
// OSPFv2 instances in the main table with explicit interface/network scope.
fn ospf(rows: &[Row], dev: &mut Device, d: &mut Vec<Diagnostic>) {
    let instances = rows
        .iter()
        .filter(|t| {
            t.menu == "routing ospf instance"
                && !t.off()
                && matches!(t.get("version"), "" | "2")
                && matches!(t.get("vrf"), "" | "main")
        })
        .map(|t| t.get("name"))
        .collect::<std::collections::BTreeSet<_>>();
    let areas = rows
        .iter()
        .filter(|a| {
            a.menu == "routing ospf area" && !a.off() && instances.contains(a.get("instance"))
        })
        .map(|a| (a.get("name"), a))
        .collect::<BTreeMap<_, _>>();
    for t in rows
        .iter()
        .filter(|t| t.menu == "routing ospf interface-template" && !t.off())
    {
        let Some(area) = areas.get(t.get("area")) else {
            warn(d, "routeros_ospf_scope", &t.r);
            continue;
        };
        let id = match area.get("area-id") {
            "" => "0.0.0.0",
            id => id,
        };
        let nets = t
            .get("networks")
            .split(',')
            .filter_map(|v| v.parse::<IpNet>().ok())
            .collect::<Vec<_>>();
        let names = t.get("interfaces");
        if nets.is_empty() && names.is_empty() {
            warn(d, "routeros_ospf_template", &t.r);
            continue;
        }
        for port in dev.interfaces.values_mut() {
            if !port.vrf.is_empty()
                || port.attributes.contains_key("ospf_area")
                || (!names.is_empty() && !names.split(',').any(|n| n == port.name))
                || (!t.get("networks").is_empty()
                    && !port
                        .addresses
                        .iter()
                        .any(|a| nets.iter().any(|n| n.contains(&a.ip))))
            {
                continue;
            }
            attribute(port, "ospf_area", id, &t.r);
            attribute(port, "ospf_area_name", t.get("area"), &area.r);
            if matches!(t.get("passive"), "yes" | "true") {
                attribute(port, "ospf_passive", "true", &t.r)
            }
        }
    }
}
