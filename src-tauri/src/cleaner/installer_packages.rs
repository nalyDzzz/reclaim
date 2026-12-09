//! Windows Installer's cache, C:\Windows\Installer. It keeps a copy of every
//! installed app's .msi and every update's .msp so apps can repair, update,
//! and uninstall themselves. Copies that nothing is registered to use were
//! left behind by uninstalls and updates that didn't clean up after
//! themselves.
//!
//! Windows Installer itself says which copies are in use, and the registry
//! where it records them is read as well. A file either one names is kept,
//! and so is anything new, anything that isn't a plain .msi or .msp, and
//! Adobe Acrobat's updates, which other cleaners found are needed even
//! though nothing lists them. Files go to the Recycle Bin, so one an app
//! turns out to need can be put back.

use std::collections::HashSet;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{bail, ensure};
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND};
use windows::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLPROPERTY_LOCALPACKAGE, MSIHANDLE, MSIINSTALLCONTEXT, MSIINSTALLCONTEXT_ALL, MSIINSTALLCONTEXT_MACHINE, MSIPATCHSTATE_ALL,
    MsiCloseHandle, MsiEnumPatchesExW, MsiEnumProductsExW, MsiGetPatchInfoExW, MsiGetProductInfoExW, MsiGetSummaryInformationW,
    MsiSummaryInfoGetPropertyW,
};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use super::{CleanReport, TargetReport};
use crate::paths;

const ERROR_SUCCESS: u32 = 0;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// Packages newer than this are left alone, in case an install that wrote
/// one hasn't registered it yet.
const MIN_AGE: Duration = Duration::from_secs(24 * 3600);

/// Everyone, which has Windows Installer list every account's apps. Only an
/// administrator may ask for that.
const EVERYONE: &str = "S-1-1-0";

pub struct Unused {
    /// Each file and its size.
    pub files: Vec<(PathBuf, u64)>,
    pub bytes: u64,
}

pub fn folder() -> PathBuf {
    paths::known().windows.join("Installer")
}

pub fn analyze(report: &mut TargetReport, elevated: bool) {
    report.found = folder().is_dir();
    if !report.found {
        return;
    }
    match find(elevated) {
        Ok(unused) => {
            report.bytes = unused.bytes;
            report.files = unused.files.len() as u64;
            if !elevated && unused.bytes > 0 {
                // Other accounts' apps can't be seen, so some of these may be theirs.
                report.up_to = true;
                report.note = Some(
                    "Without administrator rights Reclaim can only see apps installed for you, so other accounts may still use some of these."
                        .into(),
                );
            }
        }
        Err(e) => report.note = Some(format!("{e:#}")),
    }
}

/// Packages in the cache that no installed app or update uses.
pub fn find(elevated: bool) -> anyhow::Result<Unused> {
    ensure!(
        !installing(),
        "An app is installing or updating right now, so Reclaim can't tell which files are unused. Check again once it's done."
    );
    let used = used_packages(elevated)?;
    // An empty answer means something went wrong, not that every file is unused.
    ensure!(!used.is_empty(), "Windows Installer didn't list any installed apps, so Reclaim can't tell which files are unused.");

    let cutoff = SystemTime::now() - MIN_AGE;
    let mut unused = Unused { files: Vec::new(), bytes: 0 };
    for entry in fs::read_dir(folder())?.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        // Only plain files at the top. Subfolders hold apps' icons and patch caches.
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let is_package = name.ends_with(".msi") || name.ends_with(".msp");
        if !is_package || used.contains(&name) || !meta.modified().is_ok_and(|m| m < cutoff) {
            continue;
        }
        let path = entry.path();
        if is_acrobat(&path) {
            continue;
        }
        unused.bytes += meta.len();
        unused.files.push((path, meta.len()));
    }
    unused.files.sort();
    Ok(unused)
}

/// Moves the unused packages to the Recycle Bin.
pub fn recycle(report: &mut CleanReport) {
    let unused = match find(true) {
        Ok(unused) => unused,
        Err(e) => return report.error = Some(format!("{e:#}")),
    };
    if unused.files.is_empty() {
        return;
    }
    // Told not to show anything, the shell would delete what doesn't fit without asking.
    match crate::programs::leftovers::recycle_bin_capacity(&folder()) {
        Some(0) => return report.error = Some("The Recycle Bin is turned off for this drive, so Reclaim left these files alone.".into()),
        Some(capacity) if unused.bytes > capacity => {
            return report.error = Some("These files don't fit in the Recycle Bin on this drive, so Reclaim left them alone.".into());
        }
        _ => {}
    }
    let paths: Vec<PathBuf> = unused.files.iter().map(|(path, _)| path.clone()).collect();
    // A thread of its own: `trash` sets up COM its own way, and gives up if the thread already has.
    let moved = std::thread::Builder::new()
        .name("recycle-installer-files".into())
        .spawn(move || trash::delete_all(&paths).is_ok())
        .map(|thread| thread.join().unwrap_or(false))
        .unwrap_or(false);
    for (path, size) in &unused.files {
        if path.exists() {
            report.failed_files += 1;
        } else {
            report.recycled_bytes += size;
            report.deleted_files += 1;
        }
    }
    if !moved {
        report.error = Some("Windows couldn't move some of these files to the Recycle Bin.".into());
    }
}

/// Windows Installer holds this mutex while it installs, updates, or removes something.
fn installing() -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!(r"Global\_MSIExecute")) } {
        Ok(handle) => {
            let _ = unsafe { CloseHandle(handle) };
            true
        }
        // Any other answer, like access denied, still means it exists.
        Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}

/// File names, lowercased, of every cached package an installed app or
/// update uses, by Windows Installer's own account and by its registry.
fn used_packages(elevated: bool) -> anyhow::Result<HashSet<String>> {
    let mut used = HashSet::new();
    let everyone = HSTRING::from(EVERYONE);
    // Without administrator rights, only this account's apps and the machine's.
    let users = if elevated { PCWSTR(everyone.as_ptr()) } else { PCWSTR::null() };

    for index in 0.. {
        let mut product = [0u16; 39];
        let mut context = MSIINSTALLCONTEXT(0);
        let mut sid = [0u16; 192];
        let mut sid_len = sid.len() as u32;
        let status = unsafe {
            MsiEnumProductsExW(
                PCWSTR::null(),
                users,
                MSIINSTALLCONTEXT_ALL.0 as u32,
                index,
                Some(&mut product),
                Some(&mut context),
                Some(PWSTR(sid.as_mut_ptr())),
                Some(&mut sid_len),
            )
        };
        match status {
            ERROR_SUCCESS => {}
            ERROR_NO_MORE_ITEMS => break,
            code => bail!("Windows Installer couldn't list the installed apps (error {code})."),
        }
        let user = if context == MSIINSTALLCONTEXT_MACHINE { PCWSTR::null() } else { PCWSTR(sid.as_ptr()) };
        let package = read_property(|buf, len| unsafe {
            MsiGetProductInfoExW(PCWSTR(product.as_ptr()), user, context, INSTALLPROPERTY_LOCALPACKAGE, buf, len)
        });
        insert_name(&mut used, package);
    }

    for index in 0.. {
        let mut patch = [0u16; 39];
        let mut product = [0u16; 39];
        let mut context = MSIINSTALLCONTEXT(0);
        let mut sid = [0u16; 192];
        let mut sid_len = sid.len() as u32;
        let status = unsafe {
            MsiEnumPatchesExW(
                PCWSTR::null(),
                users,
                MSIINSTALLCONTEXT_ALL.0 as u32,
                MSIPATCHSTATE_ALL.0 as u32,
                index,
                Some(&mut patch),
                Some(&mut product),
                Some(&mut context),
                Some(PWSTR(sid.as_mut_ptr())),
                Some(&mut sid_len),
            )
        };
        match status {
            ERROR_SUCCESS => {}
            ERROR_NO_MORE_ITEMS => break,
            code => bail!("Windows Installer couldn't list the installed updates (error {code})."),
        }
        let user = if context == MSIINSTALLCONTEXT_MACHINE { PCWSTR::null() } else { PCWSTR(sid.as_ptr()) };
        let package = read_property(|buf, len| unsafe {
            MsiGetPatchInfoExW(PCWSTR(patch.as_ptr()), PCWSTR(product.as_ptr()), user, context, INSTALLPROPERTY_LOCALPACKAGE, buf, len)
        });
        insert_name(&mut used, package);
    }

    registry_packages(&mut used);
    Ok(used)
}

/// Reads a string property through one of Windows Installer's
/// buffer-and-length calls, growing the buffer when it's too small.
fn read_property(mut get: impl FnMut(Option<PWSTR>, Option<*mut u32>) -> u32) -> Option<String> {
    let mut buf = vec![0u16; 300];
    loop {
        let mut len = buf.len() as u32;
        match get(Some(PWSTR(buf.as_mut_ptr())), Some(&mut len)) {
            ERROR_SUCCESS => return Some(String::from_utf16_lossy(&buf[..len as usize])),
            ERROR_MORE_DATA if (len as usize) < 32_768 => buf = vec![0u16; len as usize + 1],
            _ => return None,
        }
    }
}

fn insert_name(used: &mut HashSet<String>, package: Option<String>) {
    if let Some(name) = package.as_deref().and_then(|p| Path::new(p.trim()).file_name()) {
        used.insert(name.to_string_lossy().to_lowercase());
    }
}

/// The packages Windows Installer's registry records for every account,
/// which it reads them back from: `LocalPackage` under each product's
/// InstallProperties and under each update.
fn registry_packages(used: &mut HashSet<String>) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(user_data) =
        hklm.open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData", KEY_READ | KEY_WOW64_64KEY)
    else {
        return;
    };
    for sid in user_data.enum_keys().flatten() {
        for (list, property_key) in [("Products", r"\InstallProperties"), ("Patches", "")] {
            let Ok(entries) = user_data.open_subkey_with_flags(format!(r"{sid}\{list}"), KEY_READ | KEY_WOW64_64KEY) else { continue };
            for entry in entries.enum_keys().flatten() {
                let package = entries
                    .open_subkey_with_flags(format!("{entry}{property_key}"), KEY_READ | KEY_WOW64_64KEY)
                    .and_then(|k| k.get_value::<String, _>("LocalPackage"))
                    .ok();
                insert_name(used, package);
            }
        }
    }
}

/// Whether the package's summary names Adobe Acrobat.
fn is_acrobat(path: &Path) -> bool {
    const TITLE: u32 = 2;
    const SUBJECT: u32 = 3;
    const AUTHOR: u32 = 4;
    let mut summary = MSIHANDLE(0);
    if unsafe { MsiGetSummaryInformationW(MSIHANDLE(0), &HSTRING::from(path.as_os_str()), 0, &mut summary) } != ERROR_SUCCESS {
        return false;
    }
    let found = [TITLE, SUBJECT, AUTHOR].into_iter().any(|property| {
        let (mut kind, mut number) = (0u32, 0i32);
        read_property(|buf, len| unsafe { MsiSummaryInfoGetPropertyW(summary, property, &mut kind, &mut number, None, buf, len) })
            .is_some_and(|text| text.to_lowercase().contains("acrobat"))
    });
    unsafe { MsiCloseHandle(summary) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only: lists what would be removed.
    #[test]
    #[ignore = "asks Windows Installer about this PC's apps"]
    fn finds_unused_packages_on_this_pc() {
        let elevated = crate::system::is_elevated();
        let used = used_packages(elevated).unwrap();
        let unused = find(elevated).unwrap();
        println!("elevated {elevated}: {} used, {} unused, {} bytes", used.len(), unused.files.len(), unused.bytes);
        for (f, size) in &unused.files {
            println!("  {} ({size} bytes)", f.display());
        }
        assert!(unused.files.iter().all(|(f, _)| !used.contains(&f.file_name().unwrap().to_string_lossy().to_lowercase())));
    }
}
