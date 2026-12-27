//! Crash reports (`docs/QUESTIONS.md`, "Crash reports"): when Studio
//! panics, a plain-text report is written on this computer and nothing is
//! sent anywhere. The next launch says so once, and Help › Crash Reports…
//! opens the folder, so the report can be read or attached to a bug report
//! by hand.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many reports are kept; older ones are removed.
const KEPT: usize = 10;
/// The file naming the newest report already announced.
const SEEN: &str = "seen.txt";
const PREFIX: &str = "Prism crash ";

/// The reports folder, beside Studio's other settings.
pub(crate) fn default_folder() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name("Crash Reports"))
}

/// What a report says about one panic.
pub(crate) struct Crash<'a> {
    pub(crate) message: &'a str,
    pub(crate) location: Option<String>,
    pub(crate) thread: &'a str,
    pub(crate) backtrace: &'a str,
    /// Seconds since 1970, UTC.
    pub(crate) time: u64,
}

/// The report's text: what failed and where, Prism's version and the
/// system, then the backtrace. It names no project or file of the user's.
pub(crate) fn report_text(crash: &Crash<'_>) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "Prism Studio crash report");
    let _ = writeln!(
        text,
        "Time (UTC): {}",
        prism_media::utc_stamp(crash.time).replace('_', " ")
    );
    let _ = writeln!(text, "Version: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        text,
        "System: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(text, "Thread: {}", crash.thread);
    let _ = writeln!(text, "Message: {}", crash.message);
    if let Some(location) = &crash.location {
        let _ = writeln!(text, "Location: {location}");
    }
    let _ = writeln!(text);
    let _ = writeln!(text, "Backtrace:");
    text.push_str(crash.backtrace);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Writes `text` as a new report in `folder` and removes all but the
/// newest reports. Returns the report's path.
pub(crate) fn write_report(folder: &Path, text: &str, time: u64) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let stamp = prism_media::utc_stamp(time).replace(['_', ':'], "-");
    let mut path = folder.join(format!("{PREFIX}{stamp}.txt"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{PREFIX}{stamp} ({n}).txt"));
        n += 1;
    }
    std::fs::write(&path, text)?;
    let reports = reports(folder);
    for old in reports.iter().take(reports.len().saturating_sub(KEPT)) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// The reports in `folder`, oldest first.
pub(crate) fn reports(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|extension| extension == "txt")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(PREFIX))
        })
        .collect();
    // Names start with the UTC time, so they sort in time order.
    found.sort();
    found
}

/// The newest report not yet announced, marking it announced.
pub(crate) fn take_unseen(folder: &Path) -> Option<PathBuf> {
    let newest = reports(folder).pop()?;
    let name = newest.file_name()?.to_string_lossy().into_owned();
    let seen = folder.join(SEEN);
    if std::fs::read_to_string(&seen).ok().as_deref() == Some(name.as_str()) {
        return None;
    }
    let _ = std::fs::write(&seen, &name);
    Some(newest)
}

/// Writes a report for every panic in `folder`, then runs the hook that
/// was installed before (which prints the message as usual).
pub(crate) fn install(folder: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic without a message".to_owned());
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let text = report_text(&Crash {
            message: &message,
            location: info
                .location()
                .map(|at| format!("{}:{}:{}", at.file(), at.line(), at.column())),
            thread: thread.name().unwrap_or("unnamed"),
            backtrace: &backtrace,
            time,
        });
        if let Ok(path) = write_report(&folder, &text, time) {
            eprintln!("Prism Studio: crash report written to {}", path.display());
        }
        previous(info);
    }));
}

/// Opens `folder` in the system's file manager.
pub(crate) fn reveal(folder: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(folder).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(label: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("prism-crash-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_report_names_the_panic_and_the_newest_ten_are_kept() -> std::io::Result<()> {
        let folder = folder("keep");
        let text = report_text(&Crash {
            message: "index out of bounds",
            location: Some("src/timeline.rs:10:5".to_owned()),
            thread: "main",
            backtrace: "0: prism_studio::main",
            time: 1_798_329_600,
        });
        assert!(text.contains("Message: index out of bounds"), "{text}");
        assert!(text.contains("Location: src/timeline.rs:10:5"), "{text}");
        assert!(text.contains("Time (UTC): 2026-12-27 00:00:00"), "{text}");
        assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
        assert!(text.ends_with("0: prism_studio::main\n"), "{text}");
        for second in 0..12 {
            write_report(&folder, &text, 1_798_329_600 + second)?;
        }
        // The same second twice gets a second name.
        let twin = write_report(&folder, "again", 1_798_329_611)?;
        assert!(
            twin.to_string_lossy().ends_with("(2).txt"),
            "{}",
            twin.display()
        );
        let kept = reports(&folder);
        assert_eq!(kept.len(), KEPT);
        assert!(
            kept[0]
                .to_string_lossy()
                .ends_with("Prism crash 2026-12-27-00-00-03.txt"),
            "{}",
            kept[0].display()
        );
        std::fs::remove_dir_all(&folder)
    }

    #[test]
    fn the_newest_report_is_announced_once() -> std::io::Result<()> {
        let folder = folder("seen");
        assert!(take_unseen(&folder).is_none(), "no folder, nothing to say");
        let first = write_report(&folder, "one", 1_798_329_600)?;
        assert_eq!(take_unseen(&folder), Some(first));
        assert!(take_unseen(&folder).is_none(), "said once");
        let second = write_report(&folder, "two", 1_798_329_700)?;
        assert_eq!(take_unseen(&folder), Some(second));
        std::fs::remove_dir_all(&folder)
    }

    #[test]
    // The hook is what this tests, so it must see a real panic.
    #[allow(clippy::panic)]
    fn the_hook_writes_a_report_for_a_panic() {
        let folder = folder("hook");
        install(folder.clone());
        let joined = std::thread::Builder::new()
            .name("crash-test".to_owned())
            .spawn(|| panic!("deliberate test panic"))
            .map(std::thread::JoinHandle::join);
        let _ = std::panic::take_hook();
        assert!(matches!(joined, Ok(Err(_))), "the thread panicked");
        // Another test panicking meanwhile may add a report of its own.
        let text = reports(&folder)
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .find(|text| text.contains("Message: deliberate test panic"))
            .unwrap_or_default();
        assert!(!text.is_empty(), "a report names the panic");
        assert!(text.contains("Thread: crash-test"), "{text}");
        assert!(text.contains("Backtrace:"), "{text}");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
