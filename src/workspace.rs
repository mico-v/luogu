//! Resolve workspace/configuration once, without changing the process working directory.
use crate::cli::{Cli, ConfigCommand};
use crate::config::{self, Config};
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const PROJECT_CONFIG: &str = "luogu_config.json";
static RUNTIME: OnceLock<Runtime> = OnceLock::new();

pub struct Runtime {
    pub workspace: PathBuf,
    pub project_config: Option<PathBuf>,
    pub global_config: Option<PathBuf>,
    pub legacy_judge: Option<PathBuf>,
    pub config: Config,
}

pub fn expand_home(path: &Path) -> Result<PathBuf> {
    if path == Path::new("~") {
        return home_dir();
    }
    if let Ok(rest) = path.strip_prefix("~") {
        return Ok(home_dir()?.join(rest));
    }
    Ok(path.to_path_buf())
}

fn home_dir() -> Result<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("cannot find home directory; set LUOGU_CONFIG_HOME"))
}

fn absolute(path: &Path, base: &Path) -> Result<PathBuf> {
    let path = expand_home(path)?;
    Ok(if path.is_absolute() {
        path
    } else {
        base.join(path)
    })
}

pub fn global_config_path() -> Result<PathBuf> {
    let cwd = env::current_dir().context("get invocation directory")?;
    let dir = if let Some(path) = env::var_os("LUOGU_CONFIG_HOME").filter(|v| !v.is_empty()) {
        absolute(Path::new(&path), &cwd)?
    } else if let Some(path) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        absolute(Path::new(&path), &cwd)?.join("luogu")
    } else if cfg!(windows) {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home_dir()?.join("AppData/Roaming"))
            .join("luogu")
    } else {
        home_dir()?.join(".config/luogu")
    };
    Ok(dir.join("config.json"))
}

fn read_layer(path: &Path) -> Result<Value> {
    let text =
        fs::read_to_string(path).with_context(|| format!("read config {}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).with_context(|| format!("parse config {}", path.display()))?;
    normalize_layer(value, path)
}
fn normalize_layer(mut value: Value, path: &Path) -> Result<Value> {
    if !value.is_object() {
        return Err(anyhow!("config {} must be a JSON object", path.display()));
    }
    // Validate each layer independently: a later override must not hide typos.
    config::validate_layer(&value)
        .with_context(|| format!("validate config {}", path.display()))?;
    // Preserve the historical testcase key, even when lower layers set the new key.
    if let Some(directory) = value.pointer("/testcases/directory").cloned() {
        let dirs = value
            .as_object_mut()
            .unwrap()
            .entry("directories")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(dirs) = dirs.as_object_mut() {
            dirs.entry("testcases").or_insert(directory);
        }
    }
    // Template files are relative to the file that declares them, not the workspace.
    if let Some(Value::String(path_value)) = value.pointer_mut("/template/path") {
        if !path_value.trim().is_empty() {
            *path_value = absolute(Path::new(path_value.trim()), path.parent().unwrap())?
                .to_string_lossy()
                .into_owned();
        }
    }
    Ok(value)
}

fn merge(base: &mut Value, overlay: Value) {
    if let (Some(base_obj), Some(overlay_obj)) = (base.as_object_mut(), overlay.as_object()) {
        for (key, value) in overlay_obj {
            merge(
                base_obj.entry(key.clone()).or_insert(Value::Null),
                value.clone(),
            );
        }
    } else {
        *base = overlay;
    }
}

fn discover(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join(PROJECT_CONFIG))
        .find(|path| path.is_file())
}

/// Pure with respect to process state: callers pass all paths; tests need no chdir/env mutation.
fn resolve(
    cwd: &Path,
    workspace: Option<&Path>,
    explicit: Option<&Path>,
    global_path: &Path,
) -> Result<Runtime> {
    resolve_overridden(cwd, workspace, explicit, global_path, None)
}
fn selected_layer(path: &Path, replacement: Option<(&Path, &Value)>) -> Result<Value> {
    if let Some((selected, value)) = replacement {
        if selected == path {
            return normalize_layer(value.clone(), path);
        }
    }
    read_layer(path)
}
fn resolve_overridden(
    cwd: &Path,
    workspace: Option<&Path>,
    explicit: Option<&Path>,
    global_path: &Path,
    replacement: Option<(&Path, &Value)>,
) -> Result<Runtime> {
    let global = if global_path.is_file() || replacement.is_some_and(|(p, _)| p == global_path) {
        Some(selected_layer(global_path, replacement)?)
    } else {
        None
    };
    let explicit = explicit.map(|p| absolute(p, cwd)).transpose()?;
    if let Some(path) = &explicit {
        if !path.is_file() && replacement.is_none_or(|(p, _)| p != path) {
            return Err(anyhow!("explicit config not found: {}", path.display()));
        }
    }
    let discovered = if explicit.is_none() && workspace.is_none() {
        discover(cwd)
    } else {
        None
    };
    let root = if let Some(path) = workspace {
        absolute(path, cwd)?
    } else if let Some(path) = explicit.as_ref().or(discovered.as_ref()) {
        path.parent().unwrap().to_path_buf()
    } else if let Some(path) = global
        .as_ref()
        .and_then(|v| v.get("workspace"))
        .and_then(Value::as_str)
    {
        if path.trim().is_empty() {
            return Err(anyhow!("global workspace cannot be empty"));
        }
        absolute(Path::new(path), global_path.parent().unwrap())?
    } else {
        cwd.to_path_buf()
    };
    if root.exists() && !root.is_dir() {
        return Err(anyhow!("workspace is not a directory: {}", root.display()));
    }
    let project_config = explicit.or(discovered).or_else(|| {
        let path = root.join(PROJECT_CONFIG);
        path.is_file().then_some(path)
    });
    let mut value: Value = serde_json::from_str(&config::default_config_text()?)?;
    if let Some(global) = global {
        merge(&mut value, global);
    }
    // Legacy compiler options act as workspace defaults; modern project options win.
    let legacy_path = root.join("judge_cpp.json");
    let legacy_judge = legacy_path.is_file().then_some(legacy_path);
    if let Some(path) = &legacy_judge {
        let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        let legacy: Value =
            serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
        config::validate_legacy_judge(&legacy)?;
        merge(&mut value, serde_json::json!({"judge": legacy}));
    }
    if let Some(path) = &project_config {
        let project = selected_layer(path, replacement)?;
        if project.get("workspace").is_some() {
            return Err(anyhow!(
                "workspace is only allowed in global config; use --workspace for a project"
            ));
        }
        merge(&mut value, project);
    }
    let config = config::from_value(value, &root)?;
    Ok(Runtime {
        workspace: root,
        project_config,
        global_config: global_path.is_file().then(|| global_path.to_path_buf()),
        legacy_judge,
        config,
    })
}

pub fn initialize(cli: &Cli) -> Result<()> {
    let cwd = env::current_dir().context("get invocation directory")?;
    let runtime = resolve(
        &cwd,
        cli.workspace.as_deref(),
        cli.config.as_deref(),
        &global_config_path()?,
    )?;
    RUNTIME
        .set(runtime)
        .map_err(|_| anyhow!("configuration already initialized"))
}

pub fn runtime() -> Result<&'static Runtime> {
    if RUNTIME.get().is_none() {
        let cwd = env::current_dir().context("get invocation directory")?;
        let runtime = resolve(&cwd, None, None, &global_config_path()?)?;
        let _ = RUNTIME.set(runtime);
    }
    Ok(RUNTIME.get().expect("runtime initialized"))
}

pub fn run(command: &ConfigCommand, cli: &Cli) -> Result<()> {
    match command {
        ConfigCommand::Get { key } => {
            let mut value = runtime()?.config.effective_json();
            value["workspace"] = serde_json::to_value(&runtime()?.workspace)?;
            for part in key.split('.') {
                value = value
                    .get(part)
                    .cloned()
                    .ok_or_else(|| anyhow!("unknown config key: {key}"))?;
            }
            if crate::output::json() {
                crate::output::emit(&value)?;
            } else {
                println!("{}", serde_json::to_string_pretty(&value)?);
            }
        }
        ConfigCommand::Set { key, value, global } => mutate_config(key, Some(value), *global)?,
        ConfigCommand::Unset { key, global } => mutate_config(key, None, *global)?,
        ConfigCommand::Edit { global } => {
            let rt = runtime()?;
            let path = if *global {
                global_config_path()?
            } else {
                rt.project_config
                    .clone()
                    .unwrap_or_else(|| rt.workspace.join(PROJECT_CONFIG))
            };
            crate::commands::local::open_path(&path)?;
            if crate::output::json() {
                crate::output::emit(&serde_json::json!({"edited":path}))?;
            }
        }
        ConfigCommand::Path => {
            let path = global_config_path()?;
            if crate::output::json() {
                crate::output::emit(&path)?;
            } else {
                println!("{}", path.display());
            }
        }
        ConfigCommand::Init { global } => {
            if *global && cli.config.is_some() {
                return Err(anyhow!("--config cannot be used with config init --global"));
            }
            let cwd = env::current_dir()?;
            let root = absolute(cli.workspace.as_deref().unwrap_or(&cwd), &cwd)?;
            let path = if *global {
                global_config_path()?
            } else if let Some(path) = &cli.config {
                absolute(path, &cwd)?
            } else {
                root.join(PROJECT_CONFIG)
            };
            let mut value: Value = serde_json::from_str(&config::default_config_text()?)?;
            if *global {
                value["workspace"] = serde_json::to_value(&root)?;
            }
            // Check before writing. Missing directories are created only by explicit init/downloads.
            config::from_value(value.clone(), &root)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("create {}", parent.display()))?;
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .with_context(|| {
                    format!(
                        "create {} (existing configs are never overwritten)",
                        path.display()
                    )
                })?;
            writeln!(file, "{}", serde_json::to_string_pretty(&value)?)?;
            if crate::output::json() {
                crate::output::emit(&serde_json::json!({"created":path}))?;
            } else {
                println!("Created {}", path.display());
            }
        }
        ConfigCommand::Show => {
            let rt = runtime()?;
            let data = serde_json::json!({"workspace":rt.workspace,"global_config":rt.global_config,"project_config":rt.project_config,"legacy_judge_config":rt.legacy_judge,"config":rt.config.effective_json()});
            if crate::output::json() {
                crate::output::emit(&data)?;
            } else {
                println!("{}", serde_json::to_string_pretty(&data)?);
            }
        }
        ConfigCommand::Check => {
            let rt = runtime()?;
            if crate::output::json() {
                crate::output::emit(&serde_json::json!({"valid":true,"workspace":rt.workspace}))?;
            } else {
                println!("Configuration OK (workspace: {})", rt.workspace.display());
            }
        }
    }
    Ok(())
}

fn mutate_config(key: &str, value: Option<&String>, global: bool) -> Result<()> {
    let rt = runtime()?;
    let path = if global {
        global_config_path()?
    } else {
        rt.project_config
            .clone()
            .unwrap_or_else(|| rt.workspace.join(PROJECT_CONFIG))
    };
    fs::create_dir_all(path.parent().unwrap())?;
    let _lock = crate::storage::lock(&path.with_extension("json.lock"))?;
    let mut layer: Value = if path.exists() {
        serde_json::from_slice(&fs::read(&path)?)?
    } else {
        serde_json::json!({})
    };
    let keys: Vec<_> = key.split('.').collect();
    anyhow::ensure!(!keys.iter().any(|k| k.is_empty()), "empty config key");
    anyhow::ensure!(
        global || keys[0] != "workspace",
        "workspace is only allowed in global config"
    );
    let mut current = &mut layer;
    for part in &keys[..keys.len() - 1] {
        if current.get(part).is_none() {
            current
                .as_object_mut()
                .ok_or_else(|| anyhow!("not an object: {part}"))?
                .insert(part.to_string(), serde_json::json!({}));
        }
        current = current.get_mut(part).unwrap();
    }
    let object = current
        .as_object_mut()
        .ok_or_else(|| anyhow!("key parent is not an object"))?;
    if let Some(value) = value {
        object.insert(
            keys.last().unwrap().to_string(),
            serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.clone())),
        );
    } else {
        anyhow::ensure!(
            object.remove(*keys.last().unwrap()).is_some(),
            "key not set in this layer: {key}"
        );
    }
    config::validate_layer(&layer)?;
    if global {
        if let Some(workspace) = layer.get("workspace") {
            let workspace = workspace
                .as_str()
                .ok_or_else(|| anyhow!("workspace must be a string"))?;
            anyhow::ensure!(!workspace.trim().is_empty(), "workspace cannot be empty");
            let root = absolute(Path::new(workspace), path.parent().unwrap())?;
            anyhow::ensure!(
                !root.exists() || root.is_dir(),
                "workspace must be a directory"
            );
        }
    }
    // Re-resolve with this layer replaced, not merged into the old effective snapshot.
    // This also validates inherited values exposed by unset and keeps origin-relative paths.
    config::from_value(normalize_layer(layer.clone(), &path)?, &rt.workspace)?;
    resolve_overridden(
        &rt.workspace,
        Some(&rt.workspace),
        if global {
            rt.project_config.as_deref()
        } else {
            Some(&path)
        },
        &global_config_path()?,
        Some((&path, &layer)),
    )?;
    crate::storage::atomic_write(&path, &serde_json::to_vec_pretty(&layer)?)?;
    if crate::output::json() {
        crate::output::emit(&serde_json::json!({"path":path,"key":key,"changed":true}))?;
    } else {
        println!("Updated {}: {key}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "luogu_workspace_{name}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    #[test]
    fn discovers_ancestor_and_resolves_paths_from_workspace() {
        let root = fixture("ancestor");
        fs::write(root.join(PROJECT_CONFIG), "{}").unwrap();
        let nested = root.join("problems/P1000");
        fs::create_dir_all(&nested).unwrap();
        let rt = resolve(&nested, None, None, &root.join("global.json")).unwrap();
        assert_eq!(rt.workspace, root);
        assert_eq!(rt.config.directories().problems(), root.join("problems"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn global_workspace_applies_from_unrelated_directory() {
        let root = fixture("global");
        let global = root.join("global.json");
        fs::write(
            &global,
            r#"{"workspace":"fixed","network":{"timeout_seconds":45}}"#,
        )
        .unwrap();
        let rt = resolve(&root, None, None, &global).unwrap();
        assert_eq!(rt.workspace, root.join("fixed"));
        assert_eq!(rt.config.network.timeout_seconds, 45);
        assert!(!root.join("fixed").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn explicit_workspace_beats_discovery_and_global_and_merges_sections() {
        let root = fixture("override");
        let fixed = root.join("fixed");
        fs::create_dir(&fixed).unwrap();
        fs::write(root.join(PROJECT_CONFIG), r#"{"source":"ignored.cpp"}"#).unwrap();
        fs::write(
            fixed.join(PROJECT_CONFIG),
            r#"{"network":{"timeout_seconds":12},"testcases":{"directory":"tc"}}"#,
        )
        .unwrap();
        let global = root.join("global.json");
        fs::write(
            &global,
            r#"{"workspace":"ignored","network":{"connect_timeout_seconds":5}}"#,
        )
        .unwrap();
        let rt = resolve(&root, Some(Path::new("fixed")), None, &global).unwrap();
        assert_eq!(rt.workspace, fixed);
        assert_eq!(rt.config.source(), "main.cpp");
        assert_eq!(rt.config.network.timeout_seconds, 12);
        assert_eq!(rt.config.network.connect_timeout_seconds, 5);
        assert_eq!(rt.config.testcases().directory(), "tc");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn explicit_config_is_required_and_templates_follow_their_origin() {
        let root = fixture("template");
        let configs = root.join("configs");
        fs::create_dir(&configs).unwrap();
        let path = configs.join("custom.json");
        let global = root.join("global.json");
        assert!(resolve(&root, None, Some(&path), &global).is_err());
        fs::write(configs.join("template.cpp"), "// template").unwrap();
        fs::write(&path, r#"{"template":{"path":"template.cpp"}}"#).unwrap();
        let rt = resolve(&root, Some(&root), Some(&path), &global).unwrap();
        assert_eq!(rt.workspace, root);
        assert_eq!(rt.config.template(), Some("// template"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn project_overrides_legacy_compiler_and_typoes_are_errors() {
        let root = fixture("legacy");
        let global = root.join("global.json");
        fs::write(
            root.join("judge_cpp.json"),
            r#"{"compiler":"clang++","optimization":"O1"}"#,
        )
        .unwrap();
        fs::write(
            root.join(PROJECT_CONFIG),
            r#"{"judge":{"optimization":"O3"}}"#,
        )
        .unwrap();
        let rt = resolve(&root, None, None, &global).unwrap();
        assert_eq!(rt.config.judge.compiler, "clang++");
        assert_eq!(rt.config.judge.optimization, "O3");
        fs::write(root.join(PROJECT_CONFIG), r#"{"netwrok":{}}"#).unwrap();
        assert!(resolve(&root, None, None, &global).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
