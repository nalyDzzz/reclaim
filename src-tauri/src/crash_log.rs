//! Saves what went wrong when Reclaim panics. Release builds abort on a
//! panic and have no console, so otherwise the window just closes and the
//! reason is lost.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Past this the log starts over. Each panic ends the app, so it only gets
/// this big if Reclaim keeps crashing.
const MAX_BYTES: u64 = 1 << 20;

const FILE_NAME: &str = "crash.log";

/// Appends every panic to `crash.log` in `dir`, Reclaim's local data folder,
/// before the usual handling.
pub fn install(dir: PathBuf) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let entry = format!(
            "[{}] Reclaim {}, thread '{}' {info}\n\n",
            local_time(),
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("<unnamed>")
        );
        let _ = append(&dir.join(FILE_NAME), &entry);
        default(info);
    }));
}

fn append(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let start_over = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES);
    let mut file = std::fs::OpenOptions::new().create(true).write(true).append(!start_over).truncate(start_over).open(path)?;
    file.write_all(text.as_bytes())
}

/// Local time, to match Windows' own event log.
fn local_time() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_the_panic_and_where_it_happened() {
        let dir = std::env::temp_dir().join(format!("reclaim-crash-log-test-{}", std::process::id()));
        install(dir.clone());
        let panicked = std::thread::Builder::new().name("worker".into()).spawn(|| panic!("leftover removal went wrong")).unwrap().join();
        let _ = std::panic::take_hook(); // back to the default
        let log = std::fs::read_to_string(dir.join(FILE_NAME));
        let _ = std::fs::remove_dir_all(&dir);

        assert!(panicked.is_err());
        let log = log.unwrap();
        assert!(log.contains(concat!("Reclaim ", env!("CARGO_PKG_VERSION"), ", thread 'worker' panicked at ")), "{log}");
        assert!(log.contains("crash_log.rs:"), "{log}");
        assert!(log.contains("leftover removal went wrong"), "{log}");
    }
}
