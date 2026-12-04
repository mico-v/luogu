use crate::cli::JudgeArgs;
use crate::config::{parse_cpp_standard, parse_opt_level};
use crate::models::{JudgeCompileInfo, JudgeLogEntry, JudgeTestResult};
use crate::storage;
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use colored::Colorize;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn normalize_text(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}

fn truncate_line(s: &str, limit: usize) -> String {
    if s.chars().count() <= limit {
        return s.to_string();
    }
    let mut out = String::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx >= limit {
            break;
        }
        out.push(ch);
    }
    out.push_str("...");
    out
}

fn build_diff_message(expected: &str, actual: &str) -> String {
    let exp_lines: Vec<&str> = expected.lines().collect();
    let act_lines: Vec<&str> = actual.lines().collect();
    let max_len = exp_lines.len().max(act_lines.len());

    let mut diff_lines = Vec::new();
    diff_lines.push("--- expected".to_string());
    diff_lines.push("+++ actual".to_string());

    for i in 0..max_len {
        let e = exp_lines.get(i).copied().unwrap_or("");
        let a = act_lines.get(i).copied().unwrap_or("");
        if e == a {
            continue;
        }
        if !e.is_empty() {
            diff_lines.push(format!("-{:>4} | {}", i + 1, truncate_line(e, 200)));
        } else {
            diff_lines.push(format!("-{:>4} | <EOF>", i + 1));
        }
        if !a.is_empty() {
            diff_lines.push(format!("+{:>4} | {}", i + 1, truncate_line(a, 200)));
        } else {
            diff_lines.push(format!("+{:>4} | <EOF>", i + 1));
        }
    }

    if diff_lines.len() > 2 {
        return diff_lines.join("\n");
    }

    // Fallback for whitespace/token differences.
    format!(
        "token mismatch\nexpected(tokens): {:?}\nactual(tokens):   {:?}",
        normalize_text(expected),
        normalize_text(actual)
    )
}

#[derive(Debug)]
struct CompileConfig {
    compiler: String,
    source: String,
    cpp_std: String,
    optimization: String,
    extra_flags: Vec<String>,
}

fn load_cpp_compile_config() -> Result<CompileConfig> {
    let cfg = crate::config::load()?.judge;
    Ok(CompileConfig {
        compiler: cfg.compiler.trim().to_string(),
        source: String::new(),
        cpp_std: parse_cpp_standard(&cfg.cpp_standard)?.to_string(),
        optimization: parse_opt_level(&cfg.optimization)?.to_string(),
        extra_flags: cfg.extra_flags,
    })
}

fn detect_cpp_source(
    problem_dir: &Path,
    source_override: Option<&str>,
    default_source: &str,
) -> Result<String> {
    if let Some(src) = source_override {
        let source_path = problem_dir.join(src);
        if !source_path.exists() {
            return Err(anyhow!("source file not found: {}", source_path.display()));
        }
        if !(src.ends_with(".cpp") || src.ends_with(".cc") || src.ends_with(".cxx")) {
            return Err(anyhow!("unsupported file extension: {}", src));
        }
        return Ok(src.to_string());
    }

    // Prefer the configured source filename, then the conventional names.
    let mut candidates: Vec<&str> = vec![default_source];
    for candidate in ["main.cpp", "main.cc", "main.cxx"] {
        if candidate != default_source {
            candidates.push(candidate);
        }
    }
    for candidate in candidates {
        if problem_dir.join(candidate).exists() {
            return Ok(candidate.to_string());
        }
    }

    Err(anyhow!(
        "no C++ source file found (configured: {default_source}, or main.cpp/main.cc/main.cxx)"
    ))
}

fn compile_cpp(
    problem_dir: &Path,
    cfg: &CompileConfig,
    cflags: &[String],
) -> Result<JudgeCompileInfo> {
    let src_path = problem_dir.join(&cfg.source);
    let bin_path = solution_binary_path(problem_dir);
    let start = Instant::now();

    let mut cmd = Command::new(&cfg.compiler);
    cmd.arg(&src_path)
        .arg(format!("-std={}", cfg.cpp_std))
        .arg(format!("-{}", cfg.optimization))
        .arg("-pipe")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-DLOCAL=1")
        .arg("-o")
        .arg(&bin_path);

    for flag in &cfg.extra_flags {
        cmd.arg(flag);
    }

    for flag in cflags {
        cmd.arg(flag);
    }

    let out = cmd
        .output()
        .with_context(|| format!("run compiler {}", cfg.compiler))?;
    let elapsed = start.elapsed().as_secs_f64();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();

    Ok(JudgeCompileInfo {
        success: out.status.success(),
        elapsed_seconds: elapsed,
        stderr,
    })
}

fn collect_samples(
    problem_dir: &std::path::Path,
    testcases: &crate::config::TestcasesConfig,
    source_stem: &str,
) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = problem_dir.join(testcases.directory());
    let re = match testcases.input_regex() {
        Ok(re) => re,
        Err(_) => return Vec::new(),
    };

    let mut found: Vec<(usize, std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = match path.file_name().and_then(|s| s.to_str()) {
                Some(name) => name,
                None => continue,
            };
            let caps = match re.captures(name) {
                Some(caps) => caps,
                None => continue,
            };
            let fnoext = caps
                .name("fnoext")
                .map(|m| m.as_str())
                .unwrap_or(source_stem);
            let tcnum: usize = match caps.name("tcnum").and_then(|m| m.as_str().parse().ok()) {
                Some(n) => n,
                None => continue,
            };
            let output = testcases.output_path(&dir, fnoext, tcnum);
            found.push((tcnum, path, output));
        }
    }
    found.sort_by_key(|(n, _, _)| *n);
    found
        .into_iter()
        .map(|(_, input, output)| (input, output))
        .collect()
}

fn solution_binary_path(problem_dir: &Path) -> std::path::PathBuf {
    problem_dir.join(if cfg!(windows) {
        ".luogu_solution.exe"
    } else {
        ".luogu_solution"
    })
}

struct SampleOutput {
    status: Option<std::process::ExitStatus>,
    stdout: String,
    output_exceeded: bool,
    elapsed_ms: f64,
}

// Use files instead of pipes: waiting before draining pipes used to deadlock on
// large output, and keeping stdin open used to hang solutions that read until EOF.
fn run_sample(
    binary: &Path,
    problem_dir: &Path,
    input: &Path,
    timeout: f64,
    limit: u64,
) -> Result<SampleOutput> {
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let scratch = std::env::temp_dir().join(format!(
        "luogu_judge_{}_{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    fs::create_dir(&scratch).context("create judge output directory")?;
    let scratch = Scratch(scratch);
    let out_path = scratch.0.join("stdout");
    let err_path = scratch.0.join("stderr");
    let stdout = fs::File::create(&out_path)?;
    let stderr = fs::File::create(&err_path)?;
    let start = Instant::now();
    let mut child = Command::new(binary)
        .current_dir(problem_dir)
        .stdin(Stdio::from(
            fs::File::open(input).with_context(|| format!("read sample {}", input.display()))?,
        ))
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .with_context(|| format!("spawn {}", binary.display()))?;
    let duration = Duration::from_secs_f64(timeout);
    let mut output_exceeded = false;
    let status = loop {
        let output_size = fs::metadata(&out_path)
            .and_then(|out| fs::metadata(&err_path).map(|err| out.len().saturating_add(err.len())));
        let output_size = match output_size {
            Ok(size) => size,
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err).context("inspect judge output");
            }
        };
        if output_size > limit {
            output_exceeded = true;
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err).context("wait for solution");
            }
        }
        let remaining = duration.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            break None;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    // Recheck after process termination (it may have exited between checks).
    output_exceeded |= fs::metadata(&out_path)?
        .len()
        .saturating_add(fs::metadata(&err_path)?.len())
        > limit;
    let mut output = Vec::new();
    fs::File::open(&out_path)?
        .take(limit)
        .read_to_end(&mut output)?;
    Ok(SampleOutput {
        status,
        stdout: String::from_utf8_lossy(&output).into_owned(),
        output_exceeded,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

pub fn run(args: JudgeArgs) -> Result<()> {
    let project_cfg = crate::config::load()?;
    let timeout_seconds = args.timeout.unwrap_or(project_cfg.judge.timeout_seconds);
    crate::config::validate_timeout(timeout_seconds)?;
    let base_dir = args
        .base_dir
        .as_deref()
        .unwrap_or_else(|| project_cfg.directories().problems());
    storage::migrate_legacy_problem_root(base_dir)?;
    let pid = args.pid.trim().to_uppercase();
    crate::storage::validate_problem_id(&pid)?;
    let problem_dir = storage::problem_dir(base_dir, &pid)?;
    if !problem_dir.exists() {
        return Err(anyhow!("problem dir not found: {}", problem_dir.display()));
    }

    let problem_dir = fs::canonicalize(&problem_dir).context("resolve problem directory")?;
    let mut config = load_cpp_compile_config()?;
    config.source = detect_cpp_source(&problem_dir, args.source.as_deref(), project_cfg.source())?;
    let source_stem = Path::new(&config.source)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("invalid source filename: {}", config.source))?
        .to_string();

    eprintln!(
        "{} Compiling C++ with {} -{} ({}) ...",
        "⚙".cyan(),
        config.cpp_std,
        config.optimization,
        config.compiler
    );
    let compile_info = compile_cpp(&problem_dir, &config, &args.cflags)?;

    if !compile_info.success {
        println!(
            "{} {} - Compilation failed in {:.2}s",
            "✗".red(),
            pid,
            compile_info.elapsed_seconds
        );
        if !compile_info.stderr.trim().is_empty() {
            println!("\n{}", compile_info.stderr);
        }
        let entry = JudgeLogEntry {
            timestamp: Utc::now().to_rfc3339(),
            pid,
            status: "COMPILE_ERROR".to_string(),
            success: false,
            pass_count: 0,
            test_count: 0,
            compile: compile_info,
            tests: vec![],
        };
        storage::append_judge_log(&entry)?;
        std::process::exit(1);
    }
    eprintln!(
        "{} Compiled in {:.2}s",
        "✓".green(),
        compile_info.elapsed_seconds
    );

    let testcases = project_cfg.testcases();
    let samples = collect_samples(&problem_dir, testcases, &source_stem);
    if samples.is_empty() {
        return Err(anyhow!(
            "no testcases matching {:?} in {}",
            testcases.input_format,
            problem_dir.join(testcases.directory()).display()
        ));
    }

    eprintln!("{} Running {} samples ...", "▶".cyan(), samples.len());

    let mut tests = Vec::new();
    let mut pass_count = 0usize;

    let bin_path = solution_binary_path(&problem_dir);

    for (input, output) in samples {
        let name = input
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sample")
            .to_string();

        if !output.exists() {
            tests.push(JudgeTestResult {
                name,
                status: "NO_EXPECTED".to_string(),
                time_ms: None,
                message: format!("missing {}", output.display()),
            });
            continue;
        }

        let expected = fs::read_to_string(&output)
            .with_context(|| format!("read expected output {}", output.display()))?;
        let result = run_sample(
            &bin_path,
            &problem_dir,
            &input,
            timeout_seconds,
            project_cfg.judge.output_limit_bytes,
        )?;
        let elapsed_ms = result.elapsed_ms;
        let test = if result.output_exceeded {
            JudgeTestResult {
                name,
                status: "OLE".into(),
                time_ms: Some(elapsed_ms),
                message: format!(
                    "output exceeded {} bytes",
                    project_cfg.judge.output_limit_bytes
                ),
            }
        } else if result.status.is_none() {
            JudgeTestResult {
                name,
                status: "TLE".to_string(),
                time_ms: Some(elapsed_ms),
                message: format!("timeout after {:.2}s", timeout_seconds),
            }
        } else {
            let status = result.status.unwrap();
            let actual = result.stdout;
            if !status.success() {
                JudgeTestResult {
                    name,
                    status: "RE".to_string(),
                    time_ms: Some(elapsed_ms),
                    message: format!("exit code {:?}", status.code()),
                }
            } else if normalize_text(&actual) == normalize_text(&expected) {
                pass_count += 1;
                JudgeTestResult {
                    name,
                    status: "AC".to_string(),
                    time_ms: Some(elapsed_ms),
                    message: "accepted".to_string(),
                }
            } else {
                let diff_msg = build_diff_message(&expected, &actual);
                JudgeTestResult {
                    name,
                    status: "WA".to_string(),
                    time_ms: Some(elapsed_ms),
                    message: format!("wrong answer\n{}", diff_msg),
                }
            }
        };
        if test.status != "AC" {
            println!("[{}] {}", test.name, test.status);
            println!("{}", test.message);
            println!();
        }
        tests.push(test);
    }

    let test_count = tests.len();
    let all_pass = pass_count == test_count;
    let status = if all_pass { "AC" } else { "FAILED" }.to_string();

    let entry = JudgeLogEntry {
        timestamp: Utc::now().to_rfc3339(),
        pid: pid.clone(),
        status: status.clone(),
        success: all_pass,
        pass_count,
        test_count,
        compile: compile_info,
        tests,
    };
    storage::append_judge_log(&entry)?;

    println!();
    if all_pass {
        println!(
            "{} {} - {}/{} {} - All tests passed!",
            "✓".green(),
            pid,
            pass_count,
            test_count,
            "AC".green()
        );
    } else {
        println!(
            "{} {} - {}/{} {} - Some tests failed",
            "✗".red(),
            pid,
            pass_count,
            test_count,
            "FAILED".red()
        );
    }

    if all_pass {
        Ok(())
    } else {
        std::process::exit(2);
    }
}
