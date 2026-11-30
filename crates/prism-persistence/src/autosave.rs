//! Revision-scoped autosave artifacts, retention, recovery and the bounded
//! background autosave worker.

use super::{PersistenceError, Project, load, save_backup};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
    thread::{self, JoinHandle},
    time::Duration,
};

/// Writes a revision-scoped autosave beside an active project.
///
/// The generated name is deterministic for a project revision and uses the
/// `.prism.autosave` suffix reserved by the workspace. Existing autosaves are
/// never replaced.
///
/// # Errors
///
/// Returns [`PersistenceError::BackupExists`] when this revision was already
/// autosaved, or another persistence error when the artifact cannot be saved.
pub fn save_autosave(project: &Project, active_path: &Path) -> Result<PathBuf, PersistenceError> {
    let file_name = active_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project.prism");
    let autosave =
        active_path.with_file_name(format!("{file_name}.autosave.{}", project.revision()));
    save_backup(project, &autosave)?;
    Ok(autosave)
}

/// Validates an autosave and restores it to a new destination without
/// replacing an existing project.
///
/// The source autosave is loaded through the same integrity and schema checks
/// as an ordinary project. The destination is written with no-clobber backup
/// semantics, so recovery cannot destroy an existing project by accident.
///
/// # Errors
///
/// Returns [`PersistenceError`] when the source fails integrity/schema
/// validation or the destination already exists/cannot be written.
pub fn recover_autosave(source: &Path, destination: &Path) -> Result<u64, PersistenceError> {
    let project = load(source)?;
    let revision = project.revision();
    save_backup(&project, destination)?;
    Ok(revision)
}

/// Report from one autosave retention pass.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutosaveRetentionReport {
    /// Revision-scoped autosaves removed by the pass.
    pub removed: Vec<PathBuf>,
    /// Revision-scoped autosaves retained after the pass.
    pub retained: Vec<PathBuf>,
}

/// A discoverable revision-scoped autosave candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutosaveCandidate {
    /// Revision captured by the autosave.
    pub revision: u64,
    /// Candidate project path.
    pub path: PathBuf,
}

/// Lists matching autosaves newest first without opening or mutating them.
///
/// This is the discovery boundary used by a future recovery UI. Unrelated,
/// malformed, and non-regular entries are ignored; project contents are
/// validated only when a caller explicitly loads a selected candidate.
///
/// # Errors
///
/// Returns [`PersistenceError::Io`] when the parent directory cannot be
/// enumerated or an entry cannot be inspected.
pub fn list_autosaves(active_path: &Path) -> Result<Vec<AutosaveCandidate>, PersistenceError> {
    let parent = active_path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = active_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project.prism");
    let prefix = format!("{file_name}.autosave.");
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(parent)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(revision) = name
            .strip_prefix(&prefix)
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        candidates.push(AutosaveCandidate { revision, path });
    }
    candidates.sort_by(|left, right| right.revision.cmp(&left.revision));
    Ok(candidates)
}

/// Removes older revision-scoped autosaves while preserving newest revisions.
///
/// Only regular files matching `<active filename>.autosave.<revision>` in the
/// active file's parent directory are considered. The active project and
/// unrelated files are never touched.
///
/// # Errors
///
/// Returns [`PersistenceError::Io`] if the parent cannot be enumerated or a
/// matching artifact cannot be inspected or removed.
pub fn retain_autosaves(
    active_path: &Path,
    keep_latest: usize,
) -> Result<AutosaveRetentionReport, PersistenceError> {
    let parent = active_path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = active_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("project.prism");
    let prefix = format!("{file_name}.autosave.");
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(parent)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(revision) = name
            .strip_prefix(&prefix)
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        candidates.push((revision, path));
    }
    candidates.sort_by_key(|(revision, _)| *revision);
    let remove_count = candidates.len().saturating_sub(keep_latest);
    let mut removed = Vec::with_capacity(remove_count);
    let mut retained = Vec::with_capacity(candidates.len().saturating_sub(remove_count));
    for (index, (_, path)) in candidates.into_iter().enumerate() {
        if index < remove_count {
            std::fs::remove_file(&path)?;
            removed.push(path);
        } else {
            retained.push(path);
        }
    }
    Ok(AutosaveRetentionReport { removed, retained })
}

/// A completed revision-scoped autosave result.
#[derive(Debug)]
pub struct AutosaveResult {
    /// Revision captured when the request was submitted.
    pub revision: u64,
    /// Finalized autosave path on success.
    pub path: Option<PathBuf>,
    /// Persistence outcome from the worker.
    pub result: Result<(), PersistenceError>,
}

/// Outcome when submitting a project snapshot to an autosave worker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutosaveSubmit {
    /// Snapshot was queued for background persistence.
    Queued,
    /// The bounded worker queue is full; caller may retry after polling.
    QueueFull,
    /// The worker has already been shut down.
    WorkerStopped,
}

enum AutosaveMessage {
    Project(Box<Project>),
    Shutdown,
}

/// Bounded background autosave scheduler.
///
/// The scheduler clones validated in-memory snapshots, writes them through
/// [`save_autosave`] on a dedicated thread, and never performs filesystem I/O
/// on the caller. Repeated submissions of a revision already written by this
/// worker are ignored. The worker owns no project mutation state.
pub struct AutosaveScheduler {
    sender: SyncSender<AutosaveMessage>,
    results: Receiver<AutosaveResult>,
    worker: Option<JoinHandle<()>>,
    active_path: PathBuf,
}

impl AutosaveScheduler {
    /// Starts a scheduler with a bounded request queue.
    ///
    /// A capacity of zero is rejected because it would make nonblocking
    /// submission impossible.
    ///
    /// # Errors
    ///
    /// Returns [`PersistenceError::InvalidAutosaveQueueCapacity`] for zero
    /// capacity or [`PersistenceError::Io`] if the worker cannot start.
    pub fn spawn(
        active_path: impl Into<PathBuf>,
        queue_capacity: usize,
    ) -> Result<Self, PersistenceError> {
        if queue_capacity == 0 {
            return Err(PersistenceError::InvalidAutosaveQueueCapacity);
        }
        let active_path = active_path.into();
        let (sender, receiver) = mpsc::sync_channel(queue_capacity);
        let (result_sender, results) = mpsc::channel();
        let worker_path = active_path.clone();
        let worker = thread::Builder::new()
            .name("prism-autosave".to_owned())
            .spawn(move || autosave_worker(receiver, result_sender, worker_path))
            .map_err(PersistenceError::Io)?;
        Ok(Self {
            sender,
            results,
            worker: Some(worker),
            active_path,
        })
    }

    /// Queues a cloned project snapshot without blocking.
    #[must_use]
    pub fn try_submit(&self, project: &Project) -> AutosaveSubmit {
        match self
            .sender
            .try_send(AutosaveMessage::Project(Box::new(project.clone())))
        {
            Ok(()) => AutosaveSubmit::Queued,
            Err(TrySendError::Full(_)) => AutosaveSubmit::QueueFull,
            Err(TrySendError::Disconnected(_)) => AutosaveSubmit::WorkerStopped,
        }
    }

    /// Returns the next completed autosave result, if one is ready.
    #[must_use]
    pub fn try_result(&self) -> Option<AutosaveResult> {
        self.results.try_recv().ok()
    }

    /// Waits up to `timeout` for a completed autosave result.
    #[must_use]
    pub fn result_timeout(&self, timeout: Duration) -> Option<AutosaveResult> {
        self.results.recv_timeout(timeout).ok()
    }

    /// Returns the active project path used to derive autosave names.
    #[must_use]
    pub fn active_path(&self) -> &Path {
        &self.active_path
    }
}

impl Drop for AutosaveScheduler {
    fn drop(&mut self) {
        let _ = self.sender.send(AutosaveMessage::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[allow(clippy::needless_pass_by_value)]
fn autosave_worker(
    receiver: Receiver<AutosaveMessage>,
    results: mpsc::Sender<AutosaveResult>,
    active_path: PathBuf,
) {
    let mut last_saved_revision = None;
    while let Ok(message) = receiver.recv() {
        match message {
            AutosaveMessage::Shutdown => break,
            AutosaveMessage::Project(project) => {
                let revision = project.revision();
                if last_saved_revision.is_some_and(|saved| revision <= saved) {
                    continue;
                }
                let outcome = save_autosave(&project, &active_path);
                let (path, result) = match outcome {
                    Ok(path) => (Some(path), Ok(())),
                    Err(error) => (None, Err(error)),
                };
                if result.is_ok() {
                    last_saved_revision = Some(revision);
                }
                let _ = results.send(AutosaveResult {
                    revision,
                    path,
                    result,
                });
            }
        }
    }
}
