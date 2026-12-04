use crate::cli::{Cli, CompletionShell};
use anyhow::Result;
use clap::CommandFactory;
pub fn run(shell: CompletionShell) -> Result<()> {
    let shell = match shell {
        CompletionShell::Bash => clap_complete::Shell::Bash,
        CompletionShell::Zsh => clap_complete::Shell::Zsh,
        CompletionShell::Fish => clap_complete::Shell::Fish,
        CompletionShell::Powershell => clap_complete::Shell::PowerShell,
    };
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "luogu", &mut script);
    if crate::output::json() {
        crate::output::emit(&serde_json::json!({"script":String::from_utf8(script)?}))
    } else {
        use std::io::Write;
        std::io::stdout().write_all(&script)?;
        Ok(())
    }
}
