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

#[cfg(unix)]
#[test]
fn judging_handles_eof_large_output_timeout_and_output_limit() {
    // A C++ compiler is optional for contributors, but installed on the CI Unix runners.
    if Command::new("g++").arg("--version").output().is_err() {
        return;
    }
    let f = Fixture::new("judge");
    f.write(
        "luogu_config.json",
        json!({"judge":{"timeout_seconds":0.3,"output_limit_bytes":262144}}),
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
