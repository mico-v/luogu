use crate::{cli::TestcaseCommand, config, output, storage, target};
use anyhow::{Context, Result};
use std::{fs, path::Path};
fn validate_name(name: &str) -> Result<()> {
    anyhow::ensure!(
        !name.is_empty()
            && name.len() <= 80
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        "test name must contain only ASCII letters, digits, '-' and '_'"
    );
    Ok(())
}
pub fn run(args: TestcaseCommand) -> Result<()> {
    let cfg = config::load()?;
    let pid = match &args {
        TestcaseCommand::Add { pid, .. }
        | TestcaseCommand::List { pid }
        | TestcaseCommand::Remove { pid, .. } => pid.as_deref(),
    };
    let (pid, path) = target::resolve_problem(pid, cfg.directories().problems())?;
    anyhow::ensure!(path.is_dir(), "problem directory not found");
    let dir = path.join(".luogu-tests");
    let data = match args {
        TestcaseCommand::Add {
            name,
            input,
            expected,
            ..
        } => {
            validate_name(&name)?;
            let input =
                fs::read_to_string(&input).with_context(|| format!("read {}", input.display()))?;
            let expected = fs::read_to_string(&expected)
                .with_context(|| format!("read {}", expected.display()))?;
            fs::create_dir_all(&dir)?;
            let _lock = storage::lock(&path.join(".luogu-judge.lock"))?;
            let dest = dir.join(format!("{name}.in"));
            let ans = dir.join(format!("{name}.ans"));
            anyhow::ensure!(
                !dest.exists() && !ans.exists(),
                "test already exists: {name}"
            );
            // Write expected first; judge scans only committed .in files.
            storage::atomic_write(&ans, expected.as_bytes())?;
            storage::atomic_write(&dest, input.as_bytes())?;
            serde_json::json!({"pid":pid,"added":name})
        }
        TestcaseCommand::Remove { name, .. } => {
            validate_name(&name)?;
            let _lock = storage::lock(&path.join(".luogu-judge.lock"))?;
            let input = dir.join(format!("{name}.in"));
            let ans = dir.join(format!("{name}.ans"));
            anyhow::ensure!(
                input.exists() || ans.exists(),
                "custom test not found: {name}"
            );
            for path in [input, ans] {
                if path.exists() {
                    fs::remove_file(path)?;
                }
            }
            serde_json::json!({"pid":pid,"removed":name})
        }
        TestcaseCommand::List { .. } => {
            let mut tests = Vec::new();
            if dir.is_dir() {
                for entry in fs::read_dir(&dir)? {
                    let path = entry?.path();
                    if path.extension() == Some(std::ffi::OsStr::new("in")) {
                        tests.push(path.file_stem().unwrap().to_string_lossy().into_owned());
                    }
                }
            }
            tests.sort();
            serde_json::json!({"pid":pid,"custom_tests":tests,"official_directory":path.join(Path::new(cfg.testcases().directory()))})
        }
    };
    if output::json() {
        output::emit(&data)
    } else {
        println!("{}", serde_json::to_string_pretty(&data)?);
        Ok(())
    }
}
