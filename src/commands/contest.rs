use crate::{cli::ContestArgs, config, net, storage};
use anyhow::Result;
use colored::Colorize;
use std::path::Path;
fn method_name(m: i64) -> &'static str {
    match m {
        1 => "OI",
        2 => "ICPC",
        3 => "乐多",
        4 => "IOI",
        _ => "未知",
    }
}

pub fn run(args: ContestArgs) -> Result<()> {
    if args.list {
        return list_contests(&args);
    }
    let cfg = config::load()?;
    let base = args
        .base_dir
        .as_deref()
        .unwrap_or_else(|| cfg.directories().problems());
    storage::migrate_legacy_problem_root(base)?;
    let id = args
        .id
        .ok_or_else(|| anyhow::anyhow!("contest ID required (or use --list)"))?;
    download(id, base, &cfg, args.force, args.retry_failed)
}
pub fn download(
    id: i64,
    base: &Path,
    cfg: &config::Config,
    force: bool,
    retry_failed: bool,
) -> Result<()> {
    anyhow::ensure!(id > 0, "contest ID must be positive");
    let data = net::fetch_contest(id)?;
    let dir = cfg
        .directories()
        .contest()
        .join(cfg.naming().contest_name(id, &data.contest.name)?);
    let entries = data
        .contestProblems
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.problem.pid, p.problem.title))
        .collect();
    crate::collection::import(
        &data.contest.name,
        entries,
        base,
        &dir,
        cfg,
        force,
        retry_failed,
    )
}
fn list_contests(args: &ContestArgs) -> Result<()> {
    let data = net::fetch_contest_list(args.page, args.name.as_deref(), args.method, args.public)?;

    if crate::output::json() {
        return crate::output::emit(&data);
    }
    let contests = &data.contests.result;
    if contests.is_empty() {
        println!("{} No contests found.", "ℹ".cyan());
        return Ok(());
    }

    println!();
    println!("{} Contests:", "🏁".cyan().bold());
    println!(
        "{}",
        format!(
            "{:<8} | {:<35} | {:<15} | {:<8} | {:<10}",
            "ID", "Name", "Time", "Method", "Problems"
        )
        .cyan()
    );
    println!("{}", "─".repeat(88).cyan());

    for c in contests {
        let name = if c.name.chars().count() > 32 {
            format!("{}...", c.name.chars().take(29).collect::<String>())
        } else {
            c.name.clone()
        };
        let start = chrono::DateTime::from_timestamp(c.startTime, 0)
            .map(|t| t.format("%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "?".to_string());
        let end = chrono::DateTime::from_timestamp(c.endTime, 0)
            .map(|t| t.format("%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "?".to_string());

        println!(
            "{:<8} | {:<35} | {:<15} | {:<8} | {:<10}",
            c.id.to_string().cyan().bold(),
            name,
            format!("{} ~ {}", start.cyan(), end.cyan()),
            method_name(c.method),
            c.problemCount.to_string().green(),
        );
    }

    println!();
    if data.contests.count > args.page * 20 {
        println!("{} Use --page {} to see more", "💡".cyan(), args.page + 1);
    }

    Ok(())
}
