//! What Debloat needs to know before removing OneDrive: whether it's
//! installed, whether an account is signed in, and whether it's backing up
//! folders that would be left inside the OneDrive folder.

use std::path::{Path, PathBuf};

use serde::Serialize;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::paths::expand_env;

/// OneDrive registers its uninstaller under this name, per user or for the
/// whole PC.
const UNINSTALL_KEY: &str = "OneDriveSetup.exe";

/// The folders OneDrive can back up, by their registry name.
const FOLDERS: &[(&str, &str)] = &[
    ("Desktop", "Desktop"),
    ("Personal", "Documents"),
    ("My Pictures", "Pictures"),
    ("My Music", "Music"),
    ("My Video", "Videos"),
    ("{374DE290-123F-4565-9164-39C4925E467B}", "Downloads"),
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OneDriveStatus {
    /// The Apps page's ID for OneDrive, when it's installed.
    program_id: Option<String>,
    /// An account is signed in, so some files may be online only.
    signed_in: bool,
    /// Folders now inside a OneDrive folder, like "Desktop" and "Documents".
    backed_up: Vec<&'static str>,
}

/// Where each signed-in OneDrive account keeps its files.
fn onedrive_roots() -> Vec<PathBuf> {
    let Ok(accounts) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\OneDrive\Accounts") else { return Vec::new() };
    accounts
        .enum_keys()
        .flatten()
        .filter_map(|name| accounts.open_subkey(name).ok()?.get_value::<String, _>("UserFolder").ok())
        .filter(|folder| !folder.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

fn inside(path: &Path, root: &Path) -> bool {
    let (path, root) = (path.to_string_lossy().to_lowercase(), root.to_string_lossy().to_lowercase());
    let root = root.trim_end_matches('\\');
    path == root || path.starts_with(&format!("{root}\\"))
}

fn backed_up(roots: &[PathBuf], folder_path: impl Fn(&str) -> Option<String>) -> Vec<&'static str> {
    FOLDERS
        .iter()
        .filter(|(name, _)| folder_path(name).is_some_and(|p| roots.iter().any(|root| inside(Path::new(&expand_env(&p)), root))))
        .map(|&(_, label)| label)
        .collect()
}

#[tauri::command]
pub fn onedrive_status() -> OneDriveStatus {
    let program_id = ["HKCU", "HKLM64", "HKLM32"]
        .iter()
        .map(|tag| format!("{tag}|{UNINSTALL_KEY}"))
        .find(|id| crate::programs::open_entry(id).is_some());
    let shell_folders =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders").ok();
    let roots = onedrive_roots();
    let backed_up = backed_up(&roots, |name| shell_folders.as_ref()?.get_value::<String, _>(name).ok());
    OneDriveStatus { program_id, signed_in: !roots.is_empty(), backed_up }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_folders_inside_a_onedrive_folder() {
        let roots = [PathBuf::from(r"C:\Users\sam\OneDrive"), PathBuf::from(r"C:\Users\sam\OneDrive - Contoso\")];
        let paths = |name: &str| {
            Some(
                match name {
                    "Desktop" => r"C:\Users\sam\OneDrive\Desktop",
                    "Personal" => r"c:\users\sam\onedrive - contoso\Documents",
                    // A folder whose name only starts the same isn't inside it.
                    "My Pictures" => r"C:\Users\sam\OneDriveBackup\Pictures",
                    _ => r"C:\Users\sam\Downloads",
                }
                .to_string(),
            )
        };
        assert_eq!(backed_up(&roots, paths), ["Desktop", "Documents"]);
    }
}
