//! Bounded process runner. This is resource limiting, NOT a security sandbox.
use anyhow::{Context, Result};
use std::{
    fs,
    io::Read,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};
static CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn initialize_signals() -> Result<()> {
    ctrlc::set_handler(|| CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed))
        .context("install termination handler")?;
    Ok(())
}
pub fn cancelled() -> bool {
    CANCELLED.load(std::sync::atomic::Ordering::Relaxed)
}
pub fn check_cancelled() -> Result<()> {
    if cancelled() {
        Err(crate::output::failure(130, "interrupted"))
    } else {
        Ok(())
    }
}
struct ChildGuard(std::process::Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", self.0.id())])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(windows)]
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = Command::new("taskkill")
                .args(["/PID", &self.0.id().to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub struct Output {
    pub status: Option<ExitStatus>,
    pub stdout: String,
    pub stdout_bytes: Vec<u8>,
    pub stderr: String,
    pub output_exceeded: bool,
    pub elapsed_ms: f64,
}
struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub fn run(
    cmd: &mut Command,
    cwd: &Path,
    input: Option<&Path>,
    timeout: f64,
    limit: u64,
) -> Result<Output> {
    check_cancelled()?;
    let dir = std::env::temp_dir().join(format!(
        "luogu_run_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    fs::create_dir(&dir)?;
    let scratch = Scratch(dir);
    let out = scratch.0.join("stdout");
    let err = scratch.0.join("stderr");
    cmd.current_dir(cwd)
        .stdin(match input {
            Some(p) => Stdio::from(fs::File::open(p)?),
            None => Stdio::null(),
        })
        .stdout(fs::File::create(&out)?)
        .stderr(fs::File::create(&err)?);
    // Separate process group on Unix allows timeout cleanup of compiler/solution descendants.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let start = Instant::now();
    let mut child = ChildGuard(cmd.spawn().with_context(|| format!("spawn {cmd:?}"))?);
    let mut exceeded = false;
    let status = loop {
        if cancelled() {
            break None;
        }
        let size = fs::metadata(&out)?
            .len()
            .saturating_add(fs::metadata(&err)?.len());
        if size > limit {
            exceeded = true;
            break None;
        }
        if let Some(status) = child.0.try_wait()? {
            break Some(status);
        }
        if start.elapsed() >= Duration::from_secs_f64(timeout) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    drop(child);
    check_cancelled()?;
    let read = |path: &Path| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(limit).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    // Recheck after exit: fast writers can exceed the cap between poll intervals.
    exceeded |= fs::metadata(&out)?
        .len()
        .saturating_add(fs::metadata(&err)?.len())
        > limit;
    let stdout_bytes = read(&out)?;
    Ok(Output {
        status,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stdout_bytes,
        stderr: String::from_utf8_lossy(&read(&err)?).into_owned(),
        output_exceeded: exceeded,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn timeout_terminates_descendants_in_the_process_group() {
        let root = std::env::temp_dir().join(format!(
            "luogu_tree_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "(sleep 1; echo survived > marker) & wait"]);
        let result = super::run(&mut command, &root, None, 0.05, 4096).unwrap();
        assert!(result.status.is_none());
        std::thread::sleep(std::time::Duration::from_millis(1200));
        assert!(!root.join("marker").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
