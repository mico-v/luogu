use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Project-level config file, created only by explicit `config init`.
const CONFIG_FILE: &str = "luogu_config.json";

// Defaults follow the competitest.nvim convention:
//   <problem>/testcases/<source-stem>.<n>.in / .ans   (n starts at 0)
fn default_testcases_dir() -> String {
    "testcases".to_string()
}

fn default_input_format() -> String {
    "$(FNOEXT).$(TCNUM).in".to_string()
}

fn default_output_format() -> String {
    "$(FNOEXT).$(TCNUM).ans".to_string()
}

fn default_source_file() -> String {
    "main.cpp".to_string()
}

fn default_problems_dir() -> PathBuf {
    PathBuf::from("problems")
}

fn default_training_dir() -> PathBuf {
    PathBuf::from("training")
}

fn default_contest_dir() -> PathBuf {
    PathBuf::from("contest")
}

fn default_state_dir() -> PathBuf {
    PathBuf::from(".luogu")
}

fn default_name_format() -> String {
    "$(ID)-$(TITLE)".to_string()
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    #[serde(rename = "workspace")]
    _workspace: Option<PathBuf>,
    #[serde(default)]
    network: NetworkConfig,
    #[serde(default)]
    editor: EditorConfig,
    #[serde(default)]
    judge: JudgeConfig,
    #[serde(default)]
    server: ServerConfig,
    #[serde(default)]
    directories: DirectoriesConfigFile,
    #[serde(default)]
    naming: NamingConfigFile,
    #[serde(default)]
    template: TemplateConfig,
    #[serde(default)]
    testcases: TestcasesConfig,
    /// Source filename scaffolded for new problems (its stem seeds `$(FNOEXT)`).
    #[serde(default = "default_source_file")]
    source: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct DirectoriesConfigFile {
    problems: Option<PathBuf>,
    training: Option<PathBuf>,
    contest: Option<PathBuf>,
    testcases: Option<PathBuf>,
    state: Option<PathBuf>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct NamingConfigFile {
    training: Option<String>,
    contest: Option<String>,
    problem: Option<String>,
}

/// Templates used when naming generated collection directories and links.
#[derive(Debug, Clone, Serialize)]
pub struct NamingConfig {
    training: String,
    contest: String,
    problem: String,
}

impl Default for NamingConfig {
    fn default() -> Self {
        Self {
            training: default_name_format(),
            contest: default_name_format(),
            problem: default_name_format(),
        }
    }
}

impl NamingConfig {
    pub fn training_name(&self, id: i64, title: &str) -> Result<String> {
        render_name(&self.training, id, title, "naming.training")
    }

    pub fn contest_name(&self, id: i64, title: &str) -> Result<String> {
        render_name(&self.contest, id, title, "naming.contest")
    }

    pub fn problem_name(&self, id: &str, title: &str) -> Result<String> {
        render_name(&self.problem, id, title, "naming.problem")
    }
}

/// Configurable workspace directory layout.
#[derive(Debug, Clone, Serialize)]
pub struct DirectoriesConfig {
    problems: PathBuf,
    training: PathBuf,
    contest: PathBuf,
    testcases: PathBuf,
    state: PathBuf,
}

impl Default for DirectoriesConfig {
    fn default() -> Self {
        Self {
            problems: default_problems_dir(),
            training: default_training_dir(),
            contest: default_contest_dir(),
            testcases: PathBuf::from(default_testcases_dir()),
            state: default_state_dir(),
        }
    }
}

impl DirectoriesConfig {
    pub fn problems(&self) -> &Path {
        &self.problems
    }

    pub fn training(&self) -> &Path {
        &self.training
    }

    pub fn contest(&self) -> &Path {
        &self.contest
    }

    pub fn testcases(&self) -> &Path {
        &self.testcases
    }

    pub fn state(&self) -> &Path {
        &self.state
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TemplateConfig {
    /// Inline template source code. Takes priority over `path` when non-empty.
    #[serde(default)]
    code: Option<String>,
    /// Path to a template file (absolute, or relative to the config file).
    #[serde(default)]
    path: Option<String>,
}

/// Testcase storage settings, aligned with competitest.nvim conventions.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TestcasesConfig {
    /// Subdirectory (relative to the problem dir) holding testcases.
    #[serde(default = "default_testcases_dir")]
    pub directory: String,
    /// Input filename template. Supports `$(FNOEXT)` and `$(TCNUM)`.
    #[serde(default = "default_input_format")]
    pub input_format: String,
    /// Expected-output filename template. Supports `$(FNOEXT)` and `$(TCNUM)`.
    #[serde(default = "default_output_format")]
    pub output_format: String,
}

impl Default for TestcasesConfig {
    fn default() -> Self {
        Self {
            directory: default_testcases_dir(),
            input_format: default_input_format(),
            output_format: default_output_format(),
        }
    }
}

impl TestcasesConfig {
    pub fn directory(&self) -> &str {
        &self.directory
    }

    pub fn input_name(&self, fnoext: &str, tcnum: usize) -> String {
        expand_format(&self.input_format, fnoext, tcnum)
    }

    pub fn output_name(&self, fnoext: &str, tcnum: usize) -> String {
        expand_format(&self.output_format, fnoext, tcnum)
    }

    pub fn input_path(&self, dir: &Path, fnoext: &str, tcnum: usize) -> PathBuf {
        dir.join(self.input_name(fnoext, tcnum))
    }

    pub fn output_path(&self, dir: &Path, fnoext: &str, tcnum: usize) -> PathBuf {
        dir.join(self.output_name(fnoext, tcnum))
    }

    /// Regex matching input filenames, capturing `fnoext` and `tcnum`.
    pub fn input_regex(&self) -> Result<Regex> {
        let pattern = format_to_regex(&self.input_format);
        Regex::new(&pattern).map_err(|e| {
            anyhow!(
                "invalid testcases input_format {:?}: {e}",
                self.input_format
            )
        })
    }
}

/// Resolved project configuration.
#[derive(Debug, Clone, Serialize)]
pub struct Config {
    pub network: NetworkConfig,
    pub editor: EditorConfig,
    pub judge: JudgeConfig,
    pub server: ServerConfig,
    directories: DirectoriesConfig,
    naming: NamingConfig,
    template: Option<String>,
    testcases: TestcasesConfig,
    source: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            network: NetworkConfig::default(),
            editor: EditorConfig::default(),
            judge: JudgeConfig::default(),
            server: ServerConfig::default(),
            directories: DirectoriesConfig::default(),
            naming: NamingConfig::default(),
            template: None,
            testcases: TestcasesConfig::default(),
            source: default_source_file(),
        }
    }
}

impl Config {
    /// Configurable workspace directory layout.
    pub fn directories(&self) -> &DirectoriesConfig {
        &self.directories
    }

    /// Templates used for generated collection directory and link names.
    pub fn naming(&self) -> &NamingConfig {
        &self.naming
    }

    /// Initial source code to scaffold for new problems, if configured.
    pub fn template(&self) -> Option<&str> {
        self.template.as_deref()
    }

    /// Testcase storage settings.
    pub fn testcases(&self) -> &TestcasesConfig {
        &self.testcases
    }

    /// Source filename used for new problems (default `main.cpp`).
    pub fn source(&self) -> &str {
        &self.source
    }
}

pub fn default_config_text() -> Result<String> {
    let default = serde_json::json!({
        "network": NetworkConfig::default(),
        "editor": EditorConfig::default(),
        "judge": JudgeConfig::default(),
        "server": ServerConfig::default(),
        "directories": {
            "problems": default_problems_dir(),
            "training": default_training_dir(),
            "contest": default_contest_dir(),
            "testcases": PathBuf::from(default_testcases_dir()),
            "state": default_state_dir()
        },
        "naming": {
            "training": default_name_format(),
            "contest": default_name_format(),
            "problem": default_name_format()
        },
        "source": default_source_file(),
        "template": {
            "code": "",
            "path": ""
        },
        "testcases": {
            "input_format": default_input_format(),
            "output_format": default_output_format()
        }
    });
    Ok(format!("{}\n", serde_json::to_string_pretty(&default)?))
}

/// All commands share a single validated snapshot of the selected configuration.
pub fn load() -> Result<Config> {
    Ok(crate::workspace::runtime()?.config.clone())
}

pub fn validate_layer(value: &serde_json::Value) -> Result<()> {
    serde_json::from_value::<ConfigFile>(value.clone()).context("invalid configuration fields")?;
    Ok(())
}

pub fn validate_legacy_judge(value: &serde_json::Value) -> Result<()> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("judge_cpp.json must be an object"))?;
    for key in object.keys() {
        if !["compiler", "cpp_standard", "optimization", "extra_flags"].contains(&key.as_str()) {
            return Err(anyhow!("unknown legacy judge option: {key}"));
        }
    }
    serde_json::from_value::<JudgeConfig>(value.clone()).context("invalid judge_cpp.json")?;
    Ok(())
}

pub fn from_value(value: serde_json::Value, workspace: &Path) -> Result<Config> {
    let file_cfg: ConfigFile = serde_json::from_value(value).context("parse configuration")?;
    let template = resolve_template(&file_cfg.template, &workspace.join(CONFIG_FILE))?;
    let mut testcases = file_cfg.testcases;
    let mut directories = resolve_directories(file_cfg.directories, testcases.directory());
    validate_directories(&directories)?;
    for path in [
        &mut directories.problems,
        &mut directories.training,
        &mut directories.contest,
        &mut directories.state,
    ] {
        *path = crate::workspace::expand_home(path)?;
        if path.is_relative() {
            *path = workspace.join(&*path);
        }
    }
    testcases.directory = directories.testcases().to_string_lossy().into_owned();
    let cfg = Config {
        network: file_cfg.network,
        editor: file_cfg.editor,
        judge: file_cfg.judge,
        server: file_cfg.server,
        directories,
        naming: resolve_naming(file_cfg.naming),
        template,
        testcases,
        source: file_cfg.source,
    };
    cfg.validate()?;
    Ok(cfg)
}

fn resolve_naming(naming: NamingConfigFile) -> NamingConfig {
    NamingConfig {
        training: naming.training.unwrap_or_else(default_name_format),
        contest: naming.contest.unwrap_or_else(default_name_format),
        problem: naming.problem.unwrap_or_else(default_name_format),
    }
}

fn render_name(template: &str, id: impl ToString, title: &str, field: &str) -> Result<String> {
    let id = id.to_string();
    let title = sanitize_path_component(title);
    let mut output = String::with_capacity(template.len() + id.len() + title.len());
    let mut rest = template;

    while let Some(start) = rest.find("$(") {
        output.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(')') else {
            return Err(anyhow!("{field} has an unterminated placeholder"));
        };
        match &after[2..end] {
            "ID" => output.push_str(&id),
            "TITLE" => output.push_str(&title),
            placeholder => return Err(anyhow!("{field} has unknown placeholder $({placeholder})")),
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);

    let path = Path::new(&output);
    if output.trim().is_empty()
        || path.components().count() != 1
        || matches!(output.as_str(), "." | "..")
        || output.contains(['/', '\\'])
    {
        return Err(anyhow!(
            "{field} must render to a single non-empty path component, got {output:?}"
        ));
    }
    Ok(output)
}

fn sanitize_path_component(value: &str) -> String {
    let mut sanitized = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            sanitized.push('-');
        } else {
            sanitized.push(ch);
        }
    }
    let sanitized = sanitized.trim().trim_end_matches(['.', ' ']);
    if sanitized.is_empty() {
        "untitled".to_string()
    } else {
        sanitized.to_string()
    }
}

fn resolve_directories(
    directories: DirectoriesConfigFile,
    legacy_testcases_dir: &str,
) -> DirectoriesConfig {
    DirectoriesConfig {
        problems: directories.problems.unwrap_or_else(default_problems_dir),
        training: directories.training.unwrap_or_else(default_training_dir),
        contest: directories.contest.unwrap_or_else(default_contest_dir),
        testcases: directories
            .testcases
            .unwrap_or_else(|| PathBuf::from(legacy_testcases_dir)),
        state: directories.state.unwrap_or_else(default_state_dir),
    }
}

fn validate_directories(directories: &DirectoriesConfig) -> Result<()> {
    for (name, path) in [
        ("problems", directories.problems()),
        ("training", directories.training()),
        ("contest", directories.contest()),
        ("testcases", directories.testcases()),
        ("state", directories.state()),
    ] {
        if path.as_os_str().is_empty() {
            return Err(anyhow!("directories.{name} cannot be empty"));
        }
    }
    Ok(())
}

fn resolve_template(template: &TemplateConfig, config_path: &Path) -> Result<Option<String>> {
    // Inline code has priority when set.
    if let Some(code) = template.code.as_deref() {
        if !code.is_empty() {
            return Ok(Some(code.to_string()));
        }
    }

    // Otherwise fall back to an external template file.
    if let Some(raw_path) = template.path.as_deref() {
        let raw_path = raw_path.trim();
        if !raw_path.is_empty() {
            let tpl_path = Path::new(raw_path);
            let tpl_path = if tpl_path.is_absolute() {
                tpl_path.to_path_buf()
            } else {
                config_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(tpl_path)
            };
            let content = fs::read_to_string(&tpl_path)
                .with_context(|| format!("read template {}", tpl_path.display()))?;
            return Ok(Some(content));
        }
    }

    Ok(None)
}

/// Expand `$(FNOEXT)` / `$(TCNUM)` placeholders in a filename template.
fn expand_format(fmt: &str, fnoext: &str, tcnum: usize) -> String {
    let mut out = String::with_capacity(fmt.len() + fnoext.len());
    let mut rest = fmt;
    while let Some(pos) = rest.find("$(") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        match after.find(')') {
            Some(end) => {
                match &after[2..end] {
                    "FNOEXT" => out.push_str(fnoext),
                    "TCNUM" => out.push_str(&tcnum.to_string()),
                    _ => out.push_str(&after[..=end]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Turn a filename template into an anchored regex with `fnoext` / `tcnum` groups.
fn format_to_regex(fmt: &str) -> String {
    let mut pat = String::from("^");
    let mut rest = fmt;
    while let Some(pos) = rest.find("$(") {
        pat.push_str(&regex::escape(&rest[..pos]));
        let after = &rest[pos..];
        match after.find(')') {
            Some(end) => {
                match &after[2..end] {
                    "FNOEXT" => pat.push_str("(?P<fnoext>.+?)"),
                    "TCNUM" => pat.push_str("(?P<tcnum>[0-9]+)"),
                    _ => pat.push_str(&regex::escape(&after[..=end])),
                }
                rest = &after[end + 1..];
            }
            None => {
                pat.push_str(&regex::escape(after));
                rest = "";
            }
        }
    }
    pat.push_str(&regex::escape(rest));
    pat.push('$');
    pat
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct EditorConfig {
    /// Executable followed by arguments; {file} and {directory} are substituted without a shell.
    pub command: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct NetworkConfig {
    pub timeout_seconds: u64,
    pub connect_timeout_seconds: u64,
    pub user_agent: String,
    pub retries: u32,
    pub retry_delay_ms: u64,
    pub max_retry_delay_seconds: u64,
}
impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            retries: 3,
            retry_delay_ms: 500,
            max_retry_delay_seconds: 60,
            timeout_seconds: 30,
            connect_timeout_seconds: 10,
            user_agent: format!(
                "luogu/{} (+https://github.com/mico-v/luogu)",
                env!("CARGO_PKG_VERSION")
            ),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct JudgeConfig {
    pub compiler: String,
    pub cpp_standard: String,
    pub optimization: String,
    pub extra_flags: Vec<String>,
    pub timeout_seconds: f64,
    pub output_limit_bytes: u64,
    pub compile_timeout_seconds: f64,
    pub compile_output_limit_bytes: u64,
    pub cache: bool,
    pub comparison: String,
    pub watch_interval_ms: u64,
    pub python: String,
    pub rust_compiler: String,
    pub rust_flags: Vec<String>,
}
impl Default for JudgeConfig {
    fn default() -> Self {
        Self {
            compiler: "g++".into(),
            cpp_standard: "c++17".into(),
            optimization: "O2".into(),
            extra_flags: Vec::new(),
            timeout_seconds: 3.0,
            output_limit_bytes: 4 * 1024 * 1024,
            compile_timeout_seconds: 30.0,
            compile_output_limit_bytes: 1024 * 1024,
            cache: true,
            comparison: "tokens".into(),
            watch_interval_ms: 250,
            python: "python3".into(),
            rust_compiler: "rustc".into(),
            rust_flags: vec!["--edition=2021".into(), "-O".into()],
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub history_limit: usize,
}
impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8787,
            history_limit: 200,
        }
    }
}

pub(crate) fn parse_opt_level(raw: &str) -> Result<&'static str> {
    let normalized = raw.trim().to_ascii_uppercase();
    match normalized.as_str() {
        "NONE" | "O0" => Ok("O0"),
        "O1" => Ok("O1"),
        "O2" => Ok("O2"),
        "O3" => Ok("O3"),
        "OS" => Ok("Os"),
        _ => Err(anyhow!(
            "unsupported --opt value: {} (supported: none/O1/O2/O3/Os)",
            raw
        )),
    }
}

pub(crate) fn parse_cpp_standard(raw: &str) -> Result<&'static str> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "c++11" => Ok("c++11"),
        "c++14" => Ok("c++14"),
        "c++17" => Ok("c++17"),
        "c++20" => Ok("c++20"),
        "c++23" => Ok("c++23"),
        "c++26" => Ok("c++26"),
        _ => Err(anyhow!(
            "unsupported cpp_standard value: {} (supported: c++11/c++14/c++17/c++20/c++23/c++26)",
            raw
        )),
    }
}

pub fn validate_timeout(value: f64) -> Result<()> {
    if !value.is_finite() || value <= 0.0 || value > 86400.0 {
        return Err(anyhow!(
            "judge timeout must be finite and in (0, 86400] seconds"
        ));
    }
    Ok(())
}

fn validate_component(value: &str, field: &str) -> Result<()> {
    use std::path::Component;
    let mut components = Path::new(value).components();
    if value.is_empty()
        || value.contains(['/', '\\'])
        || !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
    {
        return Err(anyhow!("{field} must be a single filename, got {value:?}"));
    }
    Ok(())
}

impl Config {
    pub fn effective_json(&self) -> serde_json::Value {
        serde_json::json!({
            "directories": self.directories, "naming": self.naming,
            "source": self.source, "template": {"code": self.template, "path": ""},
            "testcases": {"input_format": self.testcases.input_format, "output_format": self.testcases.output_format},
            "network": self.network, "editor": self.editor, "judge": self.judge, "server": self.server,
        })
    }

    fn validate(&self) -> Result<()> {
        validate_component(&self.source, "source")?;
        anyhow::ensure!(
            [Some("cpp"), Some("cc"), Some("cxx"), Some("py"), Some("rs")]
                .contains(&Path::new(&self.source).extension().and_then(|s| s.to_str())),
            "source must be a C++, Python or Rust filename"
        );
        let tc_path = self.directories.testcases();
        anyhow::ensure!(
            !tc_path
                .components()
                .any(|c| c.as_os_str().to_string_lossy().starts_with(".luogu")),
            "testcases directory is reserved for internal/custom data"
        );
        if tc_path.is_absolute()
            || tc_path
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || tc_path.to_string_lossy().contains('\\')
        {
            return Err(anyhow!(
                "directories.testcases must be a relative subdirectory without '..'"
            ));
        }
        for (name, pattern) in [
            ("input_format", &self.testcases.input_format),
            ("output_format", &self.testcases.output_format),
        ] {
            if !pattern.contains("$(TCNUM)") {
                return Err(anyhow!("testcases.{name} must contain $(TCNUM)"));
            }
            let expanded = expand_format(pattern, "main", 0);
            if expanded.contains("$(") {
                return Err(anyhow!("unknown placeholder in testcases.{name}"));
            }
            validate_component(&expanded, &format!("testcases.{name}"))?;
        }
        if self.testcases.input_format == self.testcases.output_format {
            return Err(anyhow!("input_format and output_format must differ"));
        }
        self.testcases.input_regex()?;
        self.naming.training_name(1, "test")?;
        self.naming.contest_name(1, "test")?;
        self.naming.problem_name("P1000", "test")?;
        if self.network.timeout_seconds == 0
            || self.network.connect_timeout_seconds == 0
            || self.network.timeout_seconds > 86400
            || self.network.connect_timeout_seconds > 86400
        {
            return Err(anyhow!("network timeouts must be in 1..=86400 seconds"));
        }
        if self.network.retries > 10
            || self.network.retry_delay_ms > 60_000
            || self.network.max_retry_delay_seconds > 3600
        {
            return Err(anyhow!("network retry settings exceed safe limits"));
        }
        if !self.judge.compile_timeout_seconds.is_finite()
            || self.judge.compile_timeout_seconds <= 0.0
            || self.judge.compile_timeout_seconds > 86400.0
            || self.judge.compile_output_limit_bytes == 0
            || !(10..=60000).contains(&self.judge.watch_interval_ms)
        {
            return Err(anyhow!("invalid compile/watch limits"));
        }
        if !["tokens", "exact"].contains(&self.judge.comparison.as_str()) {
            return Err(anyhow!("judge.comparison must be tokens or exact"));
        }
        if self
            .editor
            .command
            .first()
            .is_some_and(|s| s.trim().is_empty())
            || self.judge.python.trim().is_empty()
            || self.judge.rust_compiler.trim().is_empty()
        {
            return Err(anyhow!("tool executables cannot be empty"));
        }
        if self.network.user_agent.trim().is_empty() {
            return Err(anyhow!("network.user_agent cannot be empty"));
        }
        reqwest::header::HeaderValue::from_str(&self.network.user_agent)
            .context("invalid network.user_agent")?;
        if self.judge.compiler.trim().is_empty() {
            return Err(anyhow!("judge.compiler cannot be empty"));
        }
        parse_cpp_standard(&self.judge.cpp_standard)?;
        parse_opt_level(&self.judge.optimization)?;
        validate_timeout(self.judge.timeout_seconds)?;
        if self.judge.output_limit_bytes == 0 || self.judge.output_limit_bytes > 1024 * 1024 * 1024
        {
            return Err(anyhow!(
                "judge.output_limit_bytes must be in 1..=1073741824"
            ));
        }
        if self.server.host.trim().is_empty()
            || self.server.port == 0
            || self.server.history_limit == 0
        {
            return Err(anyhow!(
                "server host, port and history_limit must not be empty/zero"
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tpl(code: Option<&str>, path: Option<&str>) -> TemplateConfig {
        TemplateConfig {
            code: code.map(str::to_string),
            path: path.map(str::to_string),
        }
    }

    #[test]
    fn none_when_empty() {
        let cfg = resolve_template(&tpl(None, None), Path::new("luogu_config.json")).unwrap();
        assert_eq!(cfg, None);
        let cfg =
            resolve_template(&tpl(Some(""), Some("")), Path::new("luogu_config.json")).unwrap();
        assert_eq!(cfg, None);
    }

    #[test]
    fn inline_code_wins() {
        let cfg = resolve_template(
            &tpl(Some("int main(){}"), Some("missing.cpp")),
            Path::new("luogu_config.json"),
        )
        .unwrap();
        assert_eq!(cfg.as_deref(), Some("int main(){}"));
    }

    #[test]
    fn reads_external_path() {
        let dir = std::env::temp_dir().join(format!("luogu_cfg_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("luogu_config.json");
        fs::write(dir.join("main.cpp"), "// template\n").unwrap();
        let cfg = resolve_template(&tpl(None, Some("main.cpp")), &config_path).unwrap();
        assert_eq!(cfg.as_deref(), Some("// template\n"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn default_testcase_names() {
        let tc = TestcasesConfig::default();
        assert_eq!(tc.directory(), "testcases");
        assert_eq!(tc.input_name("main", 0), "main.0.in");
        assert_eq!(tc.output_name("main", 0), "main.0.ans");
        assert_eq!(tc.input_name("main", 12), "main.12.in");
    }

    #[test]
    fn parses_input_names() {
        let tc = TestcasesConfig::default();
        let re = tc.input_regex().unwrap();

        let caps = re.captures("main.7.in").unwrap();
        assert_eq!(caps.name("fnoext").unwrap().as_str(), "main");
        assert_eq!(caps.name("tcnum").unwrap().as_str(), "7");

        // Output files and the legacy layout must not match.
        assert!(re.captures("main.7.ans").is_none());
        assert!(re.captures("sample1.in").is_none());
    }

    #[test]
    fn default_config_text_has_testcases() {
        let text = default_config_text().unwrap();
        let cfg: ConfigFile = serde_json::from_str(&text).unwrap();
        assert_eq!(cfg.source, "main.cpp");
        assert_eq!(cfg.testcases.directory, "testcases");
        assert_eq!(cfg.testcases.input_format, "$(FNOEXT).$(TCNUM).in");
        assert_eq!(cfg.testcases.output_format, "$(FNOEXT).$(TCNUM).ans");
        assert_eq!(
            cfg.directories.problems.as_deref(),
            Some(Path::new("problems"))
        );
        assert_eq!(
            cfg.directories.training.as_deref(),
            Some(Path::new("training"))
        );
        assert_eq!(
            cfg.directories.contest.as_deref(),
            Some(Path::new("contest"))
        );
        assert_eq!(
            cfg.directories.testcases.as_deref(),
            Some(Path::new("testcases"))
        );
        assert_eq!(cfg.directories.state.as_deref(), Some(Path::new(".luogu")));
        assert_eq!(cfg.naming.training.as_deref(), Some("$(ID)-$(TITLE)"));
        assert_eq!(cfg.naming.contest.as_deref(), Some("$(ID)-$(TITLE)"));
        assert_eq!(cfg.naming.problem.as_deref(), Some("$(ID)-$(TITLE)"));
    }

    #[test]
    fn testcases_section_is_optional() {
        let cfg: ConfigFile =
            serde_json::from_str(r#"{"template":{"code":"","path":""}}"#).unwrap();
        assert_eq!(cfg.source, "main.cpp");
        assert_eq!(cfg.testcases.directory, "testcases");
        assert_eq!(cfg.testcases.input_format, "$(FNOEXT).$(TCNUM).in");

        let cfg: ConfigFile = serde_json::from_str(r#"{"testcases":{"directory":"tc"}}"#).unwrap();
        assert_eq!(cfg.source, "main.cpp");
        assert_eq!(cfg.testcases.directory, "tc");
        assert_eq!(cfg.testcases.input_format, "$(FNOEXT).$(TCNUM).in");
        assert_eq!(cfg.testcases.output_format, "$(FNOEXT).$(TCNUM).ans");
    }

    #[test]
    fn directories_section_overrides_defaults() {
        let cfg: ConfigFile = serde_json::from_str(
            r#"{
                "directories": {
                    "problems": "src/problem",
                    "training": "sets/training",
                    "contest": "sets/contest",
                    "testcases": "samples",
                    "state": ".cache/luogu"
                }
            }"#,
        )
        .unwrap();

        let dirs = resolve_directories(cfg.directories, cfg.testcases.directory());

        assert_eq!(dirs.problems(), Path::new("src/problem"));
        assert_eq!(dirs.training(), Path::new("sets/training"));
        assert_eq!(dirs.contest(), Path::new("sets/contest"));
        assert_eq!(dirs.testcases(), Path::new("samples"));
        assert_eq!(dirs.state(), Path::new(".cache/luogu"));
    }

    #[test]
    fn legacy_testcase_directory_is_still_supported() {
        let cfg: ConfigFile =
            serde_json::from_str(r#"{"testcases":{"directory":"legacy-tests"}}"#).unwrap();

        let dirs = resolve_directories(cfg.directories, cfg.testcases.directory());

        assert_eq!(dirs.testcases(), Path::new("legacy-tests"));
        assert!(validate_directories(&dirs).is_ok());
    }

    #[test]
    fn empty_directory_configuration_is_rejected() {
        let dirs = DirectoriesConfig {
            problems: PathBuf::new(),
            ..DirectoriesConfig::default()
        };

        assert!(validate_directories(&dirs).is_err());
    }

    #[test]
    fn naming_templates_include_ids_and_sanitized_titles() {
        let cfg: ConfigFile = serde_json::from_str(
            r#"{
                "naming": {
                    "training": "$(ID)-$(TITLE)",
                    "contest": "contest-$(TITLE)-$(ID)",
                    "problem": "$(ID)-$(TITLE)"
                }
            }"#,
        )
        .unwrap();
        let naming = resolve_naming(cfg.naming);

        assert_eq!(
            naming.training_name(113, "线性表/队列").unwrap(),
            "113-线性表-队列"
        );
        assert_eq!(
            naming.contest_name(42, "测试:赛").unwrap(),
            "contest-测试-赛-42"
        );
        assert_eq!(naming.problem_name("P1000", "A/B").unwrap(), "P1000-A-B");
    }

    #[test]
    fn invalid_naming_templates_are_rejected() {
        let naming = NamingConfig {
            training: "nested/$(ID)".to_string(),
            ..NamingConfig::default()
        };

        assert!(naming.training_name(1, "test").is_err());
    }
}
