//! Tweaks that aren't a fixed set of registry values, and the hooks that
//! hand Windows a changed setting right away.

use std::ptr;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    ANIMATIONINFO, HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_GETANIMATION, SPI_GETCLIENTAREAANIMATION, SPI_GETCOMBOBOXANIMATION,
    SPI_GETDRAGFULLWINDOWS, SPI_GETDROPSHADOW, SPI_GETLISTBOXSMOOTHSCROLLING, SPI_GETMENUANIMATION, SPI_GETSELECTIONFADE,
    SPI_GETTOOLTIPANIMATION, SPI_SETANIMATION, SPI_SETCLIENTAREAANIMATION, SPI_SETCOMBOBOXANIMATION, SPI_SETDRAGFULLWINDOWS,
    SPI_SETDROPSHADOW, SPI_SETLISTBOXSMOOTHSCROLLING, SPI_SETMENUANIMATION, SPI_SETMOUSE, SPI_SETSELECTIONFADE, SPI_SETTOOLTIPANIMATION,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW,
    SystemParametersInfoW, WM_SETTINGCHANGE,
};
use windows::core::{BOOL, PCWSTR, w as wide};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

use super::catalog::{ADVANCED, MOUSE};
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

/// Tells open windows that a setting changed. `area` names which, like
/// "ImmersiveColorSet"; null means any.
fn announce(area: PCWSTR) {
    unsafe {
        let _ =
            SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.as_ptr() as isize), SMTO_ABORTIFHUNG, 1000, None);
    }
}

/// Tells open windows, the taskbar among them, that the color mode or
/// transparency changed, the way Settings does.
pub(super) fn broadcast_theme() {
    announce(wide!("ImmersiveColorSet"));
}

const SAVE: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(SPIF_UPDATEINIFILE.0 | SPIF_SENDCHANGE.0);

/// Where Windows keeps Performance Options' own definitions of its visual
/// effects, one key each.
#[cfg(test)]
const VISUAL_EFFECTS_LIST: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects";

/// How a SystemParametersInfo setting takes its new value.
#[derive(Clone, Copy)]
enum Arg {
    /// In the pointer argument itself.
    Pointer,
    /// In the number argument.
    Number,
    /// In an ANIMATIONINFO, the minimize and maximize animation.
    AnimationInfo,
}

#[derive(Clone, Copy)]
enum Store {
    /// Read with the first action and changed with the second, which saves
    /// it and applies it everywhere at once.
    Spi(SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_ACTION, Arg),
    /// A value in the user's settings, 1 for on, and on while it's missing.
    Value(&'static str, &'static str),
}

/// One of the checkboxes in Performance Options, in System's advanced
/// settings. `entry` is its key in Windows' list of them.
struct Effect {
    #[cfg_attr(not(test), expect(dead_code, reason = "only the tests check it against Windows' list"))]
    entry: &'static str,
    store: Store,
}

const fn pointer(entry: &'static str, get: SYSTEM_PARAMETERS_INFO_ACTION, set: SYSTEM_PARAMETERS_INFO_ACTION) -> Effect {
    Effect { entry, store: Store::Spi(get, set, Arg::Pointer) }
}

const fn value(entry: &'static str, path: &'static str, name: &'static str) -> Effect {
    Effect { entry, store: Store::Value(path, name) }
}

impl Effect {
    /// Whether the effect is on, or `None` when Windows won't say.
    fn read(&self) -> Option<bool> {
        match self.store {
            Store::Spi(get, _, Arg::AnimationInfo) => {
                let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
                unsafe { SystemParametersInfoW(get, info.cbSize, Some(ptr::from_mut(&mut info).cast()), Default::default()) }.ok()?;
                Some(info.iMinAnimate != 0)
            }
            Store::Spi(get, _, _) => {
                let mut on = BOOL(0);
                unsafe { SystemParametersInfoW(get, 0, Some(ptr::from_mut(&mut on).cast()), Default::default()) }.ok()?;
                Some(on.as_bool())
            }
            Store::Value(path, name) => {
                let value = RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).and_then(|k| k.get_value::<u32, _>(name));
                Some(value.map_or(true, |v| v != 0))
            }
        }
    }

    fn off(&self) -> bool {
        self.read() == Some(false)
    }

    fn set(&self, on: bool) -> anyhow::Result<()> {
        match self.store {
            Store::Spi(_, set, Arg::Pointer) => {
                unsafe { SystemParametersInfoW(set, 0, Some(usize::from(on) as *mut core::ffi::c_void), SAVE) }?
            }
            Store::Spi(_, set, Arg::Number) => unsafe { SystemParametersInfoW(set, u32::from(on), None, SAVE) }?,
            Store::Spi(_, set, Arg::AnimationInfo) => {
                let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: i32::from(on) };
                unsafe { SystemParametersInfoW(set, info.cbSize, Some(ptr::from_mut(&mut info).cast()), SAVE) }?;
            }
            Store::Value(path, name) => RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?.0.set_value(name, &u32::from(on))?,
        }
        Ok(())
    }
}

/// Which of `effects` are off.
fn parts_off(effects: &[Effect]) -> Vec<bool> {
    effects.iter().map(Effect::off).collect()
}

/// Turns `effects` off, or back on, which is Windows' default for each.
/// Performance Options then shows "Custom", so it lists each one as it is
/// instead of Windows' own choice, which pressing OK there would put back.
fn set_effects_off(effects: &[Effect], off: bool) -> anyhow::Result<()> {
    for effect in effects {
        effect.set(!off)?;
    }
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects")?
        .0
        .set_value("VisualFXSetting", &3u32)?;
    // For the ones saved as values. The taskbar's are taskbar settings.
    announce(PCWSTR::null());
    announce(wide!("TraySettings"));
    Ok(())
}

/// Performance Options' animations: windows and the rest of the screen,
/// menus, lists, tooltips, minimizing and maximizing, and the taskbar.
const ANIMATION_EFFECTS: [Effect; 8] = [
    pointer("ControlAnimations", SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION),
    pointer("MenuAnimation", SPI_GETMENUANIMATION, SPI_SETMENUANIMATION),
    pointer("ComboBoxAnimation", SPI_GETCOMBOBOXANIMATION, SPI_SETCOMBOBOXANIMATION),
    pointer("ListBoxSmoothScrolling", SPI_GETLISTBOXSMOOTHSCROLLING, SPI_SETLISTBOXSMOOTHSCROLLING),
    pointer("SelectionFade", SPI_GETSELECTIONFADE, SPI_SETSELECTIONFADE),
    pointer("TooltipAnimation", SPI_GETTOOLTIPANIMATION, SPI_SETTOOLTIPANIMATION),
    Effect { entry: "AnimateMinMax", store: Store::Spi(SPI_GETANIMATION, SPI_SETANIMATION, Arg::AnimationInfo) },
    value("TaskbarAnimations", ADVANCED, "TaskbarAnimations"),
];

pub(super) static ANIMATIONS: Custom =
    Custom { parts: || parts_off(&ANIMATION_EFFECTS), set: |off| set_effects_off(&ANIMATION_EFFECTS, off), present: || true };

/// The rest of Performance Options that's worth turning off. Text smoothing
/// stays, since text looks jagged without it, and so do thumbnails. The
/// pointer's shadow and saved taskbar previews are already off by default.
const OTHER_EFFECTS: [Effect; 5] = [
    pointer("DropShadow", SPI_GETDROPSHADOW, SPI_SETDROPSHADOW),
    Effect { entry: "DragFullWindows", store: Store::Spi(SPI_GETDRAGFULLWINDOWS, SPI_SETDRAGFULLWINDOWS, Arg::Number) },
    value("ListviewAlphaSelect", ADVANCED, "ListviewAlphaSelect"),
    value("ListviewShadow", ADVANCED, "ListviewShadow"),
    value("DWMAeroPeekEnabled", r"Software\Microsoft\Windows\DWM", "EnableAeroPeek"),
];

pub(super) static VISUAL_EFFECTS: Custom =
    Custom { parts: || parts_off(&OTHER_EFFECTS), set: |off| set_effects_off(&OTHER_EFFECTS, off), present: || true };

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

/// Which OneDrive folders are hidden, one for each account.
fn onedrive_hidden() -> Vec<bool> {
    onedrive_folders().iter().map(|k| k.get_value::<u32, _>(PINNED).is_ok_and(|v| v == 0)).collect()
}

/// OneDrive's own setting: it puts the folder back with the value at 1.
fn set_onedrive_hidden(hidden: bool) -> anyhow::Result<()> {
    for key in onedrive_folders() {
        key.set_value(PINNED, &u32::from(!hidden))?;
    }
    Ok(())
}

pub(super) static ONEDRIVE_IN_EXPLORER: Custom =
    Custom { parts: onedrive_hidden, set: set_onedrive_hidden, present: || !onedrive_folders().is_empty() };

#[cfg(test)]
mod tests {
    use winreg::enums::HKEY_LOCAL_MACHINE;

    use super::*;

    fn all_effects() -> impl Iterator<Item = &'static Effect> {
        ANIMATION_EFFECTS.iter().chain(&OTHER_EFFECTS)
    }

    // Only reads: changing them would flicker the desktop of whoever runs the tests.
    #[test]
    fn reads_every_effect() {
        for effect in all_effects() {
            assert!(effect.read().is_some(), "{}", effect.entry);
        }
    }

    /// Checks each effect against Windows' own definition of the checkbox,
    /// which is what Performance Options reads and changes.
    #[test]
    fn effects_match_performance_options() {
        let list = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(VISUAL_EFFECTS_LIST).unwrap();
        for effect in all_effects() {
            let entry = list.open_subkey(effect.entry).unwrap_or_else(|_| panic!("no {}", effect.entry));
            let number = |name: &str| entry.get_value::<u32, _>(name).unwrap_or_else(|_| panic!("{} has no {name}", effect.entry));
            match effect.store {
                Store::Spi(get, set, _) => {
                    assert_eq!(number("SPIActionGet"), get.0, "{}", effect.entry);
                    assert_eq!(number("SPIActionSet"), set.0, "{}", effect.entry);
                }
                Store::Value(path, name) => {
                    assert!(entry.get_value::<String, _>("RegPath").unwrap().eq_ignore_ascii_case(path), "{}", effect.entry);
                    assert_eq!(entry.get_value::<String, _>("ValueName").unwrap(), name, "{}", effect.entry);
                }
            }
            assert_eq!((number("CheckedValue"), number("UncheckedValue")), (1, 0), "{}", effect.entry);
            // Turning a switch off puts each one back on.
            assert_eq!(number("DefaultValue"), 1, "{} isn't on by default", effect.entry);
        }
    }

    #[test]
    fn only_counts_folders_with_onedrive_icons() {
        for key in onedrive_folders() {
            assert!(key.get_value::<u32, _>(PINNED).is_ok());
        }
    }
}
