//! Offline, process-isolated tests: no changes to the developer's HOME/config/cwd.
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "luogu_cli_{name}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        // macOS temp_dir may use /var while current_dir reports /private/var.
        // Keep expected paths physical, just like a child process's cwd.
        // Windows canonicalization adds a verbatim prefix that cwd doesn't use.
        #[cfg(unix)]
        let root = fs::canonicalize(root).unwrap();
        Self(root)
    }
    fn command(&self, cwd: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_luogu"));
        cmd.current_dir(cwd)
            .env("LUOGU_CONFIG_HOME", self.0.join("global"))
            .env_remove("LUOGU_CONFIG")
            .env_remove("LUOGU_WORKSPACE")
            .env("NO_COLOR", "1");
        cmd
    }
    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        self.command(cwd).args(args).output().unwrap()
    }
    fn write(&self, path: &str, value: Value) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    }
    fn show(&self, cwd: &Path, args: &[&str]) -> Value {
        let out = self.run(cwd, args);
        assert_ok(&out);
        serde_json::from_slice(&out.stdout).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn assert_ok(out: &Output) {
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn inspection_is_read_only_and_init_refuses_to_overwrite() {
    let f = Fixture::new("readonly");
    assert_ok(&f.run(&f.0, &["config", "check"]));
    let show = f.show(&f.0, &["config", "show"]);
    assert_eq!(
        show["config"]["directories"]["problems"],
        json!(f.0.join("problems"))
    );
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 0);
    assert_ok(&f.run(&f.0, &["config", "init"]));
    let before = fs::read(f.0.join("luogu_config.json")).unwrap();
    assert!(!f.run(&f.0, &["config", "init"]).status.success());
    assert_eq!(fs::read(f.0.join("luogu_config.json")).unwrap(), before);
}

#[test]
fn pinned_global_workspace_is_used_from_any_directory() {
    let f = Fixture::new("pinned");
    let workspace = f.0.join("fixed");
    assert_ok(&f.run(
        &f.0,
        &[
            "config",
            "init",
            "--global",
            "--workspace",
            workspace.to_str().unwrap(),
        ],
    ));
    let unrelated = f.0.join("elsewhere");
    fs::create_dir(&unrelated).unwrap();
    let show = f.show(&unrelated, &["config", "show"]);
    assert_eq!(show["workspace"], json!(workspace));
    assert_eq!(
        show["config"]["directories"]["state"],
        json!(workspace.join(".luogu"))
    );
    assert_ok(&f.run(&unrelated, &["catalog"]));
    assert!(!workspace.exists());
    assert_eq!(fs::read_dir(&unrelated).unwrap().count(), 0);
}

#[test]
fn project_discovery_env_and_cli_have_documented_precedence() {
    let f = Fixture::new("precedence");
    f.write(
        "global/config.json",
        json!({"workspace": f.0.join("global-work"), "network":{"timeout_seconds": 45}}),
    );
    f.write(
        "project/luogu_config.json",
        json!({"source":"solve.cpp", "network":{"timeout_seconds":12}}),
    );
    let nested = f.0.join("project/problems/P1000");
    fs::create_dir_all(&nested).unwrap();
    let show = f.show(&nested, &["config", "show"]);
    assert_eq!(show["workspace"], json!(f.0.join("project")));
    assert_eq!(show["config"]["network"]["timeout_seconds"], 12);
    assert_eq!(show["config"]["source"], "solve.cpp");
    let env_workspace = f.0.join("env-work");
    let cli_workspace = f.0.join("cli-work");
    let out = f
        .command(&nested)
        .env("LUOGU_WORKSPACE", &env_workspace)
        .args(["config", "show"])
        .output()
        .unwrap();
    assert_ok(&out);
    let show: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(show["workspace"], json!(env_workspace));
    let out = f
        .command(&nested)
        .env("LUOGU_WORKSPACE", &env_workspace)
        .args([
            "--workspace",
            cli_workspace.to_str().unwrap(),
            "config",
            "show",
        ])
        .output()
        .unwrap();
    assert_ok(&out);
    let show: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(show["workspace"], json!(cli_workspace));
}

#[test]
fn explicit_config_and_template_paths_are_not_relative_to_invocation() {
    let f = Fixture::new("explicit");
    f.write(
        "settings/custom.json",
        json!({"template":{"path":"template.cpp"}, "directories":{"problems":"tasks"}}),
    );
    fs::write(f.0.join("settings/template.cpp"), "// fixture").unwrap();
    let path = f.0.join("settings/custom.json");
    let show = f.show(
        &f.0,
        &["config", "show", "--config", path.to_str().unwrap()],
    );
    assert_eq!(show["workspace"], json!(f.0.join("settings")));
    assert_eq!(show["config"]["template"]["code"], "// fixture");
    let out = f
        .command(&f.0)
        .env("LUOGU_CONFIG", &path)
        .args(["config", "check"])
        .output()
        .unwrap();
    assert_ok(&out);
    assert!(!f
        .run(&f.0, &["--config", "missing.json", "catalog"])
        .status
        .success());
}

#[test]
fn invalid_settings_are_rejected_before_any_download_or_write() {
    let f = Fixture::new("invalid");
    for value in [
        json!({"netwrok":{}}),
        json!({"network":{"timeout_seconds":0}}),
        json!({"judge":{"timeout_seconds":-1}}),
        json!({"source":"../main.cpp"}),
        json!({"directories":{"testcases":"../outside"}}),
        json!({"testcases":{"input_format":"$(UNKNOWN).$(TCNUM).in"}}),
        json!({"testcases":{"input_format":"sample.in"}}),
        json!({"naming":{"problem":".."}}),
        json!({"server":{"port":0}}),
        json!({"judge":{"compiler":""}}),
        json!({"workspace":"ignored"}),
    ] {
        f.write("luogu_config.json", value.clone());
        let out = f.run(&f.0, &["config", "check"]);
        assert!(!out.status.success(), "accepted invalid config: {value}");
        assert!(!f.0.join("problems").exists());
        assert!(!f.0.join(".luogu").exists());
    }
    f.write("luogu_config.json", json!({}));
    for timeout in ["NaN", "0", "-1", "inf", "86401"] {
        let out = f.run(&f.0, &["judge", "P1000", &format!("--timeout={timeout}")]);
        assert!(!out.status.success());
    }
    assert!(!f.run(&f.0, &["judge", "../outside"]).status.success());
}

#[test]
fn legacy_options_and_modern_options_merge_without_rewriting_files() {
    let f = Fixture::new("legacy");
    f.write(
        "judge_cpp.json",
        json!({"compiler":"clang++", "optimization":"O1"}),
    );
    f.write(
        "luogu_config.json",
        json!({"judge":{"optimization":"O3"}, "testcases":{"directory":"samples"}}),
    );
    let before = fs::read(f.0.join("judge_cpp.json")).unwrap();
    let show = f.show(&f.0, &["config", "show"]);
    assert_eq!(show["config"]["judge"]["compiler"], "clang++");
    assert_eq!(show["config"]["judge"]["optimization"], "O3");
    assert_eq!(show["config"]["directories"]["testcases"], "samples");
    assert_eq!(fs::read(f.0.join("judge_cpp.json")).unwrap(), before);
}

#[test]
fn judging_handles_eof_large_output_timeout_and_output_limit() {
    // A C++ compiler is optional for contributors, but installed on the CI Unix runners.
    if Command::new("g++").arg("--version").output().is_err() {
        assert!(
            std::env::var_os("LUOGU_REQUIRE_TOOLS").is_none(),
            "g++ required on CI"
        );
        return;
    }
    let f = Fixture::new("judge");
    f.write(
        "luogu_config.json",
        json!({"judge":{"timeout_seconds":if cfg!(windows){5.0}else{0.3},"output_limit_bytes":262144}}),
    );
    let problem = f.0.join("problems/P1000");
    fs::create_dir_all(problem.join("testcases")).unwrap();
    let input = problem.join("testcases/main.0.in");
    let answer = problem.join("testcases/main.0.ans");
    fs::write(&input, "1 2 3\n").unwrap();
    fs::write(&answer, "6\n").unwrap();
    fs::write(
        problem.join("main.cpp"),
        "#include <iostream>\nint main(){int x,s=0;while(std::cin>>x)s+=x;std::cout<<s;}",
    )
    .unwrap();
    let out = f.run(&problem, &["judge", "P1000"]);
    assert_ok(&out);
    fs::write(
        problem.join("main.cpp"),
        "#include <iostream>\nint main(){for(int i=0;i<131072;i++)std::cout<<'x';}",
    )
    .unwrap();
    fs::write(&answer, "x".repeat(131072)).unwrap();
    assert_ok(&f.run(&f.0, &["judge", "P1000"]));
    fs::write(problem.join("main.cpp"), "#include <chrono>\n#include <thread>\nint main(){std::this_thread::sleep_for(std::chrono::seconds(2));}").unwrap();
    let out = f.run(&f.0, &["judge", "P1000", "--timeout", "0.05"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("TLE"));
    fs::write(
        problem.join("main.cpp"),
        "#include <iostream>\nint main(){while(true)std::cout<<\"overflow overflow overflow\\n\";}",
    )
    .unwrap();
    let out = f.run(&f.0, &["judge", "P1000"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("OLE"));
    assert!(f.0.join(".luogu/judge_log.jsonl").is_file());
    let history = f.run(&problem, &["catalog", "--history", "--limit", "1"]);
    assert_ok(&history);
    assert!(!String::from_utf8_lossy(&history.stdout).contains("AC"));
}

fn record(pid: &str) -> Value {
    json!({"pid":pid,"title":"fixture","difficulty":null,"difficulty_label":"unknown","time_limit_ms":null,"memory_limit_kb":null,"tags":[],"fetched_at":"2026-12-04T00:00:00Z","url":format!("https://www.luogu.com.cn/problem/{pid}")})
}
fn judge_record(pid: &str, status: &str) -> Value {
    json!({"timestamp":"2026-12-04T00:00:00Z","pid":pid,"status":status,"success":status=="AC","pass_count":if status=="AC"{1}else{0},"test_count":1,"compile":{"success":true,"elapsed_seconds":0,"stderr":""},"tests":[{"name":"main.0.in","status":status,"time_ms":1,"message":""}]})
}
fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}
fn complete_problem(f: &Fixture, pid: &str) {
    let path = f.0.join("problems").join(pid);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("T.md"), "fixture").unwrap();
    let effective = f.show(&f.0, &["config", "show"]);
    let config = &effective["config"];
    let mut testcases = config["testcases"].clone();
    testcases["directory"] = config["directories"]["testcases"].clone();
    let layout = fingerprint(
        &serde_json::to_vec(&json!({"source":config["source"],"testcases":testcases})).unwrap(),
    );
    f.write(
        &format!("problems/{pid}/.luogu-problem.json"),
        json!({"version":1,"layout":layout,"record":record(pid),"files":{"T.md":fingerprint(b"fixture")}}),
    );
}
#[test]
fn config_mutations_are_validated_and_preserve_other_layers() {
    let f = Fixture::new("mutate");
    f.write("global/config.json", json!({"judge":{"timeout_seconds":7}}));
    f.write("luogu_config.json", json!({}));
    assert_ok(&f.run(&f.0, &["config", "set", "judge.timeout_seconds", "2"]));
    assert_eq!(
        f.show(
            &f.0,
            &["--format", "json", "config", "get", "judge.timeout_seconds"]
        )["data"]
            .as_f64(),
        Some(2.0)
    );
    let before = fs::read(f.0.join("luogu_config.json")).unwrap();
    for (key, value) in [
        ("judge.timeout_seconds", "-1"),
        ("netwrok.retries", "2"),
        ("source", "T.md"),
        ("directories.testcases", ".luogu-tests"),
    ] {
        assert!(!f.run(&f.0, &["config", "set", key, value]).status.success());
    }
    assert_eq!(fs::read(f.0.join("luogu_config.json")).unwrap(), before);
    assert_ok(&f.run(&f.0, &["config", "unset", "judge.timeout_seconds"]));
    assert_eq!(
        f.show(&f.0, &["config", "get", "judge.timeout_seconds"])
            .as_f64(),
        Some(7.0)
    );
    assert!(!f
        .run(&f.0, &["config", "set", "workspace", "", "--global"])
        .status
        .success());
    assert_ok(&f.run(&f.0, &["config", "check"]));
}
#[test]
fn json_errors_include_exit_codes_and_stdout_is_clean() {
    let f = Fixture::new("errors");
    for args in [
        vec!["--format", "json", "judge", "../escape"],
        vec!["--format=json", "not-a-command"],
        vec!["--format", "json", "config", "get", "unknown"],
    ] {
        let out = f.run(&f.0, &args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let err: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(err["schema_version"], 1);
        assert_eq!(err["ok"], false);
        assert_eq!(err["error"]["code"], out.status.code().unwrap());
    }
    assert_eq!(
        f.show(&f.0, &["--format", "json", "catalog"])["data"],
        json!({})
    );
}
#[test]
fn history_filters_before_limiting_and_normalizes_urls() {
    let f = Fixture::new("history");
    f.write("luogu_config.json", json!({}));
    fs::create_dir_all(f.0.join(".luogu")).unwrap();
    let rows = [
        judge_record("P1000", "WA"),
        judge_record("P1001", "AC"),
        judge_record("P1001", "AC"),
    ];
    fs::write(
        f.0.join(".luogu/judge_log.jsonl"),
        rows.iter().map(|r| format!("{r}\n")).collect::<String>(),
    )
    .unwrap();
    let out = f.show(
        &f.0,
        &[
            "--format",
            "json",
            "catalog",
            "--history",
            "--pid",
            "https://www.luogu.com.cn/problem/p1000",
            "--limit",
            "1",
        ],
    );
    assert_eq!(out["data"].as_array().unwrap().len(), 1);
    assert_eq!(out["data"][0]["pid"], "P1000");
    assert!(f.show(
        &f.0,
        &["--format", "json", "catalog", "--history", "--pid", "P9999"]
    )["data"]
        .as_array()
        .unwrap()
        .is_empty());
}
#[test]
fn complete_fetch_skips_network_and_metadata_merges_across_processes() {
    let f = Fixture::new("merge");
    f.write("luogu_config.json", json!({}));
    let mut children = Vec::new();
    for n in 1000..1012 {
        let pid = format!("P{n}");
        complete_problem(&f, &pid);
        children.push(
            f.command(&f.0)
                .args(["--format", "json", "fetch", &pid])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert_ok(&out);
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["data"]["downloaded"], false);
    }
    let out = f.show(&f.0, &["--format", "json", "catalog"]);
    assert_eq!(out["data"].as_object().unwrap().len(), 12);
}
#[test]
fn custom_tests_are_separate_and_source_reset_requires_confirmation_and_backup() {
    let f = Fixture::new("custom");
    f.write(
        "luogu_config.json",
        json!({"template":{"code":"// template"}}),
    );
    complete_problem(&f, "P1000");
    let dir = f.0.join("problems/P1000");
    fs::write(dir.join("main.cpp"), "// my solution").unwrap();
    fs::write(f.0.join("input.txt"), "1\n").unwrap();
    fs::write(f.0.join("expected.txt"), "2\n").unwrap();
    let args = [
        "testcase",
        "add",
        "edge",
        "--input",
        "input.txt",
        "--expected",
        "expected.txt",
        "--pid",
        "p1000",
    ];
    assert_ok(&f.run(&f.0, &args));
    assert!(!f.run(&f.0, &args).status.success());
    let data = f.show(&dir, &["--format", "json", "testcase", "list"]);
    assert_eq!(data["data"]["custom_tests"], json!(["edge"]));
    assert!(!f.run(&dir, &["source-reset"]).status.success());
    assert_eq!(
        fs::read_to_string(dir.join("main.cpp")).unwrap(),
        "// my solution"
    );
    let reset = f.show(&dir, &["--format", "json", "source-reset", "--yes"]);
    let backup = Path::new(reset["data"]["backup"].as_str().unwrap());
    assert_eq!(fs::read_to_string(backup).unwrap(), "// my solution");
    assert_eq!(
        fs::read_to_string(dir.join("main.cpp")).unwrap(),
        "// template"
    );
    assert!(dir.join(".luogu-tests/edge.in").is_file());
    assert_ok(&f.run(&dir, &["testcase", "remove", "edge"]));
}
#[test]
fn python_judging_supports_inference_selection_exact_and_failed_reruns() {
    let f = Fixture::new("python");
    let python = if cfg!(windows) { "python" } else { "python3" };
    f.write(
        "luogu_config.json",
        json!({"source":"main.py","judge":{"python":python}}),
    );
    complete_problem(&f, "P1000");
    let dir = f.0.join("problems/P1000");
    fs::create_dir(dir.join("testcases")).unwrap();
    fs::write(
        dir.join("main.py"),
        "import sys\nprint(sum(map(int,sys.stdin.read().split())))\n",
    )
    .unwrap();
    for (n, answer) in [(0, "3"), (1, "wrong")] {
        fs::write(dir.join(format!("testcases/main.{n}.in")), "1 2").unwrap();
        fs::write(dir.join(format!("testcases/main.{n}.ans")), answer).unwrap();
    }
    // A different source stem must not be picked up.
    fs::write(dir.join("testcases/other.2.in"), "broken").unwrap();
    let out = f.run(&dir, &["--format", "json", "judge"]);
    assert_eq!(out.status.code(), Some(2));
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["ok"], false);
    assert_eq!(result["data"]["test_count"], 2);
    let out = f.show(&dir, &["--format", "json", "judge", "--test", "main.0.in"]);
    assert_eq!(out["data"]["pass_count"], 1);
    assert_eq!(out["data"]["partial"], true);
    let status = f.show(&dir, &["--format", "json", "status"]);
    assert_eq!(
        status["data"]["problems"][0]["local_status"],
        "PARTIAL_PASS"
    );
    let out = f.run(&dir, &["judge", "--test", "main.0.in", "--exact"]);
    assert_eq!(out.status.code(), Some(2));
    fs::write(dir.join("testcases/main.0.ans"), "3\n").unwrap();
    let out = f.show(&dir, &["--format", "json", "judge", "--rerun-failed"]);
    assert_eq!(out["data"]["test_count"], 1);
    assert!(!f
        .run(&dir, &["judge", "--test", "unknown"])
        .status
        .success());
}
#[test]
fn cpp_compile_cache_invalidates_on_header_and_flag_changes() {
    if Command::new("g++").arg("--version").output().is_err() {
        assert!(std::env::var_os("LUOGU_REQUIRE_TOOLS").is_none());
        return;
    }
    let f = Fixture::new("cache");
    f.write("luogu_config.json", json!({}));
    complete_problem(&f, "P1000");
    let dir = f.0.join("problems/P1000");
    fs::create_dir(dir.join("testcases")).unwrap();
    fs::write(
        dir.join("main.cpp"),
        "#include \"value.h\"\nint main(){return VALUE;}\n",
    )
    .unwrap();
    fs::write(dir.join("value.h"), "#define VALUE 0\n").unwrap();
    fs::write(dir.join("testcases/main.0.in"), "").unwrap();
    fs::write(dir.join("testcases/main.0.ans"), "").unwrap();
    assert_eq!(
        f.show(&dir, &["--format", "json", "judge"])["data"]["compile"]["cached"],
        false
    );
    assert_eq!(
        f.show(&dir, &["--format", "json", "judge"])["data"]["compile"]["cached"],
        true,
        "dep-info: {:?}; cache: {:?}",
        fs::read_to_string(dir.join(".luogu-deps.d")),
        fs::read_to_string(dir.join(".luogu-compile.json"))
    );
    fs::write(dir.join("value.h"), "#define VALUE (0)\n").unwrap();
    assert_eq!(
        f.show(&dir, &["--format", "json", "judge"])["data"]["compile"]["cached"],
        false
    );
    assert_eq!(
        f.show(&dir, &["--format", "json", "judge", "--no-cache"])["data"]["compile"]["cached"],
        false
    );
    assert_eq!(
        f.show(&dir, &["--format", "json", "judge", "--cflags=-DCHANGED=1"])["data"]["compile"]
            ["cached"],
        false
    );
}
#[test]
fn rust_judging_is_available_and_offline() {
    let f = Fixture::new("rust");
    f.write("luogu_config.json", json!({"source":"main.rs"}));
    complete_problem(&f, "P1000");
    let dir = f.0.join("problems/P1000");
    fs::create_dir(dir.join("testcases")).unwrap();
    fs::write(dir.join("main.rs"), "fn main(){println!(\"hello\");}").unwrap();
    fs::write(dir.join("testcases/main.0.in"), "").unwrap();
    fs::write(dir.join("testcases/main.0.ans"), "hello").unwrap();
    assert_ok(&f.run(&dir, &["judge"]));
}
#[test]
fn completion_scripts_cover_every_supported_shell() {
    let f = Fixture::new("completion");
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let out = f.run(&f.0, &["completions", shell]);
        assert_ok(&out);
        assert!(String::from_utf8_lossy(&out.stdout).contains("luogu"));
    }
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn compiler_timeout_and_output_cap_are_enforced() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new("compiler_limits");
    complete_problem(&f, "P1000");
    let dir = f.0.join("problems/P1000");
    fs::create_dir(dir.join("testcases")).unwrap();
    fs::write(dir.join("main.cpp"), "int main(){}").unwrap();
    fs::write(dir.join("testcases/main.0.in"), "").unwrap();
    fs::write(dir.join("testcases/main.0.ans"), "").unwrap();
    let compiler = f.0.join("compiler");
    for (script,needle) in [("#!/bin/sh\nif [ \"$1\" = '--version' ]; then echo fake; exit 0; fi\nsleep 5\n","compiler timeout"),("#!/bin/sh\nif [ \"$1\" = '--version' ]; then echo fake; exit 0; fi\nwhile true; do echo long_diagnostic_message >&2; done\n","compiler output limit exceeded")]{
        fs::write(&compiler,script).unwrap();fs::set_permissions(&compiler,fs::Permissions::from_mode(0o755)).unwrap();
        f.write("luogu_config.json",json!({"judge":{"compiler":compiler,"compile_timeout_seconds":0.1,"compile_output_limit_bytes":4096}}));
        let out=f.run(&f.0,&["--format","json","judge","P1000"]);assert_eq!(out.status.code(),Some(1));let data:Value=serde_json::from_slice(&out.stdout).unwrap();assert!(data["data"]["compile"]["stderr"].as_str().unwrap().contains(needle));
    }
}
#[test]
fn editor_uses_argv_placeholders_without_shell_interpolation() {
    let f = Fixture::new("editor");
    let python = if cfg!(windows) { "python" } else { "python3" };
    complete_problem(&f, "P1000");
    let script = f.0.join("editor.py");
    let log = f.0.join("editor-args.json");
    fs::write(&script,"import json,sys\nfrom pathlib import Path\nPath(sys.argv[1]).write_text(json.dumps(sys.argv[2:]))\n").unwrap();
    f.write("luogu_config.json",json!({"editor":{"command":[python,script,log,"{file}","{directory}","$(do-not-execute)"]}}));
    assert_ok(&f.run(&f.0, &["open", "p1000"]));
    let argv: Value = serde_json::from_slice(&fs::read(log).unwrap()).unwrap();
    assert!(argv[0].as_str().unwrap().ends_with("main.cpp"));
    assert_eq!(argv[2], "$(do-not-execute)");
}
#[test]
fn collection_status_counts_local_passes_not_online_acceptance() {
    let f = Fixture::new("status");
    f.write("luogu_config.json", json!({}));
    f.write(
        ".luogu/problems.json",
        json!({"P1000":record("P1000"),"P1001":record("P1001")}),
    );
    fs::write(
        f.0.join(".luogu/judge_log.jsonl"),
        format!("{}\n", judge_record("P1000", "AC")),
    )
    .unwrap();
    f.write("training/set/.luogu-collection.json",json!({"name":"set","problems":[["P1000","one"],["P1001","two"]],"failed":{"P1001":"offline"}}));
    let data = f.show(
        &f.0,
        &["--format", "json", "status", "--collection", "training/set"],
    );
    assert_eq!(data["data"]["local_passed"], 1);
    assert_eq!(data["data"]["collections"][0]["total"], 2);
    assert_eq!(data["data"]["collections"][0]["download_failures"], 1);
}
#[cfg(unix)]
#[test]
fn watch_reruns_after_changes_and_terminates_cleanly() {
    use std::time::{Duration, Instant};
    let f = Fixture::new("watch");
    f.write(
        "luogu_config.json",
        json!({"source":"main.py","judge":{"watch_interval_ms":20}}),
    );
    complete_problem(&f, "P1000");
    let dir = f.0.join("problems/P1000");
    fs::create_dir(dir.join("testcases")).unwrap();
    fs::write(dir.join("main.py"), "print(1)").unwrap();
    fs::write(dir.join("testcases/main.0.in"), "").unwrap();
    fs::write(dir.join("testcases/main.0.ans"), "1").unwrap();
    let mut child = f
        .command(&dir)
        .args(["judge", "--watch"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let log = f.0.join(".luogu/judge_log.jsonl");
    for count in [1, 2] {
        let deadline = Instant::now() + Duration::from_secs(15);
        while fs::read_to_string(&log).unwrap_or_default().lines().count() < count {
            if Instant::now() > deadline {
                let _ = child.kill();
                panic!("watch did not rerun");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if count == 1 {
            fs::write(dir.join("main.py"), "print(2)").unwrap();
        }
    }
    assert!(Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap()
        .success());
    assert_eq!(child.wait().unwrap().code(), Some(130));
}

#[test]
fn doctor_is_offline_and_cleans_up_its_permission_probes() {
    let f = Fixture::new("doctor");
    let data = f.show(&f.0, &["--format", "json", "doctor"]);
    assert!(data["data"]["checks"].as_array().unwrap().len() >= 5);
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 0);
}

#[test]
fn web_api_and_dashboard_return_safe_readonly_data() {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        time::{Duration, Instant},
    };
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let f = Fixture::new("web");
    f.write("luogu_config.json", json!({}));
    complete_problem(&f, "P1000");
    let mut problem = record("P1000");
    problem["title"] = json!("<img src=x onerror=alert(1)>");
    f.write(".luogu/problems.json", json!({"P1000":problem}));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let _server = Server(
        f.command(&f.0)
            .args(["serve", "--port", &port.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "server did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    let request = |path: &str| {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    };
    let html = request("/");
    assert!(html.starts_with("HTTP/1.1 200"));
    assert!(!html.contains("innerHTML"));
    assert!(html.contains("X-Content-Type-Options: nosniff"));
    for path in [
        "/api/problems",
        "/api/status",
        "/api/history?pid=p1000",
        "/api/problem/P1000",
    ] {
        let response = request(path);
        assert!(response.starts_with("HTTP/1.1 200"), "{path}: {response}");
        let value: Value =
            serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        if path == "/api/problem/P1000" {
            assert_eq!(value["statement"], "fixture");
        }
    }
    assert!(request("/api/problem/P9999").starts_with("HTTP/1.1 404"));
}
#[test]
fn config_unset_validates_newly_exposed_inherited_values_before_writing() {
    let f = Fixture::new("unset_validation");
    f.write(
        "global/config.json",
        json!({"testcases":{"input_format":"a$(TCNUM)"}}),
    );
    f.write(
        "luogu_config.json",
        json!({"testcases":{"input_format":"b$(TCNUM)","output_format":"a$(TCNUM)"}}),
    );
    let before = fs::read(f.0.join("luogu_config.json")).unwrap();
    assert!(!f
        .run(&f.0, &["config", "unset", "testcases.input_format"])
        .status
        .success());
    assert_eq!(fs::read(f.0.join("luogu_config.json")).unwrap(), before);
    assert_ok(&f.run(&f.0, &["config", "check"]));
}
