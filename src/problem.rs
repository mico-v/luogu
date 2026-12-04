//! Durable problem download manifest and source-safe materialization.
use crate::{
    config,
    models::{ParsedProblem, ProblemRecord},
    storage,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
pub const MANIFEST: &str = ".luogu-problem.json";
#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub layout: Option<String>,
    pub record: ProblemRecord,
    pub files: BTreeMap<String, String>,
}
pub fn checksum(bytes: &[u8]) -> String {
    // Deterministic, non-cryptographic content fingerprint (not a trust boundary).
    let mut hash = 0xcbf29ce484222325u64;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}
pub fn difficulty_label(level: Option<i32>) -> String {
    match level.unwrap_or(0) {
        0 => "暂无评定",
        1 => "入门",
        2 => "普及-",
        3 => "普及/提高-",
        4 => "普及+/提高",
        5 => "提高+/省选-",
        6 => "省选/NOI-",
        7 => "NOI/NOI+/CTSC",
        _ => "未知",
    }
    .into()
}
pub fn read_manifest(dir: &Path) -> Result<Manifest> {
    let m: Manifest = serde_json::from_slice(&fs::read(dir.join(MANIFEST))?)?;
    storage::validate_problem_id(&m.record.pid)?;
    anyhow::ensure!(m.version == 1, "unsupported problem manifest version");
    for key in m.files.keys() {
        safe_relative(key)?;
    }
    Ok(m)
}
fn safe_relative(name: &str) -> Result<()> {
    anyhow::ensure!(
        !name.contains('\\')
            && !name.is_empty()
            && Path::new(name)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "unsafe manifest path: {name}"
    );
    Ok(())
}
pub fn complete(dir: &Path) -> bool {
    read_manifest(dir).is_ok_and(|m| {
        !m.files.is_empty()
            && m.files
                .iter()
                .all(|(p, h)| fs::read(dir.join(p)).is_ok_and(|v| checksum(&v) == *h))
    })
}
fn layout_fingerprint(cfg: &config::Config) -> Result<String> {
    Ok(checksum(&serde_json::to_vec(
        &serde_json::json!({"source":cfg.source(),"testcases":cfg.testcases()}),
    )?))
}
pub fn fetch(pid: &str, base: &Path, force: bool) -> Result<bool> {
    let dir = storage::problem_dir(base, pid)?;
    let cfg = config::load()?;
    if !force
        && complete(&dir)
        && read_manifest(&dir)?.layout.as_deref() == Some(&layout_fingerprint(&cfg)?)
    {
        storage::upsert_problem_records([read_manifest(&dir)?.record])?;
        return Ok(false);
    }
    let problem = crate::net::fetch_problem(pid)?;
    anyhow::ensure!(
        problem.pid.eq_ignore_ascii_case(pid),
        "server returned unexpected problem ID"
    );
    write(&problem, base)?;
    Ok(true)
}
pub fn write(problem: &ParsedProblem, base: &Path) -> Result<()> {
    let cfg = config::load()?;
    let record = materialize(problem, base, &cfg)?;
    storage::upsert_problem_records([record])
}
fn materialize(
    problem: &ParsedProblem,
    base: &Path,
    cfg: &config::Config,
) -> Result<ProblemRecord> {
    let dir = storage::problem_dir(base, &problem.pid)?;
    fs::create_dir_all(&dir)?;
    let _guard = storage::lock(&dir.join(".luogu-judge.lock"))?;
    // This is the only source scaffolding path. create_new never truncates code.
    if let Some(template) = cfg.template() {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(cfg.source()))
        {
            Ok(mut file) => file.write_all(template.as_bytes())?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut files = BTreeMap::new();
    files.insert("T.md".to_string(), problem.markdown.as_bytes().to_vec());
    let stem = Path::new(cfg.source())
        .file_stem()
        .and_then(|s| s.to_str())
        .context("invalid source stem")?;
    let tc = cfg.testcases();
    for (n, (input, output)) in problem.samples.iter().enumerate() {
        for (path, value) in [
            (tc.input_path(Path::new(tc.directory()), stem, n), input),
            (tc.output_path(Path::new(tc.directory()), stem, n), output),
        ] {
            let key = path.to_string_lossy().replace('\\', "/");
            safe_relative(&key)?;
            files.insert(key, value.as_bytes().to_vec());
        }
    }
    let old = read_manifest(&dir).ok();
    let mut hashes = BTreeMap::new();
    for (name, data) in &files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if let Ok(previous) = fs::read(&path) {
            // Preserve edits/legacy user-created data before refreshing generated files.
            if previous != *data
                && old.as_ref().and_then(|m| m.files.get(name)) != Some(&checksum(&previous))
            {
                let backup = path.with_file_name(format!(
                    "{}.{}.bak",
                    path.file_name().unwrap().to_string_lossy(),
                    chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
                ));
                let mut f = fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&backup)?;
                f.write_all(&previous)?;
                f.sync_all()?;
                crate::progress!("Preserved modified file: {}", backup.display());
            }
        }
        storage::atomic_write(&path, data)?;
        hashes.insert(name.clone(), checksum(data));
    }
    // Delete stale official files only if their content still matches our old manifest.
    if let Some(old) = old {
        for (name, hash) in old.files {
            if !files.contains_key(&name) && dir.join(&name).is_file() {
                let path = dir.join(name);
                if checksum(&fs::read(&path)?) == hash {
                    fs::remove_file(path)?;
                } else {
                    let backup = path.with_file_name(format!(
                        "{}.{}.bak",
                        path.file_name().unwrap().to_string_lossy(),
                        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
                    ));
                    fs::rename(&path, &backup)?;
                    crate::progress!("Preserved obsolete modified sample: {}", backup.display());
                }
            }
        }
    }
    let record = ProblemRecord {
        pid: problem.pid.clone(),
        title: problem.title.clone(),
        difficulty: problem.difficulty,
        difficulty_label: difficulty_label(problem.difficulty),
        time_limit_ms: problem.limits_time_ms,
        memory_limit_kb: problem.limits_memory_kb,
        tags: problem.tags.clone(),
        fetched_at: chrono::Utc::now().to_rfc3339(),
        url: format!("https://www.luogu.com.cn/problem/{}", problem.pid),
    };
    // Commit marker last. Interrupted downloads are incomplete and resumable.
    storage::atomic_write(
        &dir.join(MANIFEST),
        &serde_json::to_vec_pretty(&Manifest {
            version: 1,
            layout: Some(layout_fingerprint(cfg)?),
            record: record.clone(),
            files: hashes,
        })?,
    )?;
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (std::path::PathBuf, ParsedProblem, config::Config) {
        let root = std::env::temp_dir().join(format!(
            "luogu_manifest_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let cfg = config::from_value(
            serde_json::json!({"template":{"code":"// template"}}),
            &root,
        )
        .unwrap();
        let p = ParsedProblem {
            pid: "P1000".into(),
            title: "test".into(),
            difficulty: None,
            limits_time_ms: None,
            limits_memory_kb: None,
            tags: vec![],
            markdown: "statement".into(),
            samples: vec![("1".into(), "2".into()), ("3".into(), "4".into())],
            provider: None,
            total_accepted: None,
            total_submit: None,
        };
        (root, p, cfg)
    }
    #[test]
    fn refresh_never_overwrites_source_or_custom_tests_and_recovers_missing_files() {
        let (root, mut p, cfg) = fixture();
        let dir = root.join("P1000");
        materialize(&p, &root, &cfg).unwrap();
        assert!(complete(&dir));
        fs::write(dir.join("main.cpp"), "// user solution").unwrap();
        fs::create_dir(dir.join(".luogu-tests")).unwrap();
        fs::write(dir.join(".luogu-tests/user.in"), "custom").unwrap();
        fs::remove_file(dir.join("testcases/main.0.ans")).unwrap();
        assert!(!complete(&dir));
        materialize(&p, &root, &cfg).unwrap();
        assert!(complete(&dir));
        p.samples.pop();
        p.markdown = "updated".into();
        materialize(&p, &root, &cfg).unwrap();
        assert!(!dir.join("testcases/main.1.in").exists());
        assert_eq!(
            fs::read_to_string(dir.join("main.cpp")).unwrap(),
            "// user solution"
        );
        assert_eq!(
            fs::read_to_string(dir.join(".luogu-tests/user.in")).unwrap(),
            "custom"
        );
        assert!(complete(&dir));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn edited_legacy_samples_are_backed_up_before_refresh() {
        let (root, p, cfg) = fixture();
        let dir = root.join("P1000");
        fs::create_dir_all(dir.join("testcases")).unwrap();
        fs::write(dir.join("testcases/main.0.in"), "user legacy data").unwrap();
        materialize(&p, &root, &cfg).unwrap();
        let backups: Vec<_> = fs::read_dir(dir.join("testcases"))
            .unwrap()
            .map(|p| p.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "bak"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), "user legacy data");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn manifests_reject_unsafe_paths() {
        for path in ["../escape", "/tmp/file", r"C:\escape", "a/../../escape", ""] {
            assert!(safe_relative(path).is_err());
        }
        assert!(safe_relative("testcases/main.0.in").is_ok());
        assert_eq!(checksum(b""), "cbf29ce484222325");
    }
}
