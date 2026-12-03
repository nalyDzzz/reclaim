//! Optional parts of Windows people turn on themselves, like WSL. Windows'
//! own DISM turns them on and off, and finishes after a restart.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::Command;

use anyhow::Context;
use serde::Serialize;

use crate::error::CmdResult;
use crate::system::{is_elevated, powershell};

struct Definition {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    /// Windows' names for the parts turning it on needs.
    enable: &'static [&'static str],
    /// The parts turning it off removes. Usually the same, but WSL leaves the
    /// virtual machine platform on, since other apps use it too.
    disable: &'static [&'static str],
}

const FEATURES: &[Definition] = &[
    Definition {
        id: "wsl",
        name: "Windows Subsystem for Linux",
        description: "Runs Linux and its tools alongside Windows. After restarting, get a distribution like Ubuntu from the Microsoft Store.",
        enable: &["Microsoft-Windows-Subsystem-Linux", "VirtualMachinePlatform"],
        disable: &["Microsoft-Windows-Subsystem-Linux"],
    },
    Definition {
        id: "sandbox",
        name: "Windows Sandbox",
        description: "A throwaway copy of Windows for trying programs you don't trust. Everything in it is deleted when you close it.",
        enable: &["Containers-DisposableClientVM"],
        disable: &["Containers-DisposableClientVM"],
    },
    Definition {
        id: "hyperv",
        name: "Hyper-V",
        description: "Microsoft's virtual machine manager, for running other operating systems in a window.",
        enable: &["Microsoft-Hyper-V-All"],
        disable: &["Microsoft-Hyper-V-All"],
    },
    Definition {
        id: "netfx3",
        name: ".NET Framework 3.5",
        description: "Needed by some older programs and games. Windows downloads it from Windows Update, which can take a few minutes.",
        enable: &["NetFx3"],
        disable: &["NetFx3"],
    },
];

/// `Win32_OptionalFeature`'s install states.
const ENABLED: u32 = 1;
const DISABLED: u32 = 2;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Feature {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    enabled: bool,
}

/// Each feature's install state, by Windows' name for it. Readable without
/// administrator rights.
fn install_states() -> anyhow::Result<HashMap<String, u32>> {
    let filter = FEATURES.iter().flat_map(|f| f.enable.iter()).map(|name| format!("Name='{name}'")).collect::<Vec<_>>().join(" OR ");
    let script = format!(
        "Get-CimInstance -ClassName Win32_OptionalFeature -Filter \"{filter}\" | ForEach-Object {{ \"$($_.Name)=$($_.InstallState)\" }}"
    );
    Ok(parse_states(&powershell(&script)?))
}

fn parse_states(output: &str) -> HashMap<String, u32> {
    output
        .lines()
        .filter_map(|line| {
            let (name, state) = line.trim().split_once('=')?;
            Some((name.to_string(), state.trim().parse().ok()?))
        })
        .collect()
}

/// The features this edition of Windows has. Home has no Hyper-V or Sandbox.
fn features(states: &HashMap<String, u32>) -> Vec<Feature> {
    FEATURES
        .iter()
        .filter(|f| f.enable.iter().all(|n| matches!(states.get(*n), Some(&ENABLED | &DISABLED))))
        .map(|f| Feature {
            id: f.id,
            name: f.name,
            description: f.description,
            enabled: f.enable.iter().all(|n| states.get(*n) == Some(&ENABLED)),
        })
        .collect()
}

#[tauri::command]
pub async fn list_features() -> CmdResult<Vec<Feature>> {
    let list = tauri::async_runtime::spawn_blocking(|| install_states().map(|s| features(&s))).await??;
    Ok(list)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureChange {
    /// Windows finishes the change when the PC restarts.
    restart_needed: bool,
}

/// DISM's exit code for "done, but restart to finish".
const RESTART_NEEDED: i32 = 3010;

/// DISM prints the reason for a failure near the end, after "Error:".
fn dism_error(output: &str) -> String {
    let lines: Vec<&str> = output.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let reason =
        lines.iter().position(|l| l.starts_with("Error:")).map(|i| lines[i + 1..].iter().take(2).copied().collect::<Vec<_>>().join(" "));
    reason.filter(|r| !r.is_empty()).unwrap_or_else(|| "Windows couldn't change this feature.".to_string())
}

fn dism(action: &str, name: &str) -> anyhow::Result<bool> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut args =
        vec!["/Online".to_string(), "/English".to_string(), format!("/{action}"), format!("/FeatureName:{name}"), "/NoRestart".to_string()];
    if action == "Enable-Feature" {
        // Turns on the parts it depends on too.
        args.push("/All".to_string());
    }
    let out = Command::new(crate::paths::system32("dism.exe"))
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Couldn't start DISM")?;
    match out.status.code() {
        Some(0) => Ok(false),
        Some(RESTART_NEEDED) => Ok(true),
        _ => anyhow::bail!("{}", dism_error(&String::from_utf8_lossy(&out.stdout))),
    }
}

#[tauri::command]
pub async fn set_feature(id: String, enabled: bool) -> CmdResult<FeatureChange> {
    crate::error::ensure!(is_elevated(), "Needs administrator rights. Restart Reclaim as administrator to change this.");
    let feature = FEATURES.iter().find(|f| f.id == id).context("Unknown feature")?;
    let change = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<FeatureChange> {
        let (action, names) = if enabled { ("Enable-Feature", feature.enable) } else { ("Disable-Feature", feature.disable) };
        let mut restart_needed = false;
        for name in names {
            restart_needed |= dism(action, name)?;
        }
        Ok(FeatureChange { restart_needed })
    })
    .await??;
    Ok(change)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_what_this_edition_has() {
        let states = parse_states(
            "Microsoft-Windows-Subsystem-Linux=1\r\nVirtualMachinePlatform=2\r\nNetFx3=1\r\nContainers-DisposableClientVM=3\r\n",
        );
        let list = features(&states);
        let ids: Vec<_> = list.iter().map(|f| f.id).collect();
        // Sandbox is absent (3) and Hyper-V isn't listed at all, as on Home.
        assert_eq!(ids, ["wsl", "netfx3"]);
        // WSL needs both parts on to count as on.
        assert!(!list[0].enabled && list[1].enabled);
    }

    #[test]
    fn finds_dism_failure_reasons() {
        let out = "Deployment Image Servicing and Management tool\r\nVersion: 10.0\r\n\r\nError: 0x800f081f\r\n\r\nThe source files could not be found.\r\nUse the \"Source\" option.\r\n\r\nThe DISM log file can be found at C:\\Windows\\Logs\\DISM\\dism.log\r\n";
        assert_eq!(dism_error(out), "The source files could not be found. Use the \"Source\" option.");
        assert_eq!(dism_error("nothing useful"), "Windows couldn't change this feature.");
    }
}
