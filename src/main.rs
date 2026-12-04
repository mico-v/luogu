mod cli;
mod collection;
mod commands;
mod config;
mod models;
mod net;
mod output;
mod problem;
mod process;
mod storage;
mod target;
mod workspace;

use anyhow::Result;
use clap::Parser;

fn main() {
    if let Err(err) = run() {
        let code = err.downcast_ref::<output::Exit>().map(|e| e.0).unwrap_or(1);
        if output::json() {
            eprintln!(
                "{}",
                serde_json::json!({"schema_version":1,"ok":false,"error":{"code":code,"message":format!("{err:#}")}})
            );
        } else {
            eprintln!("error: {err:#}");
        }
        std::process::exit(code);
    }
}

fn run() -> Result<()> {
    let argv: Vec<_> = std::env::args_os().collect();
    let json = argv
        .windows(2)
        .any(|w| w[0] == "--format" && w[1] == "json")
        || argv.iter().any(|a| a == "--format=json");
    if json {
        output::initialize(cli::OutputFormat::Json);
    }
    let cli = match cli::Cli::try_parse_from(&argv) {
        Ok(cli) => cli,
        Err(error) => {
            if error.use_stderr() {
                return Err(output::failure(64, error.to_string()));
            }
            error.print()?;
            return Ok(());
        }
    };
    output::initialize(cli.format);
    if let cli::Commands::Completions { shell } = cli.command {
        return commands::completions::run(shell);
    }
    if let cli::Commands::Config(command) = &cli.command {
        if matches!(
            command,
            cli::ConfigCommand::Init { .. } | cli::ConfigCommand::Path
        ) {
            return workspace::run(command, &cli);
        }
    }
    workspace::initialize(&cli)?;
    if let cli::Commands::Config(command) = &cli.command {
        return workspace::run(command, &cli);
    }
    match cli.command {
        cli::Commands::Config(_) | cli::Commands::Completions { .. } => unreachable!(),
        cli::Commands::Open { pid } => commands::local::open(pid),
        cli::Commands::Doctor => commands::local::doctor(),
        cli::Commands::Status { collection } => commands::local::status(collection),
        cli::Commands::Testcase(args) => commands::testcase::run(args),
        cli::Commands::SourceReset { pid, yes } => commands::local::reset_source(pid, yes),
        cli::Commands::Fetch(args) => commands::fetch::run(args),
        cli::Commands::Judge(args) => commands::judge::run(args),
        cli::Commands::Catalog(args) => commands::catalog::run(args),
        cli::Commands::Serve(args) => commands::serve::run(args),

        cli::Commands::Search(args) => commands::search::run(args),
        cli::Commands::Training(args) => commands::training::run(args),
        cli::Commands::Contest(args) => commands::contest::run(args),
        cli::Commands::User(args) => commands::user::run(args),
        cli::Commands::Solution(args) => commands::solution::run(args),
        cli::Commands::Record(args) => commands::record::run(args),
        cli::Commands::Tags => commands::tags::run(),
        cli::Commands::Rank(args) => commands::rank::run(args),
    }
}
