use anyhow::Result;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
static JSON: AtomicBool = AtomicBool::new(false);
pub fn initialize(format: crate::cli::OutputFormat) {
    JSON.store(format == crate::cli::OutputFormat::Json, Ordering::Relaxed);
    if json() {
        colored::control::set_override(false);
    }
}
pub fn json() -> bool {
    JSON.load(Ordering::Relaxed)
}
pub fn emit<T: Serialize>(data: &T) -> Result<()> {
    emit_result(data, true)
}
pub fn emit_result<T: Serialize>(data: &T, ok: bool) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string(&serde_json::json!({"schema_version":1,"ok":ok,"data":data}))?
    );
    Ok(())
}
#[derive(Debug)]
pub struct Exit(pub i32, pub String);
impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Exit {}
pub fn failure(code: i32, message: impl Into<String>) -> anyhow::Error {
    Exit(code, message.into()).into()
}

#[macro_export]
macro_rules! progress {
    ($($arg:tt)*) => {if !$crate::output::json(){eprintln!($($arg)*);}};
}
