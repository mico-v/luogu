use anyhow::{anyhow, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
pub(crate) fn prepare_collection_files(
    problem_path: &Path,
    collection_dir: &Path,
    pid: &str,
    link_name: &str,
    force: bool,
) -> Result<()> {
    fs::create_dir_all(collection_dir)
        .with_context(|| format!("create {}", collection_dir.display()))?;

    for legacy_name in [
        format!("{pid}.cpp"),
        format!("{pid}.md"),
        format!("{pid}.testcases"),
    ] {
        let legacy_path = collection_dir.join(legacy_name);
        if fs::symlink_metadata(&legacy_path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            fs::remove_file(&legacy_path).with_context(|| {
                format!("remove legacy collection link {}", legacy_path.display())
            })?;
        }
    }

    if link_name != pid {
        let previous_link = collection_dir.join(pid);
        if fs::symlink_metadata(&previous_link)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            fs::remove_file(&previous_link).with_context(|| {
                format!(
                    "remove previous collection link {}",
                    previous_link.display()
                )
            })?;
        }
    }

    create_relative_symlink(problem_path, &collection_dir.join(link_name), true, force)
}

fn create_relative_symlink(target: &Path, link: &Path, is_dir: bool, force: bool) -> Result<()> {
    let target_abs = absolute_link_target(target)?;
    let link_parent = link
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let link_parent_abs = fs::canonicalize(link_parent)
        .with_context(|| format!("resolve {}", link_parent.display()))?;
    let relative_target = relative_path(&link_parent_abs, &target_abs);

    if let Ok(existing) = fs::read_link(link) {
        if existing == relative_target {
            return Ok(());
        }
        if !force {
            return Err(anyhow!(
                "{} already exists and points to {} (use --force to replace it)",
                link.display(),
                existing.display()
            ));
        }
    } else if link.exists() && !force {
        return Err(anyhow!(
            "{} already exists (use --force to replace it)",
            link.display()
        ));
    }

    if force && (link.exists() || fs::symlink_metadata(link).is_ok()) {
        remove_link(link)?;
    }

    create_symlink(&relative_target, link, is_dir)
        .with_context(|| format!("link {} -> {}", link.display(), relative_target.display()))
}

fn absolute_link_target(target: &Path) -> Result<PathBuf> {
    let parent = target
        .parent()
        .ok_or_else(|| anyhow!("target has no parent: {}", target.display()))?;
    let file_name = target
        .file_name()
        .ok_or_else(|| anyhow!("target has no filename: {}", target.display()))?;
    let parent =
        fs::canonicalize(parent).with_context(|| format!("resolve {}", parent.display()))?;
    Ok(parent.join(file_name))
}

fn relative_path(from: &Path, to: &Path) -> PathBuf {
    let from_components: Vec<_> = from.components().collect();
    let to_components: Vec<_> = to.components().collect();
    let common = from_components
        .iter()
        .zip(&to_components)
        .take_while(|(left, right)| left == right)
        .count();

    let mut relative = PathBuf::new();
    for _ in common..from_components.len() {
        relative.push("..");
    }
    for component in &to_components[common..] {
        relative.push(component.as_os_str());
    }
    relative
}

fn remove_link(path: &Path) -> Result<()> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("inspect {}", path.display()))?;
    if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() {
        Err(anyhow!(
            "refusing to remove real directory {}; move it manually before using --force",
            path.display()
        ))
    } else {
        #[cfg(windows)]
        if metadata.file_type().is_symlink() && path.is_dir() {
            return fs::remove_dir(path)
                .with_context(|| format!("remove directory link {}", path.display()));
        }
        fs::remove_file(path).with_context(|| format!("remove {}", path.display()))
    }
}

#[cfg(unix)]
fn create_symlink(target: &Path, link: &Path, _is_dir: bool) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_symlink(target: &Path, link: &Path, is_dir: bool) -> std::io::Result<()> {
    if is_dir {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct CollectionState {
    pub name: String,
    pub problems: Vec<(String, String)>,
    pub failed: std::collections::BTreeMap<String, String>,
}
/// One import service for training sets and contests. Network work never holds metadata locks.
pub fn import(
    name: &str,
    entries: Vec<(String, String)>,
    base: &Path,
    dir: &Path,
    cfg: &crate::config::Config,
    force: bool,
    retry_failed: bool,
) -> Result<()> {
    fs::create_dir_all(dir)?;
    let _guard = crate::storage::lock(&dir.join(".luogu-import.lock"))?;
    let state_path = dir.join(".luogu-collection.json");
    let previous: Option<CollectionState> = fs::read(&state_path)
        .ok()
        .map(|v| serde_json::from_slice(&v))
        .transpose()?;
    if retry_failed && previous.is_none() {
        return Err(anyhow!("no previous import to retry"));
    }
    let mut state = CollectionState {
        name: name.into(),
        problems: entries.clone(),
        failed: std::collections::BTreeMap::new(),
    };
    let mut downloaded = 0;
    let mut skipped = 0;
    let initial = CollectionState {
        name: name.into(),
        problems: entries.clone(),
        failed: entries
            .iter()
            .filter(|(pid, _)| !retry_failed || previous.as_ref().unwrap().failed.contains_key(pid))
            .map(|(pid, _)| (pid.clone(), "pending".into()))
            .collect(),
    };
    crate::storage::atomic_write(&state_path, &serde_json::to_vec_pretty(&initial)?)?;
    for (index, (pid, title)) in entries.iter().enumerate() {
        if retry_failed && !previous.as_ref().unwrap().failed.contains_key(pid) {
            skipped += 1;
            continue;
        }
        let result = (|| -> Result<bool> {
            let pid = crate::target::problem_id(pid)?;
            let changed = crate::problem::fetch(&pid, base, force)?;
            let link = cfg.naming().problem_name(&pid, title)?;
            prepare_collection_files(&base.join(&pid), dir, &pid, &link, force)?;
            Ok(changed)
        })();
        match result {
            Ok(true) => downloaded += 1,
            Ok(false) => skipped += 1,
            Err(e) => {
                crate::progress!("{pid}: {e:#}");
                state.failed.insert(pid.clone(), format!("{e:#}"));
            }
        }
        // Persist after every item so a later retry can recover from interruption.
        let mut checkpoint = CollectionState {
            name: state.name.clone(),
            problems: entries.clone(),
            failed: state.failed.clone(),
        };
        for (pending, _) in entries.iter().skip(index + 1) {
            checkpoint.failed.insert(pending.clone(), "pending".into());
        }
        crate::storage::atomic_write(&state_path, &serde_json::to_vec_pretty(&checkpoint)?)?;
    }
    crate::storage::atomic_write(&state_path, &serde_json::to_vec_pretty(&state)?)?;
    if crate::output::json() {
        crate::output::emit_result(
            &serde_json::json!({"name":name,"downloaded":downloaded,"skipped":skipped,"failed":state.failed,"path":dir}),
            state.failed.is_empty(),
        )?;
    } else {
        println!(
            "{name}: {downloaded} downloaded, {skipped} skipped, {} failed ({})",
            state.failed.len(),
            dir.display()
        );
    }
    if state.failed.is_empty() {
        Ok(())
    } else {
        Err(crate::output::failure(
            3,
            "collection import partially failed; use --retry-failed",
        ))
    }
}
pub fn probe_links(workspace: &Path) -> Result<()> {
    let probe = workspace.join(format!(
        ".luogu-doctor-links-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    fs::create_dir(&probe)?;
    let result = (|| -> Result<()> {
        fs::create_dir(probe.join("target"))?;
        create_symlink(Path::new("target"), &probe.join("link"), true)?;
        anyhow::ensure!(
            probe.join("link").is_dir(),
            "directory symlink does not resolve"
        );
        remove_link(&probe.join("link"))?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(probe);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "luogu_training_{name}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_problem_directory_link_for_collection() {
        let root = temp_dir("links");
        let problems = root.join("problems");
        let training = root.join("training/100");
        let problem = problems.join("P1000");
        fs::create_dir_all(&problem).unwrap();
        fs::write(problem.join("main.cpp"), "// solution\n").unwrap();
        fs::write(problem.join("T.md"), "# Problem\n").unwrap();
        fs::create_dir_all(problem.join("testcases")).unwrap();
        fs::write(problem.join("testcases/main.0.in"), "1 2\n").unwrap();
        fs::write(problem.join("testcases/main.0.ans"), "3\n").unwrap();

        prepare_collection_files(&problem, &training, "P1000", "P1000-测试题目", false).unwrap();

        let problem_link = training.join("P1000-测试题目");
        assert_eq!(
            fs::read_link(&problem_link).unwrap(),
            PathBuf::from("../../problems/P1000")
        );
        assert!(problem_link.is_dir());
        assert_eq!(
            fs::read_to_string(problem_link.join("main.cpp")).unwrap(),
            "// solution\n"
        );
        assert_eq!(
            fs::read_to_string(problem_link.join("T.md")).unwrap(),
            "# Problem\n"
        );
        assert_eq!(
            fs::read_to_string(problem_link.join("testcases/main.0.in")).unwrap(),
            "1 2\n"
        );
        assert!(!training.join("P1000").exists());
        assert!(!training.join("P1000-测试题目.cpp").exists());
        assert!(!training.join("P1000-测试题目.md").exists());
        assert!(!training.join("P1000-测试题目.testcases").exists());

        // Running the same import again is idempotent without --force.
        prepare_collection_files(&problem, &training, "P1000", "P1000-测试题目", false).unwrap();
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn collection_link_keeps_testcases_in_the_problem_directory() {
        let root = temp_dir("source");
        let problem = root.join("problems/P1000");
        let training = root.join("training/100");
        fs::create_dir_all(&problem).unwrap();
        fs::write(problem.join("T.md"), "# Problem\n").unwrap();
        fs::create_dir_all(problem.join("testcases")).unwrap();
        fs::write(problem.join("testcases/main.0.in"), "1 2\n").unwrap();
        fs::write(problem.join("testcases/main.0.ans"), "3\n").unwrap();

        prepare_collection_files(&problem, &training, "P1000", "P1000-测试题目", false).unwrap();

        assert!(!training.join("testcases").exists());
        assert_eq!(
            fs::read_to_string(training.join("P1000-测试题目/testcases/main.0.ans")).unwrap(),
            "3\n"
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn relative_path_walks_up_to_a_sibling_directory() {
        assert_eq!(
            relative_path(
                Path::new("/workspace/training"),
                Path::new("/workspace/problems/P1000/main.cpp")
            ),
            PathBuf::from("../problems/P1000/main.cpp")
        );
    }
    #[test]
    fn force_does_not_delete_real_problem_directories() {
        let root = temp_dir("preserve");
        let dir = root.join("existing");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("solution.cpp"), "valuable").unwrap();
        assert!(remove_link(&dir).is_err());
        assert_eq!(
            fs::read_to_string(dir.join("solution.cpp")).unwrap(),
            "valuable"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn collection_failures_are_persisted_and_return_a_nonzero_exit_code() {
        let root = temp_dir("failed_import");
        let cfg = crate::config::from_value(serde_json::json!({}), &root).unwrap();
        let dir = root.join("collection");
        let entries = vec![("../escape".into(), "invalid".into())];
        for retry in [false, true] {
            let err = super::import(
                "fixture",
                entries.clone(),
                &root.join("problems"),
                &dir,
                &cfg,
                false,
                retry,
            )
            .unwrap_err();
            assert_eq!(err.downcast_ref::<crate::output::Exit>().unwrap().0, 3);
            let state: super::CollectionState =
                serde_json::from_slice(&fs::read(dir.join(".luogu-collection.json")).unwrap())
                    .unwrap();
            assert!(state.failed.contains_key("../escape"));
        }
        fs::remove_dir_all(root).unwrap();
    }
}
