use crate::{
    cli::FetchArgs,
    config, output, problem, storage,
    target::{parse_fetch_target, FetchTarget},
};
use anyhow::Result;
pub fn run(args: FetchArgs) -> Result<()> {
    let cfg = config::load()?;
    let base = args
        .base_dir
        .as_deref()
        .unwrap_or_else(|| cfg.directories().problems());
    storage::migrate_legacy_problem_root(base)?;
    match parse_fetch_target(&args.pid)? {
        FetchTarget::Problem(pid) => {
            storage::validate_problem_id(&pid)?;
            anyhow::ensure!(
                !args.retry_failed,
                "--retry-failed requires a collection target"
            );
            let changed = problem::fetch(&pid, base, args.force)?;
            if args.edit {
                crate::commands::local::open_path(&base.join(&pid))?;
            }
            if output::json() {
                output::emit(
                    &serde_json::json!({"pid":pid,"downloaded":changed,"path":base.join(&pid)}),
                )
            } else {
                println!(
                    "{} {} ({})",
                    if changed {
                        "Downloaded"
                    } else {
                        "Complete; skipped"
                    },
                    pid,
                    base.join(&pid).display()
                );
                Ok(())
            }
        }
        FetchTarget::Training(id) => {
            anyhow::ensure!(!args.edit, "--edit requires a single problem");
            crate::commands::training::fetch_training_set(
                id,
                base,
                &cfg,
                args.force,
                args.retry_failed,
            )
        }
        FetchTarget::Contest(id) => {
            anyhow::ensure!(!args.edit, "--edit requires a single problem");
            crate::commands::contest::download(id, base, &cfg, args.force, args.retry_failed)
        }
    }
}
