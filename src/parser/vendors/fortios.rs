use super::*;

#[derive(Default)]
struct Block {
    path: String,
    id: String,
    start: SourceRef,
    vdom: String,
    parent: String,
    fields: BTreeMap<String, (Vec<String>, SourceRef)>,
}
impl Block {
    fn val(&self, key: &str) -> &str {
        self.fields
            .get(key)
            .and_then(|(v, _)| v.first())
            .map_or("", String::as_str)
    }
    fn at(&self, key: &str) -> &SourceRef {
        self.fields.get(key).map_or(&self.start, |(_, r)| r)
    }
    fn scope(&self) -> String {
        let v = match self.val("vdom") {
            "" => self.vdom.as_str(),
            v => v,
        };
        let n = self.val("vrf");
        match (v, n) {
            ("" | "root", "" | "0") => String::new(),
            (_, "" | "0") => format!("vdom/{v}"),
            _ => format!("vdom/{v}/vrf/{n}"),
        }
    }
}

fn blocks(src: &Source, d: &mut Vec<Diagnostic>) -> Vec<Block> {
    let mut stack = Vec::<Block>::new();
    let mut blocks = vec![];
    let mut multiline = false;
    for (i, line) in src.text.lines().enumerate() {
        let line = line.trim();
        if multiline {
            if line.ends_with('"') {
                multiline = false
            }
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let r = src.at(i + 1);
        let Some(tokens) = split(line) else {
            multiline = true;
            warn(d, "fortios_multiline", &r);
            continue;
        };
        let w = tokens.iter().map(String::as_str).collect::<Vec<_>>();
        match w.as_slice() {
            ["config", path @ ..] => {
                let vdom = stack
                    .iter()
                    .find(|s| s.path == "vdom")
                    .map(|s| s.id.clone())
                    .unwrap_or_default();
                let parent = stack.last().map(|s| s.id.clone()).unwrap_or_default();
                stack.push(Block {
                    path: path.join(" "),
                    vdom,
                    parent,
                    start: r,
                    ..Default::default()
                });
            }
            ["edit", id] if !stack.is_empty() => {
                let b = stack.last_mut().unwrap();
                b.start = r;
                b.id = id.to_string();
                b.fields.clear()
            }
            ["set", key, _, ..] if !stack.is_empty() => {
                let b = stack.last_mut().unwrap();
                // Retain only fields used by this importer, even temporarily.
                if matches!(
                    *key,
                    "hostname"
                        | "status"
                        | "ip"
                        | "ip6-address"
                        | "interface"
                        | "type"
                        | "vlanid"
                        | "vdom"
                        | "vrf"
                        | "role"
                        | "member"
                        | "dst"
                        | "gateway"
                        | "device"
                        | "blackhole"
                        | "remote-gw"
                        | "local-gw"
                        | "phase1name"
                        | "src-subnet"
                        | "dst-subnet"
                        | "as"
                        | "remote-as"
                        | "update-source"
                        | "mode"
                        | "secondary-IP"
                ) {
                    b.fields.insert(key.to_string(), (tokens[2..].to_vec(), r));
                }
            }
            ["next" | "end"] => {
                let Some(mut b) = stack.pop() else {
                    warn(d, "fortios_nesting", &r);
                    continue;
                };
                if w[0] == "next" {
                    stack.push(Block {
                        path: b.path.clone(),
                        vdom: b.vdom.clone(),
                        parent: b.parent.clone(),
                        start: r,
                        ..Default::default()
                    });
                }
                if !b.id.is_empty() || !b.fields.is_empty() {
                    if b.path == "neighbor" && stack.iter().any(|s| s.path == "router bgp") {
                        b.path = "bgp neighbor".into()
                    }
                    blocks.push(b);
                }
            }
            _ => {}
        }
    }
    for b in stack {
        warn(d, "fortios_incomplete_block", &b.start)
    }
    blocks
}

pub(super) fn parse(src: &Source, dev: &mut Device, d: &mut Vec<Diagnostic>) {
    let blocks = blocks(src, d);
    let mut asns = BTreeMap::new();
    let mut tunnels = BTreeMap::new();
    for b in &blocks {
        let id = &b.id;
        let v = |k| b.val(k);
        match b.path.as_str() {
            "system global" if !v("hostname").is_empty() => {
                hostname(dev, v("hostname"), b.at("hostname"))
            }
            "system interface" if !id.is_empty() => {
                let scope = b.scope();
                let p = interface(dev, id, &b.start);
                if p.reference != b.start && p.vrf != scope {
                    p.disabled = true;
                    warn(d, "fortios_duplicate_interface", &b.start);
                    continue;
                }
                context(
                    p,
                    &scope,
                    if v("vrf").is_empty() {
                        b.at("vdom")
                    } else {
                        b.at("vrf")
                    },
                );
                p.disabled = v("status") == "down";
                if v("mode") != "dhcp"
                    && let Some((values, r)) = b.fields.get("ip")
                    && values[0] != "0.0.0.0"
                {
                    address(p, &values[0], values.get(1).map(String::as_str), r, d);
                }
                for (key, attr) in [
                    ("type", "interface_kind"),
                    ("interface", "parent"),
                    ("vlanid", "dot1q"),
                    ("role", "interface_role"),
                    ("vdom", "vdom"),
                    ("secondary-IP", "secondary_enabled"),
                ] {
                    if !v(key).is_empty() {
                        attribute(p, attr, v(key), b.at(key))
                    }
                }
                if let Some((members, r)) = b.fields.get("member") {
                    for member in members {
                        attribute(p, &format!("member:{member}"), member, r)
                    }
                }
            }
            "router bgp" => {
                if let Some(n) = asn(v("as")) {
                    asns.insert(b.scope(), (n, b.at("as")));
                }
            }
            "vpn ipsec phase1-interface" | "vpn ipsec phase1" if !id.is_empty() => {
                let policy = b.path == "vpn ipsec phase1";
                let name = if policy {
                    format!("@vpn/forti-{}", b.start.line.unwrap())
                } else {
                    id.clone()
                };
                tunnels.insert((b.scope(), id.as_str()), name.clone());
                let p = interface(dev, &name, &b.start);
                if p.vrf.is_empty() {
                    p.vrf = b.scope()
                }
                if policy {
                    attribute(p, "record_kind", "vpn", &b.start)
                }
                p.disabled |= v("status") == "disable";
                attribute(
                    p,
                    "tunnel_mode",
                    if policy { "ipsec policy" } else { "ipsec ipv4" },
                    &b.start,
                );
                if !v("interface").is_empty() {
                    attribute(p, "tunnel_interface", v("interface"), b.at("interface"));
                    attribute(p, "tunnel_source", v("interface"), b.at("interface"));
                }
                if let Some(ip) = fixed(v("local-gw")) {
                    attribute(p, "tunnel_source", &ip.to_string(), b.at("local-gw"))
                }
                target(
                    p,
                    if matches!(v("type"), "dynamic" | "ddns") {
                        ""
                    } else {
                        v("remote-gw")
                    },
                    b.at("remote-gw"),
                );
            }
            "router static" if v("status") != "disable" && !id.is_empty() => {
                let prefix = match b.fields.get("dst") {
                    Some((vals, _)) => cidr(&vals[0], vals.get(1).map(String::as_str)),
                    None => Some("0.0.0.0/0".into()),
                };
                let next = if v("blackhole") == "enable" {
                    "Null0"
                } else if !v("gateway").is_empty() {
                    v("gateway")
                } else {
                    v("device")
                };
                if let Some(prefix) = prefix
                    && !next.is_empty()
                {
                    route(dev, &b.scope(), &prefix, next, &b.start)
                } else {
                    warn(d, "fortios_route", &b.start)
                }
            }
            "firewall policy" | "firewall vip" | "firewall central-snat-map" if !id.is_empty() => {
                warn(d, "unmodeled_policy", &b.start)
            }
            _ => {}
        }
    }
    for b in &blocks {
        match b.path.as_str() {
            "ipv6" | "secondaryip" if !b.parent.is_empty() => {
                if let Some(p) = dev.interfaces.get_mut(&interface_key(&b.parent)) {
                    let secondary = b.path == "secondaryip";
                    if secondary
                        && !p
                            .attributes
                            .get("secondary_enabled")
                            .is_some_and(|f| f.value == "enable")
                    {
                        continue;
                    }
                    if let Some((vals, r)) =
                        b.fields.get(if secondary { "ip" } else { "ip6-address" })
                    {
                        address(p, &vals[0], vals.get(1).map(String::as_str), r, d);
                    }
                }
            }
            "bgp neighbor" if !b.id.is_empty() => {
                if let (Some(neighbor), Some(&(local_as, start))) =
                    (fixed(&b.id), asns.get(&b.scope()))
                {
                    dev.peers.push(Peer {
                        vrf: b.scope(),
                        local_as,
                        neighbor,
                        remote_as: asn(b.val("remote-as")),
                        disabled: b.val("status") == "disable",
                        local_source: b.fields.get("update-source").map(|v| v.0[0].clone()),
                        references: vec![start.clone(), b.start.clone(), b.at("remote-as").clone()],
                    })
                } else {
                    warn(d, "fortios_bgp_peer", &b.start)
                }
            }
            "vpn ipsec phase2-interface" | "vpn ipsec phase2" if !b.id.is_empty() => {
                let subnet = |k| {
                    let (vals, _) = b.fields.get(k)?;
                    cidr(&vals[0], vals.get(1).map(String::as_str))
                };
                if let (Some(name), Some(a), Some(z)) = (
                    tunnels.get(&(b.scope(), b.val("phase1name"))),
                    subnet("src-subnet"),
                    subnet("dst-subnet"),
                ) {
                    let p = interface(dev, name, &b.start);
                    let n = b.start.line.unwrap();
                    attribute(
                        p,
                        &format!("tunnel_selector_local:{n}"),
                        &a,
                        b.at("src-subnet"),
                    );
                    attribute(
                        p,
                        &format!("tunnel_selector_remote:{n}"),
                        &z,
                        b.at("dst-subnet"),
                    );
                } else {
                    warn(d, "fortios_selector", &b.start)
                }
            }
            _ => {}
        }
    }
    source_context(dev)
}
