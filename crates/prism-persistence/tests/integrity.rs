//! Project integrity under interruption and a full disk (`docs/QUESTIONS.md`,
//! "Project integrity (#678)"): a save killed at any moment leaves the
//! project as one complete version, and a save that runs out of disk space
//! fails by name, leaving the project on disk unchanged and nothing beside
//! it.

use prism_commands::{Command, CommandEngine};
use prism_core::MediaAssetId;
use prism_persistence::{PersistenceError, load, save_atomic};
use prism_project::Project;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::Duration;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The variable that makes [`child_saves_until_killed`] save, to its path.
const CHILD: &str = "PRISM_SAVE_UNTIL_KILLED";

/// A project named `name` with `media` assets: large enough that a save
/// takes a while.
fn project(name: &str, media: usize) -> TestResult<Project> {
    let mut project = Project::new(name);
    let commands = (0..media)
        .map(|index| Command::ImportMedia {
            id: MediaAssetId::new(),
            source_path: format!("/media/{name}/clip-{index:05}-with-a-long-file-name.mov"),
        })
        .collect();
    CommandEngine::execute_transaction(&mut project, "Import", commands)?;
    Ok(project)
}

fn folder(name: &str) -> TestResult<PathBuf> {
    let folder = std::env::temp_dir().join(format!("prism-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// Run by [`a_save_killed_at_any_moment_leaves_one_complete_version`] in a
/// child process: saves two versions in turn until killed. Does nothing
/// unless [`CHILD`] names the project.
#[test]
#[ignore = "run by a_save_killed_at_any_moment_leaves_one_complete_version"]
fn child_saves_until_killed() -> TestResult {
    let Some(path) = std::env::var_os(CHILD) else {
        return Ok(());
    };
    let versions = [project("B", 2_000)?, project("A", 3_000)?];
    println!("saving");
    for version in versions.iter().cycle() {
        save_atomic(version, Path::new(&path))?;
    }
    Ok(())
}

#[test]
fn a_save_killed_at_any_moment_leaves_one_complete_version() -> TestResult {
    let folder = folder("interrupted-save")?;
    let path = folder.join("film.prism");
    save_atomic(&project("A", 3_000)?, &path)?;
    let mut seen = std::collections::BTreeSet::new();
    for delay in [5, 20, 45, 80, 120, 170, 230, 300] {
        let mut child = Process::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "child_saves_until_killed",
                "--nocapture",
            ])
            .env(CHILD, &path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Time the kill from the first save, not from the start.
        let output = child.stdout.take().ok_or("no output")?;
        let mut lines = std::io::BufRead::lines(std::io::BufReader::new(output));
        while lines
            .next()
            .transpose()?
            .is_some_and(|line| line != "saving")
        {}
        std::thread::sleep(Duration::from_millis(delay));
        child.kill()?;
        child.wait()?;
        let opened = load(&path)?;
        let expected = match opened.name.as_str() {
            "A" => 3_000,
            "B" => 2_000,
            other => return Err(format!("unexpected project {other}").into()),
        };
        assert_eq!(opened.media.len(), expected, "{} is whole", opened.name);
        seen.insert(opened.name);
    }
    // The child really was saving: it replaced the file at least once,
    // and at least one kill landed mid-save, leaving its temporary.
    assert!(seen.contains("B"), "versions seen: {seen:?}");
    let interrupted = std::fs::read_dir(&folder)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert!(interrupted > 0, "no kill landed mid-save");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// A small disk image, mounted at `mount`, detached when dropped.
#[cfg(target_os = "macos")]
struct DiskImage {
    image: PathBuf,
    mount: PathBuf,
}

#[cfg(target_os = "macos")]
impl DiskImage {
    fn new(folder: &Path, megabytes: u32) -> TestResult<Self> {
        let image = folder.join("small.dmg");
        let mount = folder.join("volume");
        std::fs::create_dir_all(&mount)?;
        let created = Process::new("hdiutil")
            .args(["create", "-quiet", "-size", &format!("{megabytes}m")])
            .args(["-fs", "HFS+", "-volname", "PrismFull"])
            .arg(&image)
            .status()?;
        assert!(created.success(), "hdiutil create");
        let attached = Process::new("hdiutil")
            .args(["attach", "-quiet", "-nobrowse", "-mountpoint"])
            .arg(&mount)
            .arg(&image)
            .status()?;
        assert!(attached.success(), "hdiutil attach");
        Ok(Self { image, mount })
    }
}

#[cfg(target_os = "macos")]
impl Drop for DiskImage {
    fn drop(&mut self) {
        let _ = Process::new("hdiutil")
            .args(["detach", "-quiet", "-force"])
            .arg(&self.mount)
            .status();
        let _ = std::fs::remove_file(&self.image);
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "mounts a disk image with hdiutil"]
fn a_save_that_fills_the_disk_fails_by_name_and_changes_nothing() -> TestResult {
    use std::io::Write;
    let folder = folder("full-disk")?;
    let disk = DiskImage::new(&folder, 4)?;
    let path = disk.mount.join("film.prism");
    save_atomic(&project("Small", 10)?, &path)?;
    let before = std::fs::read(&path)?;
    // Fill the disk to within about 64 KiB.
    let mut filler = std::fs::File::create(disk.mount.join("filler"))?;
    let block = vec![0_u8; 64 * 1024];
    while filler
        .write_all(&block)
        .and_then(|()| filler.sync_all())
        .is_ok()
    {}
    drop(filler);
    let filler = disk.mount.join("filler");
    let length = std::fs::metadata(&filler)?.len();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&filler)?
        .set_len(length.saturating_sub(64 * 1024))?;

    let result = save_atomic(&project("Large", 3_000)?, &path);
    assert!(
        matches!(result, Err(PersistenceError::DiskFull)),
        "{result:?}"
    );
    assert_eq!(std::fs::read(&path)?, before, "the project is unchanged");
    assert_eq!(load(&path)?.name, "Small");
    let mut left: Vec<_> = std::fs::read_dir(&disk.mount)?
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|name| !name.starts_with(".fseventsd") && !name.starts_with(".Trashes"))
        .collect();
    left.sort();
    assert_eq!(left, ["filler", "film.prism"], "no temporary is left");
    drop(disk);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
