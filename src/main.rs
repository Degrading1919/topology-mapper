use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use topology_mapper_engine::{
    Source, analyze_wan, attribute_addresses, batfish_layer1, index_config, reconstruct,
};

const USAGE: &str = "Usage: topology-mapper <CONFIG-FILE-OR-DIRECTORY> [--batfish-layer1 FILE] [--wan-analysis | --source-index | --address-attribution] [-o FILE]";

fn collect(path: &Path, base: &Path, sources: &mut Vec<Source>) -> io::Result<()> {
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let accepted = path.extension().is_none_or(|extension| {
                extension.to_str().is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "txt"
                            | "cfg"
                            | "conf"
                            | "set"
                            | "frr"
                            | "ios"
                            | "junos"
                            | "rsc"
                            | "xml"
                            | "config"
                            | "vrp"
                            | "panos"
                            | "fortios"
                            | "cli"
                    )
                })
            });
            if !kind.is_symlink()
                && (kind.is_dir() || (kind.is_file() && accepted))
                && !entry.file_name().to_string_lossy().starts_with('.')
            {
                collect(&path, base, sources)?;
            }
        }
    } else {
        let name = path
            .strip_prefix(base)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        sources.push(Source::new(name, read_text(path)?));
    }
    Ok(())
}

fn read_text(path: &Path) -> io::Result<String> {
    let data = fs::read(path)?;
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
    String::from_utf8(data.to_vec()).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {err}", path.display()),
        )
    })
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let Some(first) = args.next() else {
        println!("{USAGE}");
        return Ok(());
    };
    if first == "--help" || first == "-h" {
        println!("{USAGE}");
        return Ok(());
    }
    let mut output = None;
    let mut layer1 = None;
    let mut report = None;
    while let Some(flag) = args.next() {
        if let Some(mode @ ("--wan-analysis" | "--source-index" | "--address-attribution")) =
            flag.to_str()
        {
            if report.replace(mode.to_owned()).is_some() {
                return Err(USAGE.into());
            }
            continue;
        }
        let value = PathBuf::from(args.next().ok_or(USAGE)?);
        match flag.to_str() {
            Some("-o" | "--output") if output.is_none() => output = Some(value),
            Some("--batfish-layer1") if layer1.is_none() => layer1 = Some(value),
            _ => return Err(USAGE.into()),
        }
    }
    let input = Path::new(&first);
    let mut sources = Vec::new();
    collect(
        input,
        if input.is_dir() {
            input
        } else {
            input.parent().unwrap_or(input)
        },
        &mut sources,
    )?;
    if sources.is_empty() {
        return Err("No configuration files found.".into());
    }
    let observations = if let Some(path) = layer1 {
        batfish_layer1(&Source::new(
            format!("batfish-layer1:{}", path.display()),
            read_text(&path)?,
        ))?
    } else {
        Vec::new()
    };
    let snapshot = reconstruct(&sources, &observations);
    let mut writer: Box<dyn Write> = if let Some(path) = output {
        Box::new(fs::File::create_new(path)?)
    } else {
        Box::new(io::stdout().lock())
    };
    if report.as_deref() == Some("--source-index") {
        sources.sort_by(|a, b| a.name.cmp(&b.name));
        let report = sources
            .iter()
            .map(|s| index_config(s, &snapshot))
            .collect::<Vec<_>>();
        serde_json::to_writer_pretty(&mut writer, &report)?;
    } else if report.as_deref() == Some("--address-attribution") {
        serde_json::to_writer_pretty(&mut writer, &attribute_addresses(&snapshot))?;
    } else if report.as_deref() == Some("--wan-analysis") {
        serde_json::to_writer_pretty(&mut writer, &analyze_wan(&snapshot))?;
    } else {
        serde_json::to_writer_pretty(&mut writer, &snapshot)?;
    }
    writer.write_all(b"\n")?;
    Ok(())
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("topology-mapper: {err}");
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}
