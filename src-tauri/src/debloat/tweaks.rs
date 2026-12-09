//! Reversible tweaks for privacy and Windows annoyances. Each one records
//! how to apply it and how to put the Windows default back. The list itself
//! is in `catalog`.

use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;

use anyhow::Context;
use serde::Serialize;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_ALL_ACCESS, KEY_READ, KEY_WOW64_64KEY, REG_EXPAND_SZ};
use winreg::{RegKey, RegValue};

use super::catalog::TWEAKS;
use crate::error::CmdResult;
use crate::remembered::{self, Remembered};
use crate::system::{is_elevated, os_build};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Hive {
    User,
    Machine,
    /// Other accounts' settings, like the Network Service account's.
    Users,
}

impl Hive {
    pub(super) fn key(self) -> RegKey {
        RegKey::predef(match self {
            Hive::User => HKEY_CURRENT_USER,
            Hive::Machine => HKEY_LOCAL_MACHINE,
            Hive::Users => HKEY_USERS,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum Value {
    Dword(u32),
    Str(&'static str),
    /// A string Windows expands, like `%SystemRoot%\System32\…`.
    ExpandStr(&'static str),
    /// Flag bits saved as a decimal string, where the tweak clears the `off`
    /// bits and leaves the rest as they are. `default` is what Windows
    /// assumes when the value is missing.
    Flags {
        off: u32,
        default: u32,
    },
    /// The tweak deletes the value.
    Missing,
    /// The tweak deletes the key at the write's path.
    NoKey,
}

/// What restoring the Windows default means for one registry write.
#[derive(Clone, Copy)]
pub(super) enum Revert {
    Set(Value),
    DeleteValue,
    DeleteKey(&'static str),
    /// Sets a `Flags` value's bits again.
    RestoreFlags,
    /// Leaves it as the tweak left it, for a write that only matters
    /// together with the others.
    Keep,
}

pub(super) struct Write {
    pub hive: Hive,
    pub path: &'static str,
    pub name: &'static str,
    pub value: Value,
    pub revert: Revert,
    /// Tidies up along with the rest, but the setting works without it, so
    /// it doesn't decide whether the switch is on.
    pub optional: bool,
    /// A missing value counts as in place, because Windows' default already
    /// is this. Turning the switch off has to set the other value, then.
    pub or_missing: bool,
}

pub(super) const fn w(hive: Hive, path: &'static str, name: &'static str, value: Value, revert: Revert) -> Write {
    Write { hive, path, name, value, revert, optional: false, or_missing: false }
}

impl Write {
    pub(super) const fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    pub(super) const fn or_missing(mut self) -> Self {
        self.or_missing = true;
        self
    }
}

/// A setting that isn't a fixed set of registry values.
pub(super) struct Custom {
    /// Whether each part of it is in place. It's on when all of them are,
    /// and partly on when some are.
    pub parts: fn() -> Vec<bool>,
    pub set: fn(bool) -> anyhow::Result<()>,
    /// Whether this PC has the thing the tweak changes.
    pub present: fn() -> bool,
}

pub(super) struct Tweak {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: &'static str,
    pub restart_explorer: bool,
    /// Windows only reads it when the user signs in.
    pub sign_out: bool,
    /// The first Windows build that has the setting.
    pub min_build: u32,
    /// The first build that doesn't have it anymore.
    pub end_build: u32,
    pub writes: &'static [Write],
    /// Windows' own settings that do part of what the tweak does, so the
    /// switch shows as partly on when one is set. Reclaim only reads them.
    pub partly_by: &'static [Write],
    /// A key that has to exist for the tweak to make sense, like a service's.
    pub needs_key: Option<(Hive, &'static str)>,
    pub custom: Option<&'static Custom>,
    /// Runs after a change, to hand Windows the new setting right away.
    pub after: Option<fn()>,
    /// Watched for Windows undoing it, outside the watched categories.
    pub watch: bool,
}

pub(super) const fn tweak(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    category: &'static str,
    writes: &'static [Write],
) -> Tweak {
    Tweak {
        id,
        name,
        description,
        category,
        restart_explorer: false,
        sign_out: false,
        min_build: 0,
        end_build: u32::MAX,
        writes,
        partly_by: &[],
        needs_key: None,
        custom: None,
        after: None,
        watch: false,
    }
}

pub(super) const fn custom(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    category: &'static str,
    custom: &'static Custom,
) -> Tweak {
    let mut t = tweak(id, name, description, category, &[]);
    t.custom = Some(custom);
    t
}

impl Tweak {
    pub(super) const fn explorer(mut self) -> Self {
        self.restart_explorer = true;
        self
    }

    pub(super) const fn sign_out(mut self) -> Self {
        self.sign_out = true;
        self
    }

    pub(super) const fn since(mut self, build: u32) -> Self {
        self.min_build = build;
        self
    }

    /// Only builds before `build` have the setting.
    pub(super) const fn before(mut self, build: u32) -> Self {
        self.end_build = build;
        self
    }

    pub(super) const fn partly_by(mut self, settings: &'static [Write]) -> Self {
        self.partly_by = settings;
        self
    }

    pub(super) const fn needs(mut self, hive: Hive, path: &'static str) -> Self {
        self.needs_key = Some((hive, path));
        self
    }

    pub(super) const fn after(mut self, hook: fn()) -> Self {
        self.after = Some(hook);
        self
    }

    pub(super) const fn watch(mut self) -> Self {
        self.watch = true;
        self
    }
}

/// Whether Reclaim watches a tweak for Windows undoing it: the ads,
/// suggestions, tracking, AI, and policies that feature updates turn back
/// on. Taskbar layout, File Explorer views, and mouse and keyboard settings
/// are left out, since people change those in Windows' own settings too,
/// and that isn't Windows undoing anything.
fn watched(tweak: &Tweak) -> bool {
    tweak.watch || matches!(tweak.category, "privacy" | "start" | "ai" | "edge" | "updates")
}

fn supported(tweak: &Tweak, build: u32) -> bool {
    build == 0 || (tweak.min_build..tweak.end_build).contains(&build)
}

fn present(tweak: &Tweak) -> bool {
    let key_there = tweak.needs_key.is_none_or(|(hive, path)| hive.key().open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).is_ok());
    key_there && tweak.custom.is_none_or(|c| (c.present)())
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TweakState {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    category: &'static str,
    applied: bool,
    /// Off, but some of it is already in place, maybe from Windows' own
    /// settings. Turning it on finishes the job.
    partly: bool,
    requires_admin: bool,
    blocked: bool,
    restart_explorer: bool,
    sign_out: bool,
}

fn open(base: &RegKey, path: &str) -> std::io::Result<RegKey> {
    base.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
}

fn not_found(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::NotFound
}

fn read_flags(key: Option<&RegKey>, name: &str, default: u32) -> u32 {
    key.and_then(|k| k.get_value::<String, _>(name).ok()).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// Whether `write` is in place under `base`, the hive it belongs in or a
/// loaded copy of one.
pub(super) fn is_applied_in(base: &RegKey, write: &Write) -> bool {
    let key = open(base, write.path);
    let missing = match &key {
        Ok(k) => k.get_raw_value(write.name).is_err_and(|e| not_found(&e)),
        Err(e) => not_found(e),
    };
    if write.or_missing && missing {
        return true;
    }
    match write.value {
        Value::Dword(v) => key.is_ok_and(|k| k.get_value::<u32, _>(write.name).is_ok_and(|cur| cur == v)),
        Value::Str(v) | Value::ExpandStr(v) => key.is_ok_and(|k| k.get_value::<String, _>(write.name).is_ok_and(|cur| cur == v)),
        Value::Flags { off, default } => read_flags(key.as_ref().ok(), write.name, default) & off == 0,
        Value::Missing => missing,
        Value::NoKey => key.is_err_and(|e| not_found(&e)),
    }
}

fn is_applied(write: &Write) -> bool {
    is_applied_in(&write.hive.key(), write)
}

fn expand_sz(text: &str) -> RegValue<'static> {
    let bytes = std::ffi::OsStr::new(text).encode_wide().chain(Some(0)).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    RegValue { bytes: bytes.into(), vtype: REG_EXPAND_SZ }
}

fn delete_value(base: &RegKey, path: &str, name: &str) -> std::io::Result<()> {
    match base.open_subkey_with_flags(path, KEY_ALL_ACCESS | KEY_WOW64_64KEY).and_then(|k| k.delete_value(name)) {
        Err(e) if !not_found(&e) => Err(e),
        _ => Ok(()),
    }
}

fn delete_key(base: &RegKey, path: &str) -> std::io::Result<()> {
    match base.delete_subkey_all(path) {
        Err(e) if !not_found(&e) => Err(e),
        _ => Ok(()),
    }
}

fn create(base: &RegKey, path: &str) -> std::io::Result<RegKey> {
    Ok(base.create_subkey_with_flags(path, KEY_ALL_ACCESS | KEY_WOW64_64KEY)?.0)
}

fn set(base: &RegKey, write: &Write, value: Value) -> std::io::Result<()> {
    match value {
        Value::Dword(v) => create(base, write.path)?.set_value(write.name, &v),
        Value::Str(v) => create(base, write.path)?.set_value(write.name, &v.to_string()),
        Value::ExpandStr(v) => create(base, write.path)?.set_raw_value(write.name, &expand_sz(v)),
        Value::Flags { off, default } => {
            let key = create(base, write.path)?;
            key.set_value(write.name, &(read_flags(Some(&key), write.name, default) & !off).to_string())
        }
        Value::Missing => delete_value(base, write.path, write.name),
        Value::NoKey => delete_key(base, write.path),
    }
}

pub(super) fn apply_in(base: &RegKey, write: &Write) -> anyhow::Result<()> {
    set(base, write, write.value)?;
    Ok(())
}

pub(super) fn revert_in(base: &RegKey, write: &Write) -> anyhow::Result<()> {
    match write.revert {
        Revert::Set(value) => set(base, write, value)?,
        Revert::DeleteValue => delete_value(base, write.path, write.name)?,
        Revert::DeleteKey(path) => delete_key(base, path)?,
        Revert::RestoreFlags => {
            if let Value::Flags { off, default } = write.value {
                let key = create(base, write.path)?;
                key.set_value(write.name, &(read_flags(Some(&key), write.name, default) | off).to_string())?;
            }
        }
        Revert::Keep => {}
    }
    Ok(())
}

/// The writes that decide whether a tweak is on.
pub(super) fn deciding(tweak: &Tweak) -> impl Iterator<Item = &Write> {
    tweak.writes.iter().filter(|w| !w.optional)
}

pub(super) fn is_tweak_applied(tweak: &Tweak) -> bool {
    match tweak.custom {
        Some(c) => {
            let parts = (c.parts)();
            !parts.is_empty() && parts.iter().all(|&p| p)
        }
        None => deciding(tweak).all(is_applied),
    }
}

/// Whether some of an off tweak is in place: some of its own values, or one
/// of Windows' own settings that does part of it. Values the tweak keeps
/// when it's undone don't count, since Windows usually has them anyway.
fn is_partly_applied(tweak: &Tweak) -> bool {
    match tweak.custom {
        Some(c) => (c.parts)().contains(&true),
        None => deciding(tweak).filter(|w| !matches!(w.revert, Revert::Keep)).any(is_applied) || tweak.partly_by.iter().any(is_applied),
    }
}

fn requires_admin(tweak: &Tweak) -> bool {
    tweak.writes.iter().any(|w| w.hive != Hive::User)
}

fn state(tweak: &Tweak, elevated: bool) -> TweakState {
    let requires_admin = requires_admin(tweak);
    let applied = is_tweak_applied(tweak);
    TweakState {
        id: tweak.id,
        name: tweak.name,
        description: tweak.description,
        category: tweak.category,
        applied,
        partly: !applied && is_partly_applied(tweak),
        requires_admin,
        blocked: requires_admin && !elevated,
        restart_explorer: tweak.restart_explorer,
        sign_out: tweak.sign_out,
    }
}

/// The tweaks this PC has: the right version of Windows, and whatever else
/// each one needs.
pub(super) fn available() -> impl Iterator<Item = &'static Tweak> {
    let build = os_build();
    TWEAKS.iter().filter(move |t| supported(t, build) && present(t))
}

#[tauri::command]
pub async fn list_tweaks() -> CmdResult<Vec<TweakState>> {
    let list = tauri::async_runtime::spawn_blocking(|| {
        let elevated = is_elevated();
        available().map(|t| state(t, elevated)).collect()
    })
    .await?;
    Ok(list)
}

/// Whether `id` names a tweak this PC has. Checks only that tweak, since
/// some take a few registry reads to tell.
pub fn exists(id: &str) -> bool {
    TWEAKS.iter().find(|t| t.id == id).is_some_and(|t| supported(t, os_build()) && present(t))
}

/// Every tweak's ID, whichever PC has it.
#[cfg(test)]
pub fn known_ids() -> Vec<&'static str> {
    TWEAKS.iter().map(|t| t.id).collect()
}

/// The IDs of the tweaks that are on.
pub fn applied_ids() -> Vec<&'static str> {
    available().filter(|t| is_tweak_applied(t)).map(|t| t.id).collect()
}

fn was_denied(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

pub fn change(id: &str, enabled: bool) -> anyhow::Result<()> {
    let tweak = TWEAKS.iter().find(|t| t.id == id).context("Unknown tweak")?;
    crate::error::ensure!(supported(tweak, os_build()), "This setting isn't in your version of Windows.");
    crate::error::ensure!(present(tweak), "This setting doesn't apply to this PC.");
    let result = match tweak.custom {
        Some(c) => (c.set)(enabled),
        None => tweak.writes.iter().try_for_each(|w| if enabled { apply_in(&w.hive.key(), w) } else { revert_in(&w.hive.key(), w) }),
    };
    result.map_err(|e| if was_denied(&e) { crate::system::refusal() } else { e })?;
    // A policy or Windows' own protection can quietly put a value back.
    crate::error::ensure!(!enabled || is_tweak_applied(tweak), "Windows didn't keep this change. A policy on this PC may be setting it.");
    if let Some(after) = tweak.after {
        after();
    }
    let _ = remembered::update(|r| {
        if enabled && watched(tweak) {
            r.tweaks.insert(tweak.id.to_string());
        } else {
            r.tweaks.remove(tweak.id);
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn set_tweak(id: String, enabled: bool) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || change(&id, enabled)).await??;
    Ok(())
}

/// Adds the watched tweaks that are already on, the first time Reclaim
/// keeps a record, so changes made with an older version count too.
pub fn seed(record: &mut Remembered) {
    if record.seeded {
        return;
    }
    record.seeded = true;
    for tweak in available().filter(|t| watched(t) && is_tweak_applied(t)) {
        record.tweaks.insert(tweak.id.to_string());
    }
}

/// Tweaks the user turned on that are off again.
pub fn drifted(record: &Remembered) -> Vec<TweakState> {
    let elevated = is_elevated();
    available().filter(|t| record.tweaks.contains(t.id) && watched(t) && !is_tweak_applied(t)).map(|t| state(t, elevated)).collect()
}

/// Restarts File Explorer so Explorer and taskbar tweaks take effect.
#[tauri::command]
pub async fn restart_explorer() -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(|| -> anyhow::Result<()> {
        if is_elevated() {
            return crate::programs::leftovers::restart_shell();
        }
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("taskkill.exe").args(["/f", "/im", "explorer.exe"]).creation_flags(CREATE_NO_WINDOW).status()?;
        std::thread::sleep(std::time::Duration::from_millis(600));
        Command::new("explorer.exe").spawn()?;
        Ok(())
    })
    .await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(id: &str) -> &'static Tweak {
        TWEAKS.iter().find(|t| t.id == id).unwrap_or_else(|| panic!("no tweak {id}"))
    }

    fn test_key(label: &str) -> String {
        format!(r"Software\Reclaim test {label} {}", std::process::id())
    }

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    #[test]
    fn watches_what_windows_turns_back_on() {
        for id in ["tips", "telemetry", "classic-context-menu", "copilot", "edge-ads", "onedrive-ads", "driver-updates"] {
            assert!(watched(find(id)), "{id}");
        }
        for id in ["hidden-files", "taskbar-left", "mouse-acceleration", "dark-mode", "snap-layouts"] {
            assert!(!watched(find(id)), "{id}");
        }
    }

    #[test]
    fn categories_are_ones_the_ui_shows() {
        // The groups in WindowsSettings.tsx.
        const CATEGORIES: &[&str] = &[
            "privacy",
            "start",
            "ai",
            "edge",
            "onedrive",
            "updates",
            "taskbar",
            "explorer",
            "multitasking",
            "appearance",
            "gaming",
            "system",
        ];
        for t in TWEAKS {
            assert!(CATEGORIES.contains(&t.category), "{}", t.id);
        }
    }

    #[test]
    fn tweak_ids_are_unique() {
        let mut ids: Vec<_> = TWEAKS.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TWEAKS.len());
    }

    #[test]
    fn every_tweak_changes_something() {
        for t in TWEAKS {
            assert_eq!(t.custom.is_some(), t.writes.is_empty(), "{} needs either writes or a custom setter", t.id);
        }
    }

    /// Two tweaks writing the same value would undo each other's revert.
    /// The search box's modes are the one deliberate exception: both are
    /// choices for the same setting.
    #[test]
    fn tweaks_do_not_share_values() {
        let mut seen = std::collections::HashMap::new();
        for t in TWEAKS {
            for w in t.writes {
                let key = (w.hive, w.path.to_lowercase(), w.name.to_lowercase());
                if let Some(other) = seen.insert(key, t.id) {
                    let pair = [other, t.id];
                    assert!(
                        pair.contains(&"taskbar-search") && pair.contains(&"taskbar-search-icon"),
                        "{other} and {} share {}",
                        t.id,
                        w.name
                    );
                }
            }
        }
    }

    #[test]
    fn flag_tweaks_clear_and_restore_only_their_bit() {
        let key_path = test_key("flags");
        let write = w(Hive::User, leak(key_path.clone()), "Flags", Value::Flags { off: 0x4, default: 510 }, Revert::RestoreFlags);
        // Missing means the default, which has the bit set.
        assert!(!is_applied(&write));
        apply_in(&write.hive.key(), &write).unwrap();
        assert!(is_applied(&write));
        let saved = |w: &Write| open(&w.hive.key(), w.path).unwrap().get_value::<String, _>("Flags").unwrap();
        assert_eq!(saved(&write), "506");
        // Someone who turned other options off keeps them that way.
        create(&write.hive.key(), write.path).unwrap().set_value("Flags", &"2".to_string()).unwrap();
        assert!(is_applied(&write));
        revert_in(&write.hive.key(), &write).unwrap();
        assert_eq!(saved(&write), "6");
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&key_path);
    }

    #[test]
    fn missing_and_absent_key_writes_delete_and_restore() {
        let root = test_key("absent");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let base = hkcu.create_subkey(&root).unwrap().0;
        base.set_value("Gone", &1u32).unwrap();
        let child = leak(format!(r"{root}\Child"));

        let value = w(Hive::User, leak(root.clone()), "Gone", Value::Missing, Revert::Set(Value::Dword(1)));
        assert!(!is_applied(&value));
        apply_in(&hkcu, &value).unwrap();
        assert!(is_applied(&value));
        revert_in(&hkcu, &value).unwrap();
        assert_eq!(base.get_value::<u32, _>("Gone").unwrap(), 1);

        hkcu.create_subkey(child).unwrap();
        let key = w(Hive::User, child, "", Value::NoKey, Revert::Set(Value::Str("Removable Drives")));
        assert!(!is_applied(&key));
        apply_in(&hkcu, &key).unwrap();
        assert!(is_applied(&key));
        // Deleting what's already gone is fine.
        apply_in(&hkcu, &key).unwrap();
        revert_in(&hkcu, &key).unwrap();
        assert_eq!(open(&hkcu, child).unwrap().get_value::<String, _>("").unwrap(), "Removable Drives");
        let _ = hkcu.delete_subkey_all(&root);
    }

    #[test]
    fn expand_strings_are_saved_as_expandable() {
        let root = test_key("expand");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let write = w(Hive::User, leak(root.clone()), "", Value::ExpandStr(r"%SystemRoot%\System32\systray.exe"), Revert::DeleteValue);
        apply_in(&hkcu, &write).unwrap();
        assert!(is_applied(&write));
        let raw = open(&hkcu, &root).unwrap().get_raw_value("").unwrap();
        assert_eq!(raw.vtype, REG_EXPAND_SZ);
        let _ = hkcu.delete_subkey_all(&root);
    }

    fn test_tweak(writes: Vec<Write>, partly_by: Vec<Write>) -> Tweak {
        tweak("test", "Test", "", "system", Box::leak(writes.into_boxed_slice())).partly_by(Box::leak(partly_by.into_boxed_slice()))
    }

    #[test]
    fn shows_partly_on_when_some_of_it_is_in_place() {
        let root = test_key("partly");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu.create_subkey(&root).unwrap().0;
        let path = leak(root.clone());
        let t = test_tweak(
            vec![
                w(Hive::User, path, "A", Value::Dword(0), Revert::DeleteValue),
                w(Hive::User, path, "B", Value::Dword(0), Revert::DeleteValue),
                w(Hive::User, path, "Kept", Value::Missing, Revert::Keep),
                w(Hive::User, path, "Tidy", Value::Missing, Revert::Keep).optional(),
            ],
            vec![w(Hive::User, path, "Windows", Value::Dword(1), Revert::Keep)],
        );
        let s = || {
            let s = state(&t, true);
            (s.applied, s.partly)
        };
        // Kept is in place, as it usually is before the tweak, which says
        // nothing about whether someone turned it on.
        assert_eq!(s(), (false, false));
        key.set_value("A", &0u32).unwrap();
        assert_eq!(s(), (false, true));
        key.set_value("B", &0u32).unwrap();
        key.set_value("Tidy", &1u32).unwrap();
        assert_eq!(s(), (true, false), "an optional value doesn't decide");
        key.delete_value("A").unwrap();
        key.delete_value("B").unwrap();
        key.set_value("Windows", &1u32).unwrap();
        assert_eq!(s(), (false, true), "Windows' own setting counts toward partly on");
        let _ = hkcu.delete_subkey_all(&root);
    }

    #[test]
    fn a_missing_value_can_count_as_windows_default() {
        let root = test_key("default");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let write = w(Hive::User, leak(root.clone()), "Opted", Value::Dword(0), Revert::Set(Value::Dword(1))).or_missing();
        assert!(is_applied(&write), "no key at all is Windows' default");
        revert_in(&hkcu, &write).unwrap();
        assert!(!is_applied(&write));
        apply_in(&hkcu, &write).unwrap();
        assert!(is_applied(&write));
        let _ = hkcu.delete_subkey_all(&root);
    }

    /// Deleting a value that counts as in place while it's missing would
    /// leave the switch on after turning it off.
    #[test]
    fn default_counting_values_undo_to_a_value() {
        for t in TWEAKS {
            for w in t.writes.iter().filter(|w| w.or_missing) {
                assert!(matches!(w.revert, Revert::Set(_)), "{}: {}", t.id, w.name);
            }
        }
    }

    #[test]
    fn every_tweak_has_a_value_that_decides() {
        for t in TWEAKS.iter().filter(|t| t.custom.is_none()) {
            assert!(deciding(t).next().is_some(), "{}", t.id);
        }
    }

    /// Reclaim only reads these, so a tweak mustn't also write one.
    #[test]
    fn windows_settings_read_for_partly_on_are_not_written() {
        for t in TWEAKS {
            for p in t.partly_by {
                let same = |w: &Write| w.hive == p.hive && w.path.eq_ignore_ascii_case(p.path) && w.name.eq_ignore_ascii_case(p.name);
                assert!(!t.writes.iter().any(same), "{} writes {}", t.id, p.name);
            }
        }
    }

    #[test]
    fn windows_10_settings_stop_at_windows_11() {
        let t = find("news-and-interests");
        assert!(supported(t, 19045));
        assert!(!supported(t, 22000));
        assert!(!supported(t, 26100));
        assert!(supported(find("bing-search"), 26100));
    }
}
