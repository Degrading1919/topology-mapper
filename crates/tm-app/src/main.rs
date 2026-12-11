//! Topology Mapper desktop application (egui/eframe, OpenGL).
//!
//! Command line:
//!   topology-mapper-app [FILE.tmap]          open a project
//!   --empty                                  start with an empty diagram
//!   --backend <exe>  (or TM_BACKEND=<exe>)   use an out-of-process backend (tm_model::wire)
//!   --export <FILE.tmap|demo> <OUT.png|jpg|svg|pdf>   render without opening a window
//!   --screenshot <OUT.png>                   render the window once, save, exit (docs / visual tests)

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod backend;
mod canvas;
mod chrome;
mod icons;
mod panels;
mod query;
mod shortcuts;
mod theme;

#[derive(Clone, Debug, Default)]
pub struct Args {
    pub open: Option<String>,
    pub backend: Option<String>,
    pub screenshot: Option<String>,
    pub empty: bool,
    pub select_demo: bool,
    pub export: Option<(String, String)>,
    pub size: Option<(f32, f32)>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args { backend: std::env::var("TM_BACKEND").ok().filter(|s| !s.is_empty()), ..Default::default() };
    let mut it = std::env::args().skip(1);
    while let Some(s) = it.next() {
        match s.as_str() {
            "--empty" => a.empty = true,
            "--select-demo" => a.select_demo = true,
            "--backend" => a.backend = Some(it.next().ok_or("--backend needs a path")?),
            "--screenshot" => a.screenshot = Some(it.next().ok_or("--screenshot needs a path")?),
            "--size" => {
                let v = it.next().ok_or("--size needs WxH")?;
                let (w, h) = v.split_once('x').ok_or("--size needs WxH")?;
                a.size = Some((w.parse().map_err(|_| "bad width")?, h.parse().map_err(|_| "bad height")?));
            }
            "--export" => {
                let i = it.next().ok_or("--export needs <in> <out>")?;
                let o = it.next().ok_or("--export needs <in> <out>")?;
                a.export = Some((i, o));
            }
            "-h" | "--help" => {
                println!("{}", include_str!("main.rs").lines().skip(2).take(6).map(|l| l.trim_start_matches("//!")).collect::<Vec<_>>().join("\n"));
                std::process::exit(0);
            }
            x if !x.starts_with('-') => a.open = Some(x.to_string()),
            x => return Err(format!("unknown option {x}")),
        }
    }
    Ok(a)
}

fn headless_export(input: &str, out: &str) -> Result<(), String> {
    use tm_diagram::export::*;
    let doc = if input == "demo" { tm_fixtures::kestrel_document() } else { tm_diagram::doc::Document::from_json(&std::fs::read_to_string(input).map_err(|e| e.to_string())?)? };
    let ext = std::path::Path::new(out).extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let fmt = match ext.as_str() {
        "svg" => ExportFormat::Svg,
        "pdf" => ExportFormat::Pdf,
        "jpg" | "jpeg" => ExportFormat::Jpeg,
        _ => ExportFormat::Png,
    };
    let bytes = export(&doc, doc.view(), &Default::default(), fmt, &ExportOptions::default())?;
    std::fs::write(out, bytes).map_err(|e| e.to_string())
}

fn main() -> eframe::Result {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("topology-mapper-app: {e} (try --help)");
            std::process::exit(2);
        }
    };
    if let Some((i, o)) = &args.export {
        match headless_export(i, o) {
            Ok(()) => {
                println!("wrote {o}");
                std::process::exit(0)
            }
            Err(e) => {
                eprintln!("export failed: {e}");
                std::process::exit(1)
            }
        }
    }
    let (w, h) = args.size.unwrap_or((1600.0, 960.0));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_title("Topology Mapper").with_inner_size([w, h]).with_min_inner_size([960.0, 600.0]),
        // Low-end friendly: no MSAA, no depth/stencil; repaints only on input.
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        ..Default::default()
    };
    eframe::run_native("Topology Mapper", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, args)))))
}
