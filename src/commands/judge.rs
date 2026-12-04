use crate::{
    cli::JudgeArgs,
    config,
    models::{JudgeCompileInfo, JudgeLogEntry, JudgeTestResult},
    output, process, storage, target,
};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub fn run(args: JudgeArgs) -> Result<()> {
    process::initialize_signals()?;
    if !args.watch {
        return judge_once(&args);
    }
    anyhow::ensure!(
        !output::json(),
        "--watch is interactive; use individual --format json judge calls instead"
    );
    let cfg = config::load()?;
    let base = args
        .base_dir
        .as_deref()
        .unwrap_or_else(|| cfg.directories().problems());
    let (_, dir) = target::resolve_problem(args.pid.as_deref(), base)?;
    let dir = dir.canonicalize()?;
    let interval = Duration::from_millis(cfg.judge.watch_interval_ms);
    crate::progress!("Watching {} (Ctrl-C to stop)", dir.display());
    loop {
        process::check_cancelled()?;
        let mut previous = watch_snapshot(&dir)?;
        if let Err(e) = judge_once(&args) {
            crate::progress!("{e:#}");
        }
        loop {
            process::check_cancelled()?;
            std::thread::sleep(interval);
            let next = watch_snapshot(&dir)?;
            if next != previous {
                // A second stable interval provides debounce; never run concurrently.
                previous = next;
                loop {
                    process::check_cancelled()?;
                    std::thread::sleep(interval);
                    let next = watch_snapshot(&dir)?;
                    if next == previous {
                        break;
                    }
                    previous = next;
                }
                break;
            }
        }
    }
}
fn watch_snapshot(dir: &Path) -> Result<BTreeMap<PathBuf, String>> {
    let mut files = BTreeMap::new();
    fn visit(dir: &Path, files: &mut BTreeMap<PathBuf, String>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".luogu-") && name != ".luogu-tests" {
                continue;
            }
            if name.starts_with(".luogu_") || name.ends_with(".bak") {
                continue;
            }
            let ty = entry.file_type()?;
            if ty.is_dir() {
                visit(&path, files)?;
            } else if ty.is_file() {
                files.insert(path.clone(), crate::problem::checksum(&fs::read(&path)?));
            }
        }
        Ok(())
    }
    visit(dir, &mut files)?;
    Ok(files)
}
fn detect_source(dir: &Path, selected: Option<&str>, default: &str) -> Result<String> {
    if let Some(name) = selected {
        anyhow::ensure!(
            Path::new(name).components().count() == 1 && !name.contains(['/', '\\']),
            "source must be a filename inside the problem directory"
        );
        anyhow::ensure!(dir.join(name).is_file(), "source file not found: {name}");
        return Ok(name.into());
    }
    if dir.join(default).is_file() {
        return Ok(default.into());
    }
    let candidates: Vec<_> = ["main.cpp", "main.cc", "main.cxx", "main.py", "main.rs"]
        .into_iter()
        .filter(|p| dir.join(p).is_file())
        .collect();
    anyhow::ensure!(
        candidates.len() == 1,
        "cannot select a unique source file; use --source (C++, Python, Rust supported)"
    );
    Ok(candidates[0].into())
}
fn binary_path(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        ".luogu_solution.exe"
    } else {
        ".luogu_solution"
    })
}
#[derive(Serialize, Deserialize)]
struct Cache {
    signature: String,
    dependencies: BTreeMap<PathBuf, String>,
    binary: String,
}
fn dependency_paths(text: &str, cwd: &Path) -> Option<Vec<PathBuf>> {
    let text = text.replace("\\\r\n", "").replace("\\\n", "");
    let (_, rest) = text.lines().next()?.split_once(": ")?;
    let mut paths = Vec::new();
    let mut token = String::new();
    let mut chars = rest.chars().chain(std::iter::once(' ')).peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            // Make escapes spaces/backslashes/#; ordinary Windows separators are literal.
            if chars
                .peek()
                .is_some_and(|next| next.is_whitespace() || matches!(next, '\\' | '#' | ':'))
            {
                token.push(chars.next().unwrap());
            } else {
                token.push(c);
            }
        } else if c.is_whitespace() {
            if !token.is_empty() {
                paths.push(cwd.join(&token));
                token.clear();
            }
        } else {
            token.push(c);
        }
    }
    if paths.is_empty() {
        None
    } else {
        Some(paths)
    }
}
fn cache_safe_content(data: &[u8]) -> bool {
    let text = String::from_utf8_lossy(data);
    ![
        "__TIME__",
        "__DATE__",
        "__TIMESTAMP__",
        "env!(",
        "option_env!(",
    ]
    .iter()
    .any(|token| text.contains(token))
}
fn compile(
    dir: &Path,
    source: &str,
    cfg: &config::Config,
    args: &JudgeArgs,
) -> Result<(JudgeCompileInfo, Command)> {
    let extension = Path::new(source)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if extension == "py" {
        let mut cmd = Command::new(&cfg.judge.python);
        cmd.arg(dir.join(source));
        return Ok((
            JudgeCompileInfo {
                cached: false,
                success: true,
                elapsed_seconds: 0.0,
                stderr: String::new(),
            },
            cmd,
        ));
    }
    anyhow::ensure!(
        ["cpp", "cc", "cxx", "rs"].contains(&extension),
        "unsupported source extension: {extension}"
    );
    let rust = extension == "rs";
    let compiler = if rust {
        &cfg.judge.rust_compiler
    } else {
        &cfg.judge.compiler
    };
    let bin = binary_path(dir);
    let dep = dir.join(".luogu-deps.d");
    let cache_file = dir.join(".luogu-compile.json");
    let mut cmd = Command::new(compiler);
    cmd.arg(dir.join(source));
    if rust {
        cmd.args(&cfg.judge.rust_flags)
            .arg(format!("--emit=dep-info={},link", dep.display()));
    } else {
        cmd.arg(format!(
            "-std={}",
            config::parse_cpp_standard(&cfg.judge.cpp_standard)?
        ))
        .arg(format!(
            "-{}",
            config::parse_opt_level(&cfg.judge.optimization)?
        ))
        .args(["-pipe", "-Wall", "-Wextra", "-DLOCAL=1", "-MD", "-MF"])
        .arg(&dep)
        .args(&cfg.judge.extra_flags);
    }
    cmd.args(&args.cflags).arg("-o").arg(&bin);
    let mut env: Vec<_> = std::env::vars_os().collect();
    env.sort();
    let mut version_cmd = Command::new(compiler);
    version_cmd.arg("--version");
    let version = process::run(
        &mut version_cmd,
        dir,
        None,
        cfg.judge.compile_timeout_seconds,
        cfg.judge.compile_output_limit_bytes,
    )?;
    anyhow::ensure!(
        version.status.is_some_and(|s| s.success()) && !version.output_exceeded,
        "compiler version check failed: {}",
        version.stderr
    );
    let executable = crate::commands::local::executable(compiler)
        .context("cannot resolve compiler executable")?;
    let tool_hash = crate::problem::checksum(&fs::read(executable)?);
    let mut signature = crate::problem::checksum(
        format!(
            "{cmd:?}{env:?}{tool_hash}{}{}",
            version.stdout, version.stderr
        )
        .as_bytes(),
    );
    // Conservative C++ cache only. A bounded preprocessor probe also detects newly
    // introduced/shadowing includes, which dep-info hashes alone cannot detect.
    let mut cache_allowed = !rust
        && cfg.judge.cache
        && !args.no_cache
        && args.cflags.is_empty()
        && cfg.judge.extra_flags.is_empty();
    if cache_allowed {
        let mut probe = Command::new(compiler);
        probe
            .arg(dir.join(source))
            .arg(format!(
                "-std={}",
                config::parse_cpp_standard(&cfg.judge.cpp_standard)?
            ))
            .arg(format!(
                "-{}",
                config::parse_opt_level(&cfg.judge.optimization)?
            ))
            .args(["-DLOCAL=1", "-E", "-P"]);
        let preprocessed = process::run(
            &mut probe,
            dir,
            None,
            cfg.judge.compile_timeout_seconds,
            cfg.judge.compile_output_limit_bytes,
        )?;
        if preprocessed.status.is_some_and(|s| s.success()) && !preprocessed.output_exceeded {
            signature = crate::problem::checksum(
                format!(
                    "{signature}{}",
                    crate::problem::checksum(&preprocessed.stdout_bytes)
                )
                .as_bytes(),
            );
        } else {
            cache_allowed = false;
        }
    }
    if cache_allowed {
        let cached: Option<Cache> = fs::read(&cache_file)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok());
        if cached.is_some_and(|c| {
            c.signature == signature
                && fs::read(&bin).is_ok_and(|v| crate::problem::checksum(&v) == c.binary)
                && !c.dependencies.is_empty()
                && c.dependencies.iter().all(|(p, h)| {
                    fs::read(p)
                        .is_ok_and(|v| crate::problem::checksum(&v) == *h && cache_safe_content(&v))
                })
        }) {
            crate::progress!("Compile cache hit");
            return Ok((
                JudgeCompileInfo {
                    cached: true,
                    success: true,
                    elapsed_seconds: 0.0,
                    stderr: String::new(),
                },
                Command::new(bin),
            ));
        }
    }
    let start = Instant::now();
    // Never execute a stale binary after a failed compilation.
    if cache_file.exists() {
        fs::remove_file(&cache_file)?;
    }
    if dep.exists() {
        fs::remove_file(&dep)?;
    }
    let result = process::run(
        &mut cmd,
        dir,
        None,
        cfg.judge.compile_timeout_seconds,
        cfg.judge.compile_output_limit_bytes,
    )?;
    let success = !result.output_exceeded && result.status.is_some_and(|s| s.success());
    let mut stderr = result.stderr;
    if result.output_exceeded {
        stderr.push_str("\ncompiler output limit exceeded");
    } else if result.status.is_none() {
        stderr.push_str("\ncompiler timeout");
    }
    if success && cache_allowed {
        let paths = fs::read_to_string(&dep)
            .ok()
            .and_then(|text| dependency_paths(&text, dir));
        if let Some(paths) = paths {
            let mut dependencies = BTreeMap::new();
            let mut valid = true;
            for path in paths {
                match fs::read(&path) {
                    Ok(v) => {
                        if !cache_safe_content(&v) {
                            valid = false;
                            break;
                        }
                        dependencies.insert(path, crate::problem::checksum(&v));
                    }
                    Err(_) => {
                        valid = false;
                        break;
                    }
                }
            }
            if valid {
                storage::atomic_write(
                    &cache_file,
                    &serde_json::to_vec(&Cache {
                        signature,
                        dependencies,
                        binary: crate::problem::checksum(&fs::read(&bin)?),
                    })?,
                )?;
            }
        }
    }
    Ok((
        JudgeCompileInfo {
            cached: false,
            success,
            elapsed_seconds: start.elapsed().as_secs_f64(),
            stderr,
        },
        Command::new(bin),
    ))
}
fn collect_samples(
    dir: &Path,
    cfg: &config::Config,
    stem: &str,
) -> Result<Vec<(String, PathBuf, PathBuf)>> {
    let tc = cfg.testcases();
    let root = dir.join(tc.directory());
    let re = tc.input_regex()?;
    let mut official = Vec::new();
    if root.is_dir() {
        for entry in fs::read_dir(&root)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let Some(caps) = re.captures(name) else {
                continue;
            };
            if caps.name("fnoext").is_some_and(|s| s.as_str() != stem) {
                continue;
            }
            let Some(n) = caps
                .name("tcnum")
                .and_then(|s| s.as_str().parse::<usize>().ok())
            else {
                continue;
            };
            official.push((
                n,
                name.to_string(),
                path.clone(),
                tc.output_path(&root, stem, n),
            ));
        }
    }
    official.sort_by_key(|t| t.0);
    let mut samples: Vec<_> = official.into_iter().map(|(_, n, i, o)| (n, i, o)).collect();
    let custom = dir.join(".luogu-tests");
    let mut extra = Vec::new();
    if custom.is_dir() {
        for entry in fs::read_dir(custom)? {
            let p = entry?.path();
            if p.extension().is_some_and(|e| e == "in") {
                extra.push((
                    format!("custom/{}", p.file_stem().unwrap().to_string_lossy()),
                    p.clone(),
                    p.with_extension("ans"),
                ));
            }
        }
    }
    extra.sort_by(|a, b| a.0.cmp(&b.0));
    samples.extend(extra);
    Ok(samples)
}
fn judge_once(args: &JudgeArgs) -> Result<()> {
    let cfg = config::load()?;
    let timeout = args.timeout.unwrap_or(cfg.judge.timeout_seconds);
    config::validate_timeout(timeout)?;
    let base = args
        .base_dir
        .as_deref()
        .unwrap_or_else(|| cfg.directories().problems());
    let (pid, path) = target::resolve_problem(args.pid.as_deref(), base)?;
    let dir = path
        .canonicalize()
        .with_context(|| format!("problem directory {}", path.display()))?;
    let dir = storage::compiler_path(&dir);
    let _guard = storage::lock(&dir.join(".luogu-judge.lock"))?;
    if let Ok(manifest) = crate::problem::read_manifest(&dir) {
        storage::upsert_problem_records([manifest.record])?;
    }
    let source = detect_source(&dir, args.source.as_deref(), cfg.source())?;
    let stem = Path::new(&source)
        .file_stem()
        .and_then(|s| s.to_str())
        .context("invalid source")?;
    let mut samples = collect_samples(&dir, &cfg, stem)?;
    let suite_count = samples.len();
    if !args.tests.is_empty() {
        for selected in &args.tests {
            anyhow::ensure!(
                samples.iter().any(|s| &s.0 == selected),
                "unknown test: {selected}"
            );
        }
        samples.retain(|s| args.tests.contains(&s.0));
    }
    if args.rerun_failed {
        let last = storage::read_judge_logs_filtered(1, Some(&pid))?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("no prior local results"))?;
        let names: Vec<_> = last
            .tests
            .into_iter()
            .filter(|t| t.status != "AC")
            .map(|t| t.name)
            .collect();
        samples.retain(|s| names.contains(&s.0));
    }
    anyhow::ensure!(
        !samples.is_empty(),
        "no matching testcases (or no failed tests to rerun)"
    );
    let (compile, mut cmd) = compile(&dir, &source, &cfg, args)?;
    let mut tests = Vec::new();
    if compile.success {
        for (name, input, expected) in samples {
            let test = if !expected.is_file() {
                JudgeTestResult {
                    name,
                    status: "NO_EXPECTED".into(),
                    time_ms: None,
                    message: format!("missing {}", expected.display()),
                }
            } else {
                let expected = fs::read_to_string(&expected)?;
                let result = process::run(
                    &mut cmd,
                    &dir,
                    Some(&input),
                    timeout,
                    cfg.judge.output_limit_bytes,
                )?;
                let (status, message) = if result.output_exceeded {
                    ("OLE", "output limit exceeded".into())
                } else if result.status.is_none() {
                    ("TLE", format!("timeout after {timeout:.2}s"))
                } else if !result.status.unwrap().success() {
                    (
                        "RE",
                        format!(
                            "exit {:?}\n{}",
                            result.status.unwrap().code(),
                            result.stderr
                        ),
                    )
                } else if if args.exact || cfg.judge.comparison == "exact" {
                    result.stdout_bytes == expected.as_bytes()
                } else {
                    result
                        .stdout
                        .split_whitespace()
                        .eq(expected.split_whitespace())
                } {
                    ("AC", "local tests passed (not online AC)".into())
                } else {
                    (
                        "WA",
                        format!(
                            "--- expected\n{}\n+++ actual\n{}",
                            truncate(&expected),
                            truncate(&result.stdout)
                        ),
                    )
                };
                JudgeTestResult {
                    name,
                    status: status.into(),
                    time_ms: Some(result.elapsed_ms),
                    message,
                }
            };
            let failed = test.status != "AC";
            tests.push(test);
            if failed && args.fail_fast {
                break;
            }
        }
    }
    let pass_count = tests.iter().filter(|t| t.status == "AC").count();
    let test_count = tests.len();
    let success = compile.success && test_count > 0 && test_count == pass_count;
    let status = if !compile.success {
        "COMPILE_ERROR"
    } else if success {
        "AC"
    } else {
        "FAILED"
    };
    let entry = JudgeLogEntry {
        source: Some(source),
        partial: test_count < suite_count,
        skipped_count: suite_count - test_count,
        timestamp: chrono::Utc::now().to_rfc3339(),
        pid,
        status: status.into(),
        success,
        pass_count,
        test_count,
        compile,
        tests,
    };
    storage::append_judge_log(&entry)?;
    if output::json() {
        output::emit_result(&entry, success)?;
    } else {
        if !entry.compile.stderr.is_empty() {
            crate::progress!("{}", entry.compile.stderr);
        }
        for test in &entry.tests {
            println!(
                "[{}] {} ({:.1}ms)",
                test.name,
                test.status,
                test.time_ms.unwrap_or(0.0)
            );
            if test.status != "AC" {
                println!("{}", test.message);
            }
        }
        println!(
            "{} - {}/{} {} (local tests only)",
            entry.pid, pass_count, test_count, entry.status
        );
    }
    if success {
        Ok(())
    } else {
        Err(output::failure(
            if entry.compile.success { 2 } else { 1 },
            "local judge failed",
        ))
    }
}
fn truncate(s: &str) -> String {
    let mut out: String = s.chars().take(4000).collect();
    if out.len() < s.len() {
        out.push_str("\n… truncated");
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_escaped_dependency_names() {
        let p = super::dependency_paths(
            "out: main.cpp include\\ space.h \\\n header.h\n",
            std::path::Path::new("/root"),
        )
        .unwrap();
        assert_eq!(p.len(), 3);
        assert!(p[1].ends_with("include space.h"));
    }
    #[test]
    fn dependency_paths_preserve_windows_separators_and_escaped_spaces() {
        let paths = super::dependency_paths(
            r"C:\work\out.exe: C:\work\main.cpp C:\work\include\ space.h",
            std::path::Path::new("."),
        )
        .unwrap();
        assert_eq!(paths.len(), 2);
        assert!(paths[0].to_string_lossy().ends_with(r"C:\work\main.cpp"));
        assert!(paths[1]
            .to_string_lossy()
            .ends_with(r"C:\work\include space.h"));
    }
}
