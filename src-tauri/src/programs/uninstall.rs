//! Runs a program's own uninstaller and waits for it to exit.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use anyhow::Context;
use rayon::prelude::*;
use serde::Serialize;
use windows::Win32::Foundation::ERROR_CANCELLED;

use super::{Program, open_entry, read_program, split_command};
use crate::error::CmdResult;
use crate::paths::expand_env;
use crate::system::shell_execute_and_wait;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallOutcome {
    exit_code: Option<u32>,
    /// Whether the program's registry entry is still present. Some
    /// uninstallers hand off to a helper process and exit early, so the UI
    /// keeps watching for the entry to disappear.
    still_installed: bool,
}

#[tauri::command]
pub async fn run_uninstaller(id: String, quiet: bool) -> CmdResult<UninstallOutcome> {
    let outcome = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<UninstallOutcome> {
        let entry = open_entry(&id).context("This program is no longer installed")?;
        let program = read_program(&entry).context("This program is no longer installed")?;
        let (file, params) = build_command(&entry.key_name, &program, quiet)?;
        let exit_code = launch_and_wait(&file, &params)?;
        Ok(UninstallOutcome { exit_code, still_installed: super::program_exists(id) })
    })
    .await??;
    Ok(outcome)
}

fn msi_product_code(key_name: &str, uninstall: Option<&str>) -> Option<String> {
    let looks_like_guid = |s: &str| s.len() == 38 && s.starts_with('{') && s.ends_with('}');
    if looks_like_guid(key_name) {
        return Some(key_name.to_string());
    }
    let cmd = uninstall?;
    let start = cmd.find('{')?;
    let end = cmd[start..].find('}')? + start + 1;
    let guid = &cmd[start..end];
    looks_like_guid(guid).then(|| guid.to_string())
}

/// Which of these programs can uninstall without asking anything.
#[tauri::command]
pub async fn can_uninstall_silently(ids: Vec<String>) -> CmdResult<HashMap<String, bool>> {
    let answers = tauri::async_runtime::spawn_blocking(move || {
        ids.into_par_iter()
            .map(|id| {
                let silent = open_entry(&id)
                    .and_then(|entry| Some(silent_command(&entry.key_name, &read_program(&entry)?).is_some()))
                    .unwrap_or(false);
                (id, silent)
            })
            .collect()
    })
    .await?;
    Ok(answers)
}

/// The command that uninstalls the program without asking anything, when
/// it has one: Windows Installer's, the one the installer registered for
/// this, or NSIS's switch for it.
fn silent_command(key_name: &str, program: &Program) -> Option<(String, String)> {
    if program.is_msi
        && let Some(code) = msi_product_code(key_name, program.uninstall_string.as_deref())
    {
        // Always /X: many MSI entries register /I, which opens a "modify" dialog.
        // /qb still shows progress, and Windows' permission prompt when it's needed.
        return Some(("msiexec.exe".into(), format!("/X{code} /qb /norestart")));
    }
    if let Some(quiet) = &program.quiet_uninstall_string {
        return Some(split_command(&expand_env(quiet)));
    }
    let (file, params) = split_command(&expand_env(program.uninstall_string.as_deref()?));
    // NSIS reads /S only as the first switch.
    is_nsis(Path::new(&file)).then(|| (file, format!("/S {params}").trim_end().to_string()))
}

fn build_command(key_name: &str, program: &Program, quiet: bool) -> anyhow::Result<(String, String)> {
    if quiet && let Some(command) = silent_command(key_name, program) {
        return Ok(command);
    }
    if program.is_msi
        && let Some(code) = msi_product_code(key_name, program.uninstall_string.as_deref())
    {
        return Ok(("msiexec.exe".into(), format!("/X{code}")));
    }
    let cmd = program.uninstall_string.as_ref().context("This program didn't register an uninstaller")?;
    Ok(split_command(&expand_env(cmd)))
}

/// How far into an uninstaller NSIS's header is looked for. It follows
/// NSIS's own small program, so it's near the start.
const NSIS_SEARCH_BYTES: u64 = 4 << 20;

/// Whether the uninstaller was made with NSIS (Nullsoft Scriptable Install
/// System), from the signature at the start of its data.
fn is_nsis(exe: &Path) -> bool {
    const SIGNATURE: &[u8] = b"NullsoftInst";
    let is_exe = exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let Ok(file) = std::fs::File::open(exe) else { return false };
    let mut data = Vec::new();
    if !is_exe || file.take(NSIS_SEARCH_BYTES).read_to_end(&mut data).is_err() {
        return false;
    }
    data.windows(SIGNATURE.len()).any(|w| w == SIGNATURE)
}

/// Uninstallers that require elevation trigger a normal UAC prompt instead of failing.
fn launch_and_wait(file: &str, params: &str) -> anyhow::Result<Option<u32>> {
    shell_execute_and_wait(None, file, params).map_err(|err| {
        if err.code() == ERROR_CANCELLED.to_hresult() {
            anyhow::anyhow!("The uninstaller needs administrator approval, and the prompt was declined.")
        } else {
            anyhow::anyhow!("Couldn't start the uninstaller ({file}): {}", err.message())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(uninstall: Option<&str>, quiet: Option<&str>, is_msi: bool) -> Program {
        Program {
            id: "HKCU|test".into(),
            name: "Test".into(),
            version: None,
            publisher: None,
            install_date: None,
            estimated_size: None,
            install_location: None,
            inferred_location: None,
            uninstall_string: uninstall.map(String::from),
            quiet_uninstall_string: quiet.map(String::from),
            display_icon: None,
            url: None,
            comments: None,
            registry_path: String::new(),
            source: super::super::Source::User,
            is_msi,
        }
    }

    #[test]
    fn picks_silent_commands() {
        let code = "{0DA71DCF-F605-435D-9B16-051A3B5D9A01}";
        let msi = program(Some(&format!("MsiExec.exe /I{code}")), None, true);
        assert_eq!(silent_command(code, &msi), Some(("msiexec.exe".into(), format!("/X{code} /qb /norestart"))));
        assert_eq!(build_command(code, &msi, false).unwrap(), ("msiexec.exe".into(), format!("/X{code}")));

        let inno = program(Some(r#""C:\App\unins000.exe""#), Some(r#""C:\App\unins000.exe" /SILENT"#), false);
        assert_eq!(silent_command("App_is1", &inno), Some((r"C:\App\unins000.exe".into(), "/SILENT".into())));
        assert_eq!(build_command("App_is1", &inno, false).unwrap(), (r"C:\App\unins000.exe".into(), String::new()));

        // An uninstaller that can't be told to be quiet opens as usual.
        let other = program(Some(r"C:\Missing\uninstall.exe --force"), None, false);
        assert_eq!(silent_command("Other", &other), None);
        assert_eq!(build_command("Other", &other, true).unwrap(), (r"C:\Missing\uninstall.exe".into(), "--force".into()));
    }

    #[test]
    fn spots_nsis_uninstallers() {
        let dir = std::env::temp_dir().join(format!("reclaim-nsis-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let nsis = dir.join("uninst.exe");
        let mut data = vec![0u8; 70_000];
        data.extend_from_slice(b"\xEF\xBE\xAD\xDENullsoftInst");
        std::fs::write(&nsis, &data).unwrap();
        let plain = dir.join("plain.exe");
        std::fs::write(&plain, vec![0u8; 1000]).unwrap();
        let renamed = dir.join("uninst.dat");
        std::fs::write(&renamed, &data).unwrap();
        assert!(is_nsis(&nsis));
        assert!(!is_nsis(&plain));
        assert!(!is_nsis(&renamed));
        assert!(!is_nsis(&dir.join("missing.exe")));

        let p = program(Some(&format!("\"{}\" _?=C:\\App", nsis.display())), None, false);
        assert_eq!(silent_command("App", &p), Some((nsis.display().to_string(), r"/S _?=C:\App".into())));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
