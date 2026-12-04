use crate::{config, output, storage, target};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
pub fn open(pid: Option<String>) -> Result<()> {
    let cfg = config::load()?;
    let (_, path) = target::resolve_problem(pid.as_deref(), cfg.directories().problems())?;
    open_path(&path)?;
    if output::json() {
        output::emit(&json!({"opened":path}))
    } else {
        Ok(())
    }
}
pub fn open_path(path: &Path) -> Result<()> {
    let cfg = config::load()?;
    anyhow::ensure!(path.exists(), "path does not exist: {}", path.display());
    let file = if path.is_dir() {
        path.join(cfg.source())
    } else {
        path.to_path_buf()
    };
    let directory = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(Path::new("."))
    };
    let mut argv = cfg.editor.command.clone();
    if argv.is_empty() {
        // Treat EDITOR as an executable, never as shell code. Use editor.command for argv.
        argv.push(
            std::env::var("VISUAL")
                .or_else(|_| std::env::var("EDITOR"))
                .context(
                    "configure editor.command as an argv array, or set EDITOR to an executable",
                )?,
        );
    }
    let has_file = argv
        .iter()
        .any(|a| a.contains("{file}") || a.contains("{directory}"));
    let argv: Vec<_> = argv
        .iter()
        .map(|a| {
            a.replace("{file}", &file.to_string_lossy())
                .replace("{directory}", &directory.to_string_lossy())
        })
        .collect();
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).current_dir(directory);
    if !has_file {
        cmd.arg(&file);
    }
    if output::json() {
        cmd.stdout(std::process::Stdio::null());
    }
    let status = cmd
        .status()
        .with_context(|| format!("start editor {}", argv[0]))?;
    anyhow::ensure!(status.success(), "editor exited with {status}");
    Ok(())
}
fn executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}
pub fn executable(name: &str) -> Option<PathBuf> {
    let input = Path::new(name);
    if input.components().count() > 1 {
        return executable_file(input).then(|| input.to_path_buf());
    }
    for dir in std::env::split_paths(&std::env::var_os("PATH")?) {
        let path = dir.join(name);
        if executable_file(&path) {
            return Some(path);
        }
        #[cfg(windows)]
        for ext in ["exe", "cmd", "bat"] {
            let path = dir.join(format!("{name}.{ext}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}
pub fn doctor() -> Result<()> {
    let cfg = config::load()?;
    let rt = crate::workspace::runtime()?;
    let mut checks = Vec::new();
    for (name, tool) in [
        ("C++ compiler", &cfg.judge.compiler),
        ("Python", &cfg.judge.python),
        ("Rust compiler", &cfg.judge.rust_compiler),
    ] {
        checks.push(
            json!({"check":name,"ok":executable(tool).is_some(),"detail":tool,"required":false}),
        );
    }
    if let Some(editor) = cfg.editor.command.first() {
        checks.push(json!({"check":"editor","ok":executable(editor).is_some(),"detail":editor,"required":false}));
    }
    let writable = (|| -> Result<()> {
        anyhow::ensure!(
            rt.workspace.is_dir(),
            "workspace does not exist; run config init"
        );
        let probe = rt.workspace.join(format!(
            ".luogu-doctor-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&probe)?;
        drop(f);
        fs::remove_file(probe)?;
        Ok(())
    })();
    let writable_ok = writable.is_ok();
    checks.push(json!({"check":"workspace writable","ok":writable.is_ok(),"detail":writable.err().map(|e|e.to_string()),"required":true}));
    checks.push(json!({"check":"configuration and templates","ok":true,"detail":"validated on startup","required":true}));
    let links = crate::collection::probe_links(&rt.workspace);
    checks.push(json!({"check":"directory symlinks","ok":links.is_ok(),"detail":links.err().map(|e|e.to_string()),"required":false}));
    let ok = checks.iter().all(|c| c["ok"] == true);
    if output::json() {
        output::emit(&json!({"healthy":ok,"checks":checks,"sandbox":false}))?;
    } else {
        for c in checks {
            println!(
                "{} {}: {}",
                if c["ok"] == true { "OK" } else { "WARN" },
                c["check"].as_str().unwrap_or(""),
                c["detail"]
            );
        }
        println!(
            "Local execution is not a security sandbox. Optional language tools may be absent."
        );
    }
    if !writable_ok {
        return Err(output::failure(1, "workspace is not writable"));
    }
    Ok(())
}
pub fn status(collection: Option<PathBuf>) -> Result<()> {
    let data = status_data(collection.as_deref())?;
    if output::json() {
        output::emit(&data)
    } else {
        println!("Local practice only — not Luogu online acceptance");
        for row in data["problems"].as_array().unwrap() {
            println!(
                "{} {:<12} {}",
                row["pid"].as_str().unwrap_or(""),
                row["local_status"].as_str().unwrap_or(""),
                row["title"].as_str().unwrap_or("")
            );
        }
        for row in data["collections"].as_array().unwrap() {
            println!(
                "{}: {}/{} local passed ({} download failures)",
                row["name"].as_str().unwrap_or(""),
                row["local_passed"],
                row["total"],
                row["download_failures"]
            );
        }
        println!(
            "{} local passed / {} total",
            data["local_passed"], data["total"]
        );
        Ok(())
    }
}
pub fn status_data(collection: Option<&Path>) -> Result<Value> {
    let cfg = config::load()?;
    let map = storage::load_problem_map()?;
    let mut latest = std::collections::BTreeMap::new();
    for entry in storage::read_judge_logs(usize::MAX)? {
        latest
            .entry(entry.pid.to_ascii_uppercase())
            .or_insert(entry);
    }
    let mut collections = Vec::new();
    let mut selected = None;
    let dirs = if let Some(path) = collection {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            crate::workspace::runtime()?.workspace.join(path)
        };
        anyhow::ensure!(path.is_dir(), "collection not found: {}", path.display());
        vec![path]
    } else {
        let mut dirs = Vec::new();
        for root in [cfg.directories().training(), cfg.directories().contest()] {
            if root.is_dir() {
                for entry in fs::read_dir(root)? {
                    let entry = entry?;
                    if entry.file_type()?.is_dir() {
                        dirs.push(entry.path());
                    }
                }
            }
        }
        dirs
    };
    for dir in dirs {
        let path = dir.join(".luogu-collection.json");
        if !path.is_file() {
            if collection.is_some() {
                anyhow::bail!("collection has no import metadata");
            }
            continue;
        }
        let state: crate::collection::CollectionState = serde_json::from_slice(&fs::read(path)?)?;
        let passed = state
            .problems
            .iter()
            .filter(|(pid, _)| latest.get(pid).is_some_and(|e| e.success && !e.partial))
            .count();
        if collection.is_some() {
            selected = Some(
                state
                    .problems
                    .iter()
                    .map(|(pid, _)| pid.clone())
                    .collect::<std::collections::BTreeSet<_>>(),
            );
        }
        collections.push(json!({"name":state.name,"path":dir,"total":state.problems.len(),"local_passed":passed,"download_failures":state.failed.len()}));
    }
    let problems:Vec<_>=map.into_iter().filter(|(pid,_)|selected.as_ref().is_none_or(|s|s.contains(pid))).map(|(pid,p)|{
        let last=latest.get(&pid);json!({"pid":pid,"title":p.title,"local_status":last.map(|e|if e.success && !e.partial{"LOCAL_PASS"}else if e.success{"PARTIAL_PASS"}else{"FAILING"}).unwrap_or("UNPRACTICED"),"latest":last})
    }).collect();
    Ok(
        json!({"total":problems.len(),"local_passed":problems.iter().filter(|p|p["local_status"]=="LOCAL_PASS").count(),"problems":problems,"collections":collections}),
    )
}
pub fn reset_source(pid: Option<String>, yes: bool) -> Result<()> {
    anyhow::ensure!(
        yes,
        "source reset requires --yes; existing code will be backed up"
    );
    let cfg = config::load()?;
    let template = cfg.template().context("no template configured")?;
    let (_, path) = target::resolve_problem(pid.as_deref(), cfg.directories().problems())?;
    anyhow::ensure!(path.is_dir(), "problem directory not found");
    let _guard = storage::lock(&path.join(".luogu-judge.lock"))?;
    let source = path.join(cfg.source());
    let backup = if source.exists() {
        let backup = source.with_file_name(format!(
            "{}.{}.bak",
            cfg.source(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&backup)?;
        use std::io::Write;
        file.write_all(&fs::read(&source)?)?;
        file.sync_all()?;
        Some(backup)
    } else {
        None
    };
    storage::atomic_write(&source, template.as_bytes())?;
    if output::json() {
        output::emit(&json!({"source":source,"backup":backup}))
    } else {
        println!("Reset {} (backup: {:?})", source.display(), backup);
        Ok(())
    }
}
