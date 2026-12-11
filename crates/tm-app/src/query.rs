//! Canvas query language (the search box in the toolbar).
//!
//! Space-separated terms, all of which must match (AND). A term is either
//! `key:value` or free text matched against label / hostname / IPs.
//!
//! | key      | matches                                                  |
//! |----------|----------------------------------------------------------|
//! | role:    | role name or label prefix (`role:wan`, `role:leaf`)      |
//! | site:    | site id or name prefix (`site:dc1`)                      |
//! | vendor:  | vendor (`vendor:juniper`)                                |
//! | os:      | OS family (`os:junos`)                                   |
//! | vrf:     | device has VRF (`vrf:CORP`)                              |
//! | ip:      | any interface / mgmt / loopback address prefix           |
//! | origin:  | parsed / inferred / external / manual                    |
//! | has:     | unresolved, issue, error, warn, notes, evidence          |
//! | -term    | negation (`-role:leaf`)                                  |

use std::collections::{HashMap, HashSet};
use tm_diagram::doc::Document;
use tm_model::*;

pub fn eval(q: &str, doc: &Document, issues: &HashMap<String, Severity>) -> HashSet<String> {
    let terms: Vec<(bool, String, String)> = q
        .split_whitespace()
        .map(|t| {
            let (neg, t) = match t.strip_prefix('-') {
                Some(r) => (true, r),
                None => (false, t),
            };
            match t.split_once(':') {
                Some((k, v)) => (neg, k.to_ascii_lowercase(), v.to_ascii_lowercase()),
                None => (neg, String::new(), t.to_ascii_lowercase()),
            }
        })
        .collect();
    let unresolved: HashSet<&str> = doc.model.unresolved.iter().filter_map(|u| u.device.as_deref()).collect();
    let mut out = HashSet::new();
    for n in &doc.nodes {
        let dev = n.device.as_deref().and_then(|d| doc.model.device(d));
        let ok = terms.iter().all(|(neg, k, v)| {
            let m = term_matches(k, v, n, dev, doc, issues, &unresolved);
            m != *neg
        });
        if ok {
            out.insert(n.id.clone());
        }
    }
    out
}

fn lc(s: &str) -> String {
    s.to_ascii_lowercase()
}

fn term_matches(k: &str, v: &str, n: &tm_diagram::doc::NodeDef, dev: Option<&Device>, doc: &Document, issues: &HashMap<String, Severity>, unresolved: &HashSet<&str>) -> bool {
    let role = dev.map(|d| d.role).unwrap_or(n.role);
    match k {
        "" => {
            lc(&n.label).contains(v)
                || dev.map(|d| lc(&d.hostname).contains(v) || d.mgmt_ip.as_deref().map(|i| i.starts_with(v)).unwrap_or(false) || lc(&d.model).contains(v)).unwrap_or(false)
                || n.props.values().any(|p| lc(p).contains(v))
        }
        "role" => {
            let dbg = lc(&format!("{role:?}"));
            let label = lc(role.label());
            dbg.starts_with(v) || label.starts_with(v) || label.split_whitespace().any(|w| w.starts_with(v)) || (v == "wan" && matches!(role, Role::WanEdge))
        }
        "site" => dev
            .and_then(|d| d.site.as_ref())
            .map(|s| lc(s).starts_with(v) || doc.model.sites.iter().any(|x| &x.id == s && lc(&x.name).starts_with(v)))
            .unwrap_or(false),
        "vendor" => dev.map(|d| lc(&format!("{:?}", d.vendor)).starts_with(v)).unwrap_or(false),
        "os" => dev.map(|d| lc(&d.os).starts_with(v)).unwrap_or(false) || lc(&n.badge) == v,
        "vrf" => dev.map(|d| d.vrfs.iter().any(|x| lc(x) == v) || d.interfaces.iter().any(|i| i.vrf.as_deref().map(lc).as_deref() == Some(v))).unwrap_or(false),
        "ip" => dev
            .map(|d| {
                d.mgmt_ip.iter().chain(d.loopbacks.iter()).any(|a| a.starts_with(v)) || d.interfaces.iter().any(|i| i.addresses.iter().any(|a| a.starts_with(v)))
            })
            .unwrap_or(false)
            || n.props.get("mgmt_ip").map(|a| a.starts_with(v)).unwrap_or(false),
        "origin" => lc(&format!("{:?}", dev.map(|d| d.origin).unwrap_or(n.origin))).starts_with(v),
        "has" => match v {
            "unresolved" => n.device.as_deref().map(|d| unresolved.contains(d)).unwrap_or(false),
            "issue" | "issues" | "finding" => issues.contains_key(&n.id),
            "error" => issues.get(&n.id) == Some(&Severity::Error),
            "warn" | "warning" => issues.get(&n.id) == Some(&Severity::Warn),
            "notes" => !n.notes.is_empty(),
            "evidence" => dev.map(|d| !d.evidence.is_empty()).unwrap_or(false),
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mockup_query_finds_wan_router_in_dc1() {
        let doc = tm_fixtures::kestrel_document();
        let hits = super::eval("role:wan site:dc1", &doc, &Default::default());
        assert!(hits.contains("dc1-wan-r1"), "{hits:?}");
        assert!(!hits.contains("dc2-wan-r1"));
        let neg = super::eval("site:dc1 -role:leaf", &doc, &Default::default());
        assert!(!neg.iter().any(|h| h.contains("leaf")));
    }
}
