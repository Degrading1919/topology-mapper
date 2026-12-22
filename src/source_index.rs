//! Lossless source locations for a caller retaining the original decoded
//! text. Never copy arbitrary configuration values into diagnostic JSON.
use crate::{Snapshot, Source, SourceRef};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

#[derive(Debug, Serialize)]
pub struct ConfigIndex {
    pub schema_version: u32,
    pub source: String,
    pub platform: Option<String>,
    pub records: Vec<ConfigRecord>,
}

#[derive(Debug, Serialize)]
pub struct ConfigRecord {
    pub line: usize,
    /// Byte interval in Source.text, including any delimiters.
    pub bytes: Range<usize>,
    /// Index of enclosing record if known.
    pub parent: Option<usize>,
    /// CLI lexical tokens, or XML attributes and direct text nodes.
    pub fields: Vec<Range<usize>>,
    /// At least one normalized inventory fact cites the starting line.
    /// This does not imply that every field was interpreted.
    pub referenced_line: bool,
}

fn fields(text: &str, base: usize) -> Vec<Range<usize>> {
    let mut spans = vec![];
    let (mut start, mut escaped, mut quote) = (None, false, false);
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c.is_whitespace() && !quote {
            if let Some(a) = start.take() {
                spans.push(base + a..base + i)
            }
        } else {
            start.get_or_insert(i);
            if c == '"' {
                quote = !quote
            }
            escaped = c == '\\';
        }
    }
    if let Some(a) = start {
        spans.push(base + a..base + text.len())
    }
    spans
}

impl ConfigIndex {
    fn xml(&mut self, text: &str, refs: &BTreeSet<usize>) -> bool {
        let Ok(doc) = roxmltree::Document::parse_with_options(
            text,
            roxmltree::ParsingOptions {
                nodes_limit: 2_000_000,
                ..Default::default()
            },
        ) else {
            return false;
        };
        let breaks = text.match_indices('\n').map(|(i, _)| i).collect::<Vec<_>>();
        let mut ids = BTreeMap::new();
        for node in doc.descendants().filter(|n| n.is_element()) {
            let bytes = node.range();
            let line = 1 + breaks.partition_point(|i| *i < bytes.start);
            let parent = node.parent().and_then(|n| ids.get(&n.id().get()).copied());
            ids.insert(node.id().get(), self.records.len());
            let fields = node
                .attributes()
                .map(|a| a.range())
                .chain(node.children().filter(|n| n.is_text()).map(|n| n.range()))
                .collect();
            self.records.push(ConfigRecord {
                line,
                bytes,
                parent,
                fields,
                referenced_line: refs.contains(&line),
            });
        }
        true
    }

    fn cli(&mut self, text: &str, refs: &BTreeSet<usize>) {
        let mut stack = Vec::<usize>::new();
        let mut offset = 0;
        let mut continued = false;
        let platform = self.platform.as_deref().unwrap_or("");
        for (i, raw) in text.split_inclusive('\n').enumerate() {
            let line = i + 1;
            let s = raw.trim_start_matches('\u{feff}').trim();
            let start = offset;
            offset += raw.len();
            if continued {
                let last = self.records.last_mut().unwrap();
                last.bytes.end = offset;
                last.fields.extend(fields(raw, start));
                continued = s.ends_with('\\');
                continue;
            }
            continued = platform == "routeros" && !s.starts_with('#') && s.ends_with('\\');
            let index = self.records.len();
            let mut open = false;
            if !s.is_empty() {
                match platform {
                    "fortios" => {
                        if matches!(s, "end" | "next") {
                            stack.pop();
                        }
                        open = s.starts_with("config ") || s.starts_with("edit ");
                    }
                    "routeros" if s.starts_with('/') => {
                        stack.clear();
                        open = !s
                            .split_whitespace()
                            .any(|v| matches!(v, "set" | "add" | "remove"));
                    }
                    "junos_hierarchical" | "nokia_sros_mdcli" => {
                        if s.starts_with('}') {
                            stack.pop();
                        }
                        open = s.ends_with('{');
                    }
                    "ios_style" | "huawei_vrp" => {
                        if !raw.starts_with(char::is_whitespace)
                            || matches!(s, "!" | "#" | "exit" | "quit")
                        {
                            stack.clear()
                        }
                        open = stack.is_empty() && !matches!(s, "!" | "#" | "exit" | "quit");
                    }
                    _ => {}
                }
            }
            self.records.push(ConfigRecord {
                line,
                bytes: start..offset,
                parent: stack.last().copied(),
                fields: fields(raw, start),
                referenced_line: refs.contains(&line),
            });
            if open {
                stack.push(index)
            }
        }
    }
}

/// Index an original, unchanged source against the snapshot made from it.
/// Unrecognized CLI statements still have spans. XML elements may nest.
pub fn index_config(source: &Source, snapshot: &Snapshot) -> ConfigIndex {
    let device = snapshot.devices.get(&source.name);
    let mut index = ConfigIndex {
        schema_version: 1,
        source: source.name.clone(),
        platform: device.map(|dev| dev.platform.clone()),
        records: vec![],
    };
    let mut refs = BTreeSet::new();
    let mut mark = |r: &SourceRef| {
        if r.source == source.name
            && let Some(line) = r.line
        {
            refs.insert(line);
        }
    };
    if let Some(dev) = device {
        mark(&dev.reference);
        for port in dev.interfaces.values() {
            mark(&port.reference);
            for addr in &port.addresses {
                mark(&addr.reference)
            }
            for fact in port.attributes.values() {
                mark(&fact.reference)
            }
        }
        for peer in &dev.peers {
            for r in &peer.references {
                mark(r)
            }
        }
        for rt in &dev.route_targets {
            mark(&rt.reference)
        }
    }
    if index.platform.as_deref() != Some("panos_xml") || !index.xml(&source.text, &refs) {
        index.cli(&source.text, &refs);
    }
    index
}
