//! Reserved storage: space Windows holds back on the system drive so
//! updates, apps, and temporary files always have room, usually about 7 GB.
//! DISM turns it off, which hands the space back, and on again.

use anyhow::bail;
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, REG_DWORD, REG_QWORD};

use super::TargetReport;
use crate::dism;

const RESERVE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager";

/// What the Turn back on button says once reserved storage is off.
pub const UNDO: &str = "Turn reserved storage back on";

fn number(key: &RegKey, name: &str) -> Option<u64> {
    let raw = key.get_raw_value(name).ok()?;
    match raw.vtype {
        REG_DWORD => Some(u64::from(u32::from_le_bytes(raw.bytes.get(..4)?.try_into().ok()?))),
        REG_QWORD => Some(u64::from_le_bytes(raw.bytes.get(..8)?.try_into().ok()?)),
        _ => None,
    }
}

/// How much Windows reserves, from the sizes it keeps for it: a base for
/// updates and temporary files, plus what optional features and languages
/// add. None on PCs that don't have reserved storage.
fn reserved_bytes() -> Option<u64> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(RESERVE).ok()?;
    let base = number(&key, "BaseHardReserveSize")?;
    let rest =
        ["BaseSoftReserveSize", "HardReserveAdjustment", "SoftReserveAdjustment"].iter().filter_map(|n| number(&key, n)).sum::<u64>();
    Some(base + rest).filter(|b| *b > 0)
}

/// An update is using the space right now, and DISM won't turn it off
/// until that's done.
fn in_use() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(RESERVE).ok().and_then(|k| number(&k, "ActiveScenario")).is_some_and(|s| s != 0)
}

/// Reads DISM's answer, like "Reserved storage is enabled."
fn parse_state(output: &str) -> Option<bool> {
    let line = output.lines().map(str::to_lowercase).find(|l| l.contains("reserved storage is"))?;
    if line.contains("disabled") {
        Some(false)
    } else if line.contains("enabled") {
        Some(true)
    } else {
        None
    }
}

/// Whether reserved storage is on. Only DISM can say, as an administrator.
fn enabled() -> anyhow::Result<bool> {
    let out = dism::run(&["/Get-ReservedStorageState"])?;
    if out.code != Some(0) {
        bail!("{}", dism::error(&out.text).unwrap_or_else(|| "Windows couldn't say whether reserved storage is on.".into()));
    }
    match parse_state(&out.text) {
        Some(on) => Ok(on),
        None => bail!("Windows couldn't say whether reserved storage is on."),
    }
}

pub fn analyze(report: &mut TargetReport, elevated: bool) {
    let Some(bytes) = reserved_bytes() else { return };
    report.found = true;
    // Some of the space may hold temporary files, which stay.
    report.up_to = true;
    if !elevated {
        // Without administrator rights there's no asking whether it's on,
        // so this is what it is when it is. It's only shown.
        report.bytes = bytes;
        return;
    }
    match enabled() {
        Ok(true) => {
            report.bytes = bytes;
            if in_use() {
                report.note = Some(
                    "An update is using this space right now, so Windows won't turn it off until the update finishes. Restarting the PC usually finishes it."
                        .into(),
                );
            }
        }
        Ok(false) => {
            report.up_to = false;
            report.note = Some("Reserved storage is off, so there's no space to get back.".into());
            report.undo = Some(UNDO);
        }
        Err(e) => report.note = Some(format!("{e:#}")),
    }
}

pub fn set(on: bool) -> anyhow::Result<()> {
    let out = dism::run(&["/Set-ReservedStorageState", if on { "/State:Enabled" } else { "/State:Disabled" }])?;
    if out.code != Some(0) {
        let fallback = format!("Windows couldn't turn reserved storage {}.", if on { "on" } else { "off" });
        bail!("{}", dism::error(&out.text).unwrap_or(fallback));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dism_state() {
        let on = "Deployment Image Servicing and Management tool\r\nVersion: 10.0.26100.1\r\n\r\nImage Version: 10.0.26100.4349\r\n\r\nReserved storage is enabled.\r\nThe operation completed successfully.\r\n";
        assert_eq!(parse_state(on), Some(true));
        assert_eq!(parse_state(&on.replace("enabled", "disabled")), Some(false));
        assert_eq!(parse_state("The operation completed successfully."), None);
    }

    #[test]
    fn reads_this_pcs_reserve() {
        // Read-only. PCs without reserved storage have no sizes to read.
        let _ = (reserved_bytes(), in_use());
    }
}
