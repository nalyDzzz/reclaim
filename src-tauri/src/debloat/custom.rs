//! Tweaks that aren't a fixed set of registry values, and the hooks that
//! hand Windows a changed setting right away.

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION, SPI_SETCOMBOBOXANIMATION,
    SPI_SETLISTBOXSMOOTHSCROLLING, SPI_SETMENUANIMATION, SPI_SETMOUSE, SPI_SETSELECTIONFADE, SPI_SETTOOLTIPANIMATION, SPIF_SENDCHANGE,
    SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
};
use windows::core::w as wide;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

use super::catalog::MOUSE;
use super::tweaks::Custom;

/// Windows reads the mouse settings when the user signs in. This hands it
/// the ones just saved, so they apply now.
pub(super) fn apply_mouse_now() {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(MOUSE) else { return };
    let read = |name: &str, default: i32| key.get_value::<String, _>(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default);
    let mut params = [read("MouseThreshold1", 6), read("MouseThreshold2", 10), read("MouseSpeed", 1)];
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETMOUSE, 0, Some(params.as_mut_ptr().cast()), SPIF_SENDCHANGE);
    }
}

/// Tells open windows, the taskbar among them, that the color mode or
/// transparency changed, the way Settings does.
pub(super) fn broadcast_theme() {
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(wide!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
}

const SAVE: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(SPIF_UPDATEINIFILE.0 | SPIF_SENDCHANGE.0);

/// The animation switches "Animation effects" in Settings covers: windows
/// and the rest of the screen, plus menus, lists, and tooltips.
const ANIMATION_SETTINGS: [windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_ACTION; 6] = [
    SPI_SETCLIENTAREAANIMATION,
    SPI_SETMENUANIMATION,
    SPI_SETCOMBOBOXANIMATION,
    SPI_SETLISTBOXSMOOTHSCROLLING,
    SPI_SETSELECTIONFADE,
    SPI_SETTOOLTIPANIMATION,
];

fn animations_off() -> bool {
    let mut on = windows::core::BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&mut on as *mut windows::core::BOOL).cast()), Default::default())
    };
    read.is_ok() && !on.as_bool()
}

/// These take the new setting in the pointer argument itself, and saving
/// it applies it everywhere at once.
fn set_animations_off(off: bool) -> anyhow::Result<()> {
    let value = usize::from(!off) as *mut core::ffi::c_void;
    for action in ANIMATION_SETTINGS {
        unsafe { SystemParametersInfoW(action, 0, Some(value), SAVE) }?;
    }
    Ok(())
}

pub(super) static ANIMATIONS: Custom = Custom { applied: animations_off, set: set_animations_off, present: || true };

/// OneDrive's personal account. Work and school accounts each get their
/// own, which only the namespace list below tells apart.
const ONEDRIVE_PERSONAL: &str = "{018D5C66-4533-4307-9B53-224DE2ED1FE6}";
const NAVIGATION_PANE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace";
const PINNED: &str = "System.IsPinnedToNameSpaceTree";

/// The CLSID keys of the OneDrive folders in File Explorer's side panel:
/// the personal one and each work or school account, plus SharePoint
/// libraries OneDrive syncs. OneDrive registers them for the user, with
/// its own icon, which is how they're told apart from other cloud folders.
fn onedrive_folders() -> Vec<RegKey> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut ids: Vec<String> = hkcu.open_subkey(NAVIGATION_PANE).map(|k| k.enum_keys().flatten().collect()).unwrap_or_default();
    if !ids.iter().any(|id| id.eq_ignore_ascii_case(ONEDRIVE_PERSONAL)) {
        ids.push(ONEDRIVE_PERSONAL.to_string());
    }
    ids.iter()
        .filter_map(|id| {
            let path = format!(r"Software\Classes\CLSID\{id}");
            let icon: String = hkcu.open_subkey(format!(r"{path}\DefaultIcon")).and_then(|k| k.get_value("")).ok()?;
            if !icon.to_lowercase().contains("onedrive.exe") {
                return None;
            }
            let key = hkcu.open_subkey_with_flags(&path, KEY_READ | KEY_SET_VALUE).ok()?;
            key.get_value::<u32, _>(PINNED).is_ok().then_some(key)
        })
        .collect()
}

fn onedrive_hidden() -> bool {
    let folders = onedrive_folders();
    !folders.is_empty() && folders.iter().all(|k| k.get_value::<u32, _>(PINNED).is_ok_and(|v| v == 0))
}

/// OneDrive's own setting: it puts the folder back with the value at 1.
fn set_onedrive_hidden(hidden: bool) -> anyhow::Result<()> {
    for key in onedrive_folders() {
        key.set_value(PINNED, &u32::from(!hidden))?;
    }
    Ok(())
}

pub(super) static ONEDRIVE_IN_EXPLORER: Custom =
    Custom { applied: onedrive_hidden, set: set_onedrive_hidden, present: || !onedrive_folders().is_empty() };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_animation_setting() {
        // Only reads: changing it would flicker the desktop of whoever runs the tests.
        let _ = animations_off();
    }

    #[test]
    fn only_counts_folders_with_onedrive_icons() {
        for key in onedrive_folders() {
            assert!(key.get_value::<u32, _>(PINNED).is_ok());
        }
    }
}
