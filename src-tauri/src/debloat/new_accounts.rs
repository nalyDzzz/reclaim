//! Debloat's settings for accounts made later. Windows starts each new
//! account from a copy of the Default profile, so Reclaim writes the
//! per-user tweaks into that profile's settings file.

use std::path::PathBuf;

use anyhow::Context;
use serde::Serialize;
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use super::tweaks::{self, Hive, Tweak};
use crate::error::CmdResult;
use crate::paths::expand_env;
use crate::system::is_elevated;

/// Whether a tweak is nothing but values in the user's own settings file,
/// which is what the Default profile holds. File types and Explorer's
/// folders (`Software\Classes`) live in a different file, and custom tweaks
/// aren't plain values.
fn copyable(tweak: &Tweak) -> bool {
    let in_classes = |path: &str| path.to_ascii_lowercase().starts_with(r"software\classes");
    tweak.custom.is_none()
        && !tweak.writes.is_empty()
        && tweak.writes.iter().all(|w| {
            w.hive == Hive::User && !in_classes(w.path) && !matches!(w.revert, tweaks::Revert::DeleteKey(path) if in_classes(path))
        })
}

/// The Default profile's settings file, usually `C:\Users\Default\NTUSER.DAT`.
fn default_profile_hive() -> anyhow::Result<PathBuf> {
    let list = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", KEY_READ | KEY_WOW64_64KEY)
        .context("Couldn't find where Windows keeps new accounts' settings")?;
    let folder: String = list.get_value("Default").context("Couldn't find where Windows keeps new accounts' settings")?;
    Ok(PathBuf::from(expand_env(&folder)).join("NTUSER.DAT"))
}

/// Loads a settings file privately, without it showing up in the registry.
/// It's saved and closed when the key is dropped.
fn load(file: &std::path::Path) -> anyhow::Result<LoadedHive> {
    match RegKey::load_app_key(file, true) {
        Ok(key) => Ok(LoadedHive(key)),
        Err(e) if e.raw_os_error() == Some(32) => {
            anyhow::bail!("Another program has new accounts' settings open. Close it and try again.")
        }
        Err(e) => Err(e).context("Couldn't open new accounts' settings"),
    }
}

/// A loaded settings file, flushed to disk before it's closed.
struct LoadedHive(RegKey);

impl Drop for LoadedHive {
    fn drop(&mut self) {
        use windows::Win32::System::Registry::{HKEY, RegFlushKey};
        unsafe {
            let _ = RegFlushKey(HKEY(self.0.raw_handle() as _));
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAccountTweak {
    id: &'static str,
    name: &'static str,
    /// On for the signed-in account.
    mine: bool,
    /// On for accounts made from now on.
    for_new: bool,
}

fn states(hive: &RegKey) -> Vec<NewAccountTweak> {
    tweaks::available()
        .filter(|t| copyable(t))
        .map(|t| NewAccountTweak {
            id: t.id,
            name: t.name,
            mine: tweaks::is_tweak_applied(t),
            for_new: tweaks::deciding(t).all(|w| tweaks::is_applied_in(hive, w)),
        })
        .filter(|t| t.mine || t.for_new)
        .collect()
}

fn change(hive: &RegKey, ids: &[String], enabled: bool) -> anyhow::Result<()> {
    for tweak in tweaks::available().filter(|t| copyable(t) && ids.iter().any(|id| id == t.id)) {
        for write in tweak.writes {
            if enabled { tweaks::apply_in(hive, write) } else { tweaks::revert_in(hive, write) }
                .with_context(|| format!("Couldn't change \"{}\" for new accounts", tweak.name))?;
        }
    }
    Ok(())
}

fn ensure_admin() -> anyhow::Result<()> {
    crate::error::ensure!(is_elevated(), "Needs administrator rights. Restart Reclaim as administrator to change this.");
    Ok(())
}

/// The per-user settings that are on for this account or for new ones.
#[tauri::command]
pub async fn new_account_tweaks() -> CmdResult<Vec<NewAccountTweak>> {
    ensure_admin()?;
    let list = tauri::async_runtime::spawn_blocking(|| -> anyhow::Result<_> {
        let hive = load(&default_profile_hive()?)?;
        Ok(states(&hive.0))
    })
    .await??;
    Ok(list)
}

/// Turns settings on or off for accounts made from now on. Off puts back
/// the Windows default. Existing accounts don't change.
#[tauri::command]
pub async fn set_new_account_tweaks(ids: Vec<String>, enabled: bool) -> CmdResult<()> {
    ensure_admin()?;
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let hive = load(&default_profile_hive()?)?;
        change(&hive.0, &ids, enabled)
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debloat::catalog::TWEAKS;

    fn find(id: &str) -> &'static Tweak {
        TWEAKS.iter().find(|t| t.id == id).unwrap()
    }

    #[test]
    fn copies_only_plain_per_user_values() {
        assert!(copyable(find("tips")) && copyable(find("accessibility-shortcuts")) && copyable(find("bing-search")));
        // Machine-wide, in Software\Classes, or not registry values.
        for id in ["telemetry", "classic-context-menu", "hide-gallery", "game-bar", "animations", "onedrive-hide"] {
            assert!(!copyable(find(id)), "{id}");
        }
    }

    #[test]
    fn writes_settings_into_a_settings_file_and_undoes_them() {
        let dir = std::env::temp_dir().join(format!("reclaim-new-accounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("NTUSER.DAT");
        let ids = ["tips".to_string(), "accessibility-shortcuts".to_string(), "telemetry".to_string()];

        // A file that doesn't exist yet starts out empty.
        {
            let hive = load(&file).unwrap();
            change(&hive.0, &ids, true).unwrap();
        }
        {
            let hive = load(&file).unwrap();
            assert!(find("tips").writes.iter().all(|w| tweaks::is_applied_in(&hive.0, w)));
            let sticky = hive.0.open_subkey(r"Control Panel\Accessibility\StickyKeys").unwrap();
            assert_eq!(sticky.get_value::<String, _>("Flags").unwrap(), "506");
            // Machine-wide tweaks never land in a user's file.
            assert!(hive.0.open_subkey(r"SOFTWARE\Policies\Microsoft\Windows\DataCollection").is_err());
            change(&hive.0, &ids, false).unwrap();
            assert!(!find("tips").writes.iter().any(|w| tweaks::is_applied_in(&hive.0, w)));
        }
        // The file is closed again, so it can be loaded once more.
        drop(load(&file).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
