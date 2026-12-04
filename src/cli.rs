use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "luogu", version, about = "Luogu local practice CLI")]
pub struct Cli {
    /// Select a workspace (relative paths are resolved from the invocation directory).
    #[arg(long, global = true, env = "LUOGU_WORKSPACE")]
    pub workspace: Option<PathBuf>,
    /// Load an explicit project config instead of discovering one.
    #[arg(long, global = true, env = "LUOGU_CONFIG")]
    pub config: Option<PathBuf>,
    /// Output format (JSON is a versioned machine-readable envelope).
    #[arg(long, global = true, value_enum, default_value = "text")]
    pub format: OutputFormat,
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Reset source to the configured template, with a timestamped backup; requires --yes.
    SourceReset {
        pid: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Open the current or selected problem in the configured editor.
    Open { pid: Option<String> },
    /// Check local tools and workspace health without network requests.
    Doctor,
    /// Show local practice and collection progress (not online acceptance).
    Status {
        #[arg(long)]
        collection: Option<PathBuf>,
    },
    /// Manage custom tests separately from downloaded samples.
    #[command(subcommand)]
    Testcase(TestcaseCommand),
    /// Generate shell completion script.
    Completions {
        #[arg(value_enum)]
        shell: CompletionShell,
    },
    /// Initialize, inspect, or validate configuration (no network requests).
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Fetch problem and scaffold workspace files.
    Fetch(FetchArgs),
    /// Compile and judge local solution with samples.
    Judge(JudgeArgs),
    /// Show problem/history summary in terminal.
    Catalog(CatalogArgs),
    /// Start local web server for problem catalog/history.
    Serve(ServeArgs),

    // ── New commands ──
    /// Search problems by keyword, difficulty, tag, etc.
    Search(SearchArgs),
    /// Fetch a problem list (training set) and download all its problems.
    Training(TrainingArgs),
    /// Fetch contest info and download all problems.
    Contest(ContestArgs),
    /// Query user information, practice stats, and rating.
    User(UserArgs),
    /// Fetch solutions for a problem.
    Solution(SolutionArgs),
    /// View submission records.
    Record(RecordArgs),
    /// List problem tags.
    Tags,
    /// Show ranking (gu rating or elo).
    Rank(RankArgs),
}

// ── Existing command args ───────────────────────────────────────

#[derive(Args, Debug)]
pub struct FetchArgs {
    /// Problem or training ID/URL, such as P1000 or /training/100.
    #[arg(value_name = "TARGET")]
    pub pid: String,
    /// Override the configured problems directory.
    #[arg(long)]
    pub base_dir: Option<PathBuf>,
    /// Refresh generated files; never overwrite solution source.
    #[arg(long)]
    pub force: bool,
    /// Open the fetched problem using editor.command.
    #[arg(long)]
    pub edit: bool,
    /// Retry only failures from the previous collection import.
    #[arg(long)]
    pub retry_failed: bool,
}

#[derive(Args, Debug)]
pub struct JudgeArgs {
    /// Problem ID to judge.
    pub pid: Option<String>,
    /// Override the configured problems directory.
    #[arg(long)]
    pub base_dir: Option<PathBuf>,
    /// Solution source filename in problem directory (default: main.cpp/main.cc/main.cxx).
    #[arg(long)]
    pub source: Option<String>,
    /// Timeout in seconds for each sample.
    #[arg(long)]
    pub timeout: Option<f64>,
    /// Extra compile flags.
    #[arg(long, num_args = 0.., value_delimiter = ' ')]
    pub cflags: Vec<String>,
    /// Run a test by filename (repeatable).
    #[arg(long = "test")]
    pub tests: Vec<String>,
    #[arg(long)]
    pub fail_fast: bool,
    #[arg(long)]
    pub rerun_failed: bool,
    /// Compare exact bytes instead of whitespace-separated tokens.
    #[arg(long)]
    pub exact: bool,
    #[arg(long)]
    pub no_cache: bool,
    /// Watch local source/test files, debounce changes and rerun sequentially.
    #[arg(long)]
    pub watch: bool,
}

#[derive(Args, Debug)]
pub struct CatalogArgs {
    /// Optional pid filter.
    #[arg(long)]
    pub pid: Option<String>,
    /// Show judge history lines instead of problem list.
    #[arg(long)]
    pub history: bool,
    /// Maximum history entries.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Args, Debug)]
pub struct ServeArgs {
    /// HTTP bind host.
    #[arg(long)]
    pub host: Option<String>,
    /// HTTP bind port.
    #[arg(long)]
    pub port: Option<u16>,
    /// Max history records returned by API.
    #[arg(long)]
    pub history_limit: Option<usize>,
}

// ── New command args ────────────────────────────────────────────

#[derive(Args, Debug)]
pub struct SearchArgs {
    /// Keyword to search (title).
    #[arg(short, long)]
    pub keyword: Option<String>,
    /// Difficulty filter: 0=none, 1=入门, 2=普及-, 3=普及/提高-, 4=普及+/提高, 5=提高+/省选-, 6=省选/NOI-, 7=NOI/NOI+/CTSC
    #[arg(short, long)]
    pub difficulty: Option<i64>,
    /// Problem type: P (main), B (beginner), T (team), etc.
    #[arg(long, default_value = "P")]
    pub ptype: Option<String>,
    /// Tag ID filter (use 'luogu tags' to list).
    #[arg(short, long)]
    pub tag: Option<String>,
    /// Page number.
    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..))]
    pub page: i64,
    /// Order by: pid, title, difficulty, totalSubmit, totalAccepted.
    #[arg(long)]
    pub order_by: Option<String>,
    /// Order: asc or desc.
    #[arg(long)]
    pub order: Option<String>,
    /// Limit results shown per page.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Args, Debug)]
pub struct TrainingArgs {
    /// Training set ID.
    pub id: Option<i64>,
    /// Override the configured problems directory.
    #[arg(long)]
    pub base_dir: Option<PathBuf>,
    /// Overwrite existing problem files.
    #[arg(long)]
    pub force: bool,
    /// List public training sets (with keyword filter).
    #[arg(long)]
    pub list: bool,
    /// Page for listing.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..))]
    pub page: i64,
    /// Search keyword for listing.
    #[arg(long)]
    pub keyword: Option<String>,
    #[arg(long)]
    pub retry_failed: bool,
}

#[derive(Args, Debug)]
pub struct ContestArgs {
    /// Contest ID.
    pub id: Option<i64>,
    /// Override the configured problems directory.
    #[arg(long)]
    pub base_dir: Option<PathBuf>,
    /// Overwrite existing problem files.
    #[arg(long)]
    pub force: bool,
    /// List contests.
    #[arg(long)]
    pub list: bool,
    /// Page for listing.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..))]
    pub page: i64,
    /// Filter by contest name for listing.
    #[arg(long)]
    pub name: Option<String>,
    /// Filter by contest method: 1=OI, 2=ICPC, 3=Ludo, 4=IOI.
    #[arg(long)]
    pub method: Option<i64>,
    /// Filter by contest visibility.
    #[arg(long)]
    pub public: Option<i64>,
    #[arg(long)]
    pub retry_failed: bool,
}

#[derive(Args, Debug)]
pub struct UserArgs {
    /// User UID or name.
    pub uid_or_name: Option<String>,
    /// Search for users by keyword.
    #[arg(short, long)]
    pub search: Option<String>,
    /// Show practice details (passed/submitted problems).
    #[arg(short, long)]
    pub practice: bool,
}

#[derive(Args, Debug)]
pub struct SolutionArgs {
    /// Problem ID.
    pub pid: String,
    /// Page number.
    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..))]
    pub page: i64,
    /// Save solutions to problem directory.
    #[arg(short, long)]
    pub save: bool,
    /// Override the configured problems directory.
    #[arg(long)]
    pub base_dir: Option<PathBuf>,
    /// Show full solution content.
    #[arg(short, long)]
    pub full: bool,
    /// Output solution index to show (1-based).
    #[arg(short, long)]
    pub index: Option<usize>,
}

#[derive(Args, Debug)]
pub struct RecordArgs {
    /// Record ID to view details.
    pub id: Option<i64>,
    /// Filter by problem ID.
    #[arg(long)]
    pub pid: Option<String>,
    /// Filter by user UID.
    #[arg(short, long)]
    pub user: Option<String>,
    /// Filter by status: 0=WA, 1=TLE, 2=MLE, 3=RE, 4=CE, 6=UKE, 7=AC, 8=noip, 11=JGF, 12=FLE
    #[arg(short, long)]
    pub status: Option<i64>,
    /// Page number.
    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..))]
    pub page: i64,
    /// Show source code for a record.
    #[arg(long)]
    pub source: bool,
}

#[derive(Args, Debug)]
pub struct RankArgs {
    /// Ranking type: gu (咕值) or elo (等级分).
    #[arg(short, long = "type", default_value = "gu")]
    pub rtype: String,
    /// Page number.
    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(i64).range(1..))]
    pub page: i64,
    /// Limit results shown.
    #[arg(long, default_value_t = 30)]
    pub limit: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    #[test]
    fn authentication_commands_are_not_exposed() {
        for command in ["login", "logout", "submit"] {
            assert!(Cli::try_parse_from(["luogu", command]).is_err());
        }
    }

    #[test]
    fn every_subcommand_has_valid_clap_arguments() {
        for command in [
            "fetch", "judge", "catalog", "serve", "search", "training", "contest", "user",
            "solution", "record", "tags", "rank",
        ] {
            let error = Cli::try_parse_from(["luogu", command, "--help"]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::DisplayHelp, "command: {command}");
        }
    }

    #[test]
    fn problem_directory_is_a_cli_override() {
        let cli = Cli::try_parse_from(["luogu", "fetch", "P1000"]).unwrap();
        match cli.command {
            Commands::Fetch(args) => assert_eq!(args.base_dir, None),
            _ => panic!("expected fetch command"),
        }

        let cli =
            Cli::try_parse_from(["luogu", "training", "100", "--base-dir", "custom"]).unwrap();
        match cli.command {
            Commands::Training(args) => {
                assert_eq!(args.base_dir, Some(PathBuf::from("custom")))
            }
            _ => panic!("expected training command"),
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum ConfigCommand {
    /// Create a project or global config; never overwrite an existing file.
    Init {
        /// Write the global config and optionally pin --workspace as the default.
        #[arg(long)]
        global: bool,
    },
    /// Read an effective setting using a dotted key.
    Get { key: String },
    /// Set a JSON value (or plain string) and validate before writing.
    Set {
        key: String,
        value: String,
        #[arg(long)]
        global: bool,
    },
    /// Remove a setting from the selected configuration layer.
    Unset {
        key: String,
        #[arg(long)]
        global: bool,
    },
    /// Open the selected configuration file in the configured editor.
    Edit {
        #[arg(long)]
        global: bool,
    },
    /// Print effective configuration and the paths it uses as JSON.
    Show,
    /// Validate all selected configuration files and paths without writing anything.
    Check,
    /// Print the global config path (honors LUOGU_CONFIG_HOME and XDG_CONFIG_HOME).
    Path,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
}
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    Powershell,
}
#[derive(Subcommand, Debug)]
pub enum TestcaseCommand {
    /// Add a named custom test from two UTF-8 files; never overwrite.
    Add {
        name: String,
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        expected: PathBuf,
        #[arg(long)]
        pid: Option<String>,
    },
    List {
        #[arg(long)]
        pid: Option<String>,
    },
    Remove {
        name: String,
        #[arg(long)]
        pid: Option<String>,
    },
}
