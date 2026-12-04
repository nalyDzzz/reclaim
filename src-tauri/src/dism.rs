//! Runs DISM, Windows' own tool for servicing the running copy of Windows:
//! its optional features, reserved storage, and the like. It needs
//! administrator rights.

use std::os::windows::process::CommandExt;
use std::process::Command;

use anyhow::Context;

pub struct Output {
    pub code: Option<i32>,
    pub text: String,
}

/// Runs DISM on this Windows, in English so its output can be read.
pub fn run(args: &[&str]) -> anyhow::Result<Output> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new(crate::paths::system32("dism.exe"))
        .args(["/Online", "/English"])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Couldn't start DISM")?;
    Ok(Output { code: out.status.code(), text: String::from_utf8_lossy(&out.stdout).into_owned() })
}

/// DISM prints the reason for a failure near the end, after "Error:".
pub fn error(output: &str) -> Option<String> {
    let lines: Vec<&str> = output.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let at = lines.iter().position(|l| l.starts_with("Error:"))?;
    let reason = lines[at + 1..].iter().take(2).copied().collect::<Vec<_>>().join(" ");
    (!reason.is_empty()).then_some(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_failure_reasons() {
        let out = "Deployment Image Servicing and Management tool\r\nVersion: 10.0\r\n\r\nError: 0x800f081f\r\n\r\nThe source files could not be found.\r\nUse the \"Source\" option.\r\n\r\nThe DISM log file can be found at C:\\Windows\\Logs\\DISM\\dism.log\r\n";
        assert_eq!(error(out).as_deref(), Some("The source files could not be found. Use the \"Source\" option."));
        assert_eq!(error("nothing useful"), None);
    }
}
