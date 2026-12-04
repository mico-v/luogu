use crate::config;
use crate::models::{JudgeLogEntry, ProblemRecord};
use anyhow::{Context, Result};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

const PROBLEMS_FILE: &str = "problems.json";
const LOG_FILE: &str = "judge_log.jsonl";
const LEGACY_PROBLEMS_DIR: &str = "problem";
const DEFAULT_PROBLEMS_DIR: &str = "problems";

fn app_dir() -> Result<PathBuf> {
    Ok(config::load()?.directories().state().to_path_buf())
}

fn ensure_app_dir() -> Result<PathBuf> {
    let dir = app_dir()?;
    fs::create_dir_all(&dir).with_context(|| format!("create app dir {}", dir.display()))?;
    Ok(dir)
}

pub fn load_problem_map() -> Result<BTreeMap<String, ProblemRecord>> {
    let path = app_dir()?.join(PROBLEMS_FILE);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let map: BTreeMap<String, ProblemRecord> =
        serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
    Ok(map)
}

/// Merge only changed records under a cross-process lock; never save a stale snapshot.
pub fn upsert_problem_records(records: impl IntoIterator<Item = ProblemRecord>) -> Result<()> {
    let dir = ensure_app_dir()?;
    let _guard = lock(&dir.join("metadata.lock"))?;
    let mut map = load_problem_map()?;
    for record in records {
        map.insert(record.pid.clone(), record);
    }
    let text = serde_json::to_vec_pretty(&map)?;
    atomic_write(&dir.join(PROBLEMS_FILE), &text)
}

/// OS advisory lock is released even on panic/process termination.
pub fn lock(path: &Path) -> Result<std::fs::File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .with_context(|| format!("open lock {}", path.display()))?;
    file.lock()
        .with_context(|| format!("lock {}", path.display()))?;
    Ok(file)
}

pub fn append_judge_log(entry: &JudgeLogEntry) -> Result<()> {
    let dir = ensure_app_dir()?;
    let _guard = lock(&dir.join("history.lock"))?;
    let path = dir.join(LOG_FILE);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("open {}", path.display()))?;
    writeln!(file, "{}", serde_json::to_string(entry)?)?;
    Ok(())
}

pub fn read_judge_logs_filtered(limit: usize, pid: Option<&str>) -> Result<Vec<JudgeLogEntry>> {
    let path = app_dir()?.join(LOG_FILE);
    if limit == 0 || !path.exists() {
        return Ok(Vec::new());
    }
    let file = OpenOptions::new().read(true).open(&path)?;
    let reader = BufReader::new(file);
    let mut entries = VecDeque::new();
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let entry: JudgeLogEntry = match serde_json::from_value(value) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if pid.is_some_and(|pid| !entry.pid.eq_ignore_ascii_case(pid)) {
            continue;
        }
        if entries.len() == limit {
            entries.pop_front();
        }
        entries.push_back(entry);
    }
    Ok(entries.into_iter().rev().collect())
}

/// Keep just one result per problem while streaming the entire history.
/// Status pages must not materialize every historical testcase/diff in memory.
pub fn latest_judge_logs() -> Result<BTreeMap<String, JudgeLogEntry>> {
    let path = app_dir()?.join(LOG_FILE);
    let mut latest = BTreeMap::new();
    if !path.is_file() {
        return Ok(latest);
    }
    for line in BufReader::new(std::fs::File::open(&path)?).lines() {
        if let Ok(entry) = serde_json::from_str::<JudgeLogEntry>(&line?) {
            latest.insert(entry.pid.to_ascii_uppercase(), entry);
        }
    }
    Ok(latest)
}

/// Problem IDs are also directory names; never accept path traversal from CLI/API payloads.
pub fn validate_problem_id(pid: &str) -> Result<()> {
    if pid.is_empty()
        || !pid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        anyhow::bail!("invalid problem ID: {pid:?}");
    }
    Ok(())
}

/// Replace a complete JSON snapshot without exposing a partially written file.
pub fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("path has no filename"))?
        .to_string_lossy();
    let temp = path.with_file_name(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(content)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.with_context(|| format!("write {} atomically", path.display()))
}

pub fn problem_dir(base_dir: &Path, pid: &str) -> Result<PathBuf> {
    validate_problem_id(pid)?;
    Ok(base_dir.join(pid))
}

/// Move the old singular problem directory to the current default when safe.
///
/// When both directories exist we leave them untouched because one may contain
/// a solution that the other does not.
pub fn migrate_legacy_problem_root(base_dir: &Path) -> Result<()> {
    if base_dir.file_name() != Some(std::ffi::OsStr::new(DEFAULT_PROBLEMS_DIR)) {
        return Ok(());
    }
    let workspace = &crate::workspace::runtime()?.workspace;
    if base_dir != workspace.join(DEFAULT_PROBLEMS_DIR) {
        return Ok(());
    }
    migrate_problem_root(&workspace.join(LEGACY_PROBLEMS_DIR), base_dir)
}

fn migrate_problem_root(legacy_dir: &Path, current_dir: &Path) -> Result<()> {
    if !legacy_dir.exists() {
        return Ok(());
    }

    if current_dir.exists() {
        crate::progress!(
            "warning: both {} and {} exist; merge the legacy directory manually to avoid duplicate workspaces",
            legacy_dir.display(),
            current_dir.display()
        );
        return Ok(());
    }

    fs::rename(legacy_dir, current_dir).with_context(|| {
        format!(
            "migrate {} to {}",
            legacy_dir.display(),
            current_dir.display()
        )
    })
}

/// GCC on Windows does not consistently accept std's verbatim path prefix.
pub fn compiler_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "luogu_storage_{name}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migrates_legacy_problem_root_when_current_is_absent() {
        let root = temp_dir("migrate");
        let legacy = root.join("problem");
        let current = root.join("problems");
        fs::create_dir_all(legacy.join("P1000")).unwrap();
        fs::write(legacy.join("P1000/main.cpp"), "// solution\n").unwrap();

        migrate_problem_root(&legacy, &current).unwrap();

        assert!(!legacy.exists());
        assert_eq!(
            fs::read_to_string(current.join("P1000/main.cpp")).unwrap(),
            "// solution\n"
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn leaves_both_problem_roots_untouched_when_both_exist() {
        let root = temp_dir("both");
        let legacy = root.join("problem");
        let current = root.join("problems");
        fs::create_dir_all(legacy.join("P1000")).unwrap();
        fs::create_dir_all(current.join("P1000")).unwrap();
        fs::write(legacy.join("P1000/main.cpp"), "legacy\n").unwrap();
        fs::write(current.join("P1000/main.cpp"), "current\n").unwrap();

        migrate_problem_root(&legacy, &current).unwrap();

        assert_eq!(
            fs::read_to_string(legacy.join("P1000/main.cpp")).unwrap(),
            "legacy\n"
        );
        assert_eq!(
            fs::read_to_string(current.join("P1000/main.cpp")).unwrap(),
            "current\n"
        );
        fs::remove_dir_all(root).ok();
    }
    #[test]
    fn atomic_snapshot_replaces_existing_file_without_temp_artifacts() {
        let root = temp_dir("atomic");
        let path = root.join("map.json");
        atomic_write(&path, b"old").unwrap();
        atomic_write(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn problem_ids_cannot_escape_problem_root() {
        for pid in [
            "",
            "..",
            "../P1000",
            "P1000/other",
            "C:\\temp",
            "/tmp/problem",
        ] {
            assert!(validate_problem_id(pid).is_err());
        }
        for pid in ["P1000", "CF1A", "AT_abc001_1", "UVA100"] {
            assert!(validate_problem_id(pid).is_ok());
        }
    }
}
