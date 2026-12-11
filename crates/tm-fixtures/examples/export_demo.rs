//! Writes the fixture demo project and exports of its main view.
//! `cargo run -p tm-fixtures --example export_demo -- <out-dir>`
use std::collections::HashMap;
use tm_diagram::export::*;
fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let doc = tm_fixtures::kestrel_document();
    std::fs::write(format!("{out}/kestrel-demo.tmap"), doc.to_json()).unwrap();
    let issues = HashMap::new();
    for (theme, name) in [(tm_diagram::style::ThemeKind::Dark, "dark"), (tm_diagram::style::ThemeKind::Light, "light")] {
        let opt = ExportOptions { theme, scale: 1.5, ..Default::default() };
        for f in [ExportFormat::Png, ExportFormat::Svg, ExportFormat::Pdf] {
            let b = export(&doc, doc.view(), &issues, f, &opt).unwrap();
            std::fs::write(format!("{out}/demo-{name}.{}", f.ext()), b).unwrap();
        }
    }
}
