use crate::{cli::TrainingArgs, config, net, storage};
use anyhow::Result;
use colored::Colorize;
use std::path::Path;
pub fn run(args: TrainingArgs) -> Result<()> {
    if args.list {
        return list_trainings(&args);
    }
    let cfg = config::load()?;
    let base = args
        .base_dir
        .as_deref()
        .unwrap_or_else(|| cfg.directories().problems());
    storage::migrate_legacy_problem_root(base)?;
    let id = args
        .id
        .ok_or_else(|| anyhow::anyhow!("training ID required (or use --list)"))?;
    fetch_training_set(id, base, &cfg, args.force, args.retry_failed)
}
pub fn fetch_training_set(
    id: i64,
    base: &Path,
    cfg: &config::Config,
    force: bool,
    retry_failed: bool,
) -> Result<()> {
    anyhow::ensure!(id > 0, "training ID must be positive");
    let training = net::fetch_training(id)?.training;
    let dir = cfg
        .directories()
        .training()
        .join(cfg.naming().training_name(id, &training.name)?);
    let entries = training
        .problems
        .into_iter()
        .map(|p| (p.pid, p.title))
        .collect();
    crate::collection::import(
        &training.name,
        entries,
        base,
        &dir,
        cfg,
        force,
        retry_failed,
    )
}
fn list_trainings(args: &TrainingArgs) -> Result<()> {
    let data = net::fetch_training_list(args.page, args.keyword.as_deref(), None)?;

    if crate::output::json() {
        return crate::output::emit(&data);
    }
    let trainings = &data.trainings.result;
    if trainings.is_empty() {
        println!("{} No training sets found.", "ℹ".cyan());
        return Ok(());
    }

    println!();
    println!("{} Public training sets:", "📚".cyan().bold());
    println!(
        "{}",
        format!(
            "{:<8} | {:<40} | {:<10} | {:<10}",
            "ID", "Name", "Problems", "Marks"
        )
        .cyan()
    );
    println!("{}", "─".repeat(78).cyan());

    for t in trainings {
        let name = if t.name.chars().count() > 37 {
            format!("{}...", t.name.chars().take(34).collect::<String>())
        } else {
            t.name.clone()
        };
        println!(
            "{:<8} | {:<40} | {:<10} | {:<10}",
            t.id.to_string().cyan().bold(),
            name,
            t.problemCount.to_string().green(),
            t.markCount.to_string().yellow(),
        );
    }

    println!();
    if data.trainings.count > args.page * 20 {
        println!("{} Use --page {} to see more", "💡".cyan(), args.page + 1);
    }

    Ok(())
}
