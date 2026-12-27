//! Running plugins in the host process, from Prism's side.
//!
//! Each open plugin has a host process of its own, and so does each CLAP
//! file being described, so a plugin that crashes or hangs takes only its
//! process down. A plugin whose process fails is bypassed from then on:
//! [`PluginInstance::process_or_bypass`] leaves the audio as it was.

use crate::protocol::{
    ParamInfo, PluginInfo, Reply, Request, bytes_to_samples, read_frame, samples_to_bytes,
    write_frame, write_json,
};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;
use thiserror::Error;

/// The host program's file name.
pub const HOST_PROGRAM: &str = "prism-clap-host";

/// How a plugin failed.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum ClapError {
    /// The host process could not start.
    #[error("could not start the plugin host ({0})")]
    Start(String),
    /// The host process ended while working: the plugin crashed.
    #[error("the plugin crashed ({0})")]
    Crashed(String),
    /// The host process did not answer in time.
    #[error("the plugin stopped responding")]
    Hung,
    /// The plugin refused, or could not be loaded.
    #[error("{0}")]
    Plugin(String),
    /// Audio of the wrong shape was given.
    #[error("{0}")]
    Audio(String),
}

/// Where the host program is, and how long it may take to answer.
#[derive(Clone, Debug)]
pub struct PluginHost {
    program: PathBuf,
    timeout: Duration,
}

impl PluginHost {
    /// The host program at `program`, given ten seconds per answer.
    #[must_use]
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            timeout: Duration::from_secs(10),
        }
    }

    /// The same host, given `timeout` per answer.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The host program: `PRISM_CLAP_HOST` when set, else beside the
    /// running program.
    #[must_use]
    pub fn locate() -> Option<Self> {
        if let Some(program) = std::env::var_os("PRISM_CLAP_HOST") {
            return Some(Self::new(program));
        }
        let beside = std::env::current_exe()
            .ok()?
            .parent()?
            .join(format!("{HOST_PROGRAM}{}", std::env::consts::EXE_SUFFIX));
        beside.is_file().then(|| Self::new(beside))
    }

    /// The host program's path.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    fn start(&self) -> Result<Session, ClapError> {
        let mut child = Command::new(&self.program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| ClapError::Start(error.to_string()))?;
        let (Some(stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ClapError::Start("no pipes to it".to_owned()));
        };
        let (sender, frames) = channel();
        // Answers are read on a thread of their own, so a plugin that
        // hangs is noticed.
        std::thread::spawn(move || {
            loop {
                let frame = read_frame(&mut stdout);
                let ended = frame.is_err();
                if sender.send(frame).is_err() || ended {
                    break;
                }
            }
        });
        Ok(Session {
            child,
            stdin,
            frames,
            timeout: self.timeout,
        })
    }

    /// The plugins in the CLAP file or bundle at `path`.
    ///
    /// # Errors
    ///
    /// When the host cannot start, or the file cannot be loaded or crashes
    /// while it is described.
    pub fn describe(&self, path: &Path) -> Result<Vec<PluginInfo>, ClapError> {
        let mut session = self.start()?;
        session.send(&Request::Describe {
            path: path.to_path_buf(),
        })?;
        match session.reply()? {
            Reply::Described { plugins } => Ok(plugins),
            other => Err(unexpected(&other)),
        }
    }

    /// Opens plugin `plugin_id` of the file at `path` to process
    /// `channels` channels at `sample_rate`, at most `max_frames` frames
    /// at a time.
    ///
    /// # Errors
    ///
    /// When the host cannot start, or the plugin cannot be loaded,
    /// refuses the layout, or crashes.
    pub fn open(
        &self,
        path: &Path,
        plugin_id: &str,
        sample_rate: f64,
        channels: u32,
        max_frames: u32,
    ) -> Result<PluginInstance, ClapError> {
        if channels == 0 || max_frames == 0 {
            return Err(ClapError::Audio(
                "a plugin needs at least one channel and one frame".to_owned(),
            ));
        }
        let mut session = self.start()?;
        session.send(&Request::Open {
            path: path.to_path_buf(),
            plugin_id: plugin_id.to_owned(),
            sample_rate,
            channels,
            max_frames,
        })?;
        match session.reply()? {
            Reply::Opened { params } => Ok(PluginInstance {
                session: Some(session),
                params,
                channels: usize::try_from(channels).unwrap_or(usize::MAX),
                max_frames: usize::try_from(max_frames).unwrap_or(usize::MAX),
                failure: None,
            }),
            other => Err(unexpected(&other)),
        }
    }
}

fn unexpected(reply: &Reply) -> ClapError {
    match reply {
        Reply::Failed { message } => ClapError::Plugin(message.clone()),
        other => ClapError::Plugin(format!("the plugin host answered {other:?}")),
    }
}

/// One host process and the answers coming from it.
struct Session {
    child: Child,
    stdin: ChildStdin,
    frames: Receiver<io::Result<Vec<u8>>>,
    timeout: Duration,
}

impl Session {
    /// What became of the process, once it has failed us.
    fn failed(&mut self) -> ClapError {
        // A process that closed its output may take a moment to exit.
        for _ in 0..50 {
            if let Ok(Some(status)) = self.child.try_wait() {
                return ClapError::Crashed(status.to_string());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        ClapError::Crashed("its process stopped answering".to_owned())
    }

    fn send(&mut self, request: &Request) -> Result<(), ClapError> {
        write_json(&mut self.stdin, request).map_err(|_| self.failed())
    }

    fn send_samples(&mut self, samples: &[f32]) -> Result<(), ClapError> {
        write_frame(&mut self.stdin, &samples_to_bytes(samples)).map_err(|_| self.failed())
    }

    fn frame(&mut self) -> Result<Vec<u8>, ClapError> {
        match self.frames.recv_timeout(self.timeout) {
            Ok(Ok(frame)) => Ok(frame),
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => Err(self.failed()),
            Err(RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                Err(ClapError::Hung)
            }
        }
    }

    fn reply(&mut self) -> Result<Reply, ClapError> {
        let frame = self.frame()?;
        match serde_json::from_slice(&frame) {
            Ok(Reply::Failed { message }) => Err(ClapError::Plugin(message)),
            Ok(reply) => Ok(reply),
            Err(error) => Err(ClapError::Plugin(format!(
                "the plugin host answered nonsense ({error})"
            ))),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = write_json(&mut self.stdin, &Request::Close);
            for _ in 0..20 {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// An open plugin in its own host process.
pub struct PluginInstance {
    session: Option<Session>,
    params: Vec<ParamInfo>,
    channels: usize,
    max_frames: usize,
    failure: Option<ClapError>,
}

impl std::fmt::Debug for PluginInstance {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PluginInstance")
            .field("params", &self.params)
            .field("channels", &self.channels)
            .field("max_frames", &self.max_frames)
            .field("failure", &self.failure)
            .finish_non_exhaustive()
    }
}

impl PluginInstance {
    /// The plugin's parameters.
    #[must_use]
    pub fn params(&self) -> &[ParamInfo] {
        &self.params
    }

    /// Why the plugin is bypassed, once it has failed.
    #[must_use]
    pub fn failure(&self) -> Option<&ClapError> {
        self.failure.as_ref()
    }

    fn fail(&mut self, error: ClapError) -> ClapError {
        self.session = None;
        self.failure = Some(error.clone());
        error
    }

    fn session(&mut self) -> Result<&mut Session, ClapError> {
        match (&mut self.session, &self.failure) {
            (Some(session), None) => Ok(session),
            (_, Some(failure)) => Err(failure.clone()),
            (None, None) => Err(ClapError::Crashed("closed".to_owned())),
        }
    }

    /// Sets parameter `id` to `value` from the next block on.
    ///
    /// # Errors
    ///
    /// When the plugin has failed, or fails now.
    pub fn set_param(&mut self, id: u32, value: f64) -> Result<(), ClapError> {
        let result = self.session().and_then(|session| {
            session.send(&Request::SetParam { id, value })?;
            match session.reply()? {
                Reply::Done => Ok(()),
                other => Err(unexpected(&other)),
            }
        });
        result.map_err(|error| self.fail(error))
    }

    /// Clears the plugin's processing state, as if it had just been
    /// opened, keeping its parameters.
    ///
    /// # Errors
    ///
    /// When the plugin has failed, or fails now.
    pub fn reset(&mut self) -> Result<(), ClapError> {
        let result = self.session().and_then(|session| {
            session.send(&Request::Reset)?;
            match session.reply()? {
                Reply::Done => Ok(()),
                other => Err(unexpected(&other)),
            }
        });
        result.map_err(|error| self.fail(error))
    }

    /// Processes `audio`, one buffer per channel, in place.
    ///
    /// # Errors
    ///
    /// When the channels are not the plugin's or differ in length, or the
    /// plugin has failed or fails now; the audio may then be partly
    /// processed.
    pub fn process(&mut self, audio: &mut [Vec<f32>]) -> Result<(), ClapError> {
        if audio.len() != self.channels {
            return Err(ClapError::Audio(format!(
                "the plugin was opened for {} channels, not {}",
                self.channels,
                audio.len()
            )));
        }
        let frames = audio.first().map_or(0, Vec::len);
        if audio.iter().any(|channel| channel.len() != frames) {
            return Err(ClapError::Audio(
                "every channel needs the same number of frames".to_owned(),
            ));
        }
        let max_frames = self.max_frames;
        let mut start = 0;
        while start < frames {
            let end = (start + max_frames).min(frames);
            let result = self
                .session()
                .and_then(|session| process_block(session, audio, start, end));
            if let Err(error) = result {
                return Err(self.fail(error));
            }
            start = end;
        }
        Ok(())
    }

    /// Processes `audio` in place, or leaves it exactly as it was when the
    /// plugin has failed or fails now. Returns whether it was processed.
    pub fn process_or_bypass(&mut self, audio: &mut [Vec<f32>]) -> bool {
        if self.failure.is_some() {
            return false;
        }
        let mut processed = audio.to_vec();
        if self.process(&mut processed).is_ok() {
            audio.clone_from_slice(&processed);
            true
        } else {
            false
        }
    }
}

/// Sends frames `start..end` of every channel and puts back what comes.
fn process_block(
    session: &mut Session,
    audio: &mut [Vec<f32>],
    start: usize,
    end: usize,
) -> Result<(), ClapError> {
    let frames = end - start;
    let planar: Vec<f32> = audio
        .iter()
        .flat_map(|channel| channel[start..end].iter().copied())
        .collect();
    session.send(&Request::Process {
        frames: u32::try_from(frames).map_err(|_| ClapError::Audio("block too long".to_owned()))?,
    })?;
    session.send_samples(&planar)?;
    match session.reply()? {
        Reply::Processed => {}
        other => return Err(unexpected(&other)),
    }
    let samples = bytes_to_samples(&session.frame()?)
        .map_err(|error| ClapError::Plugin(error.to_string()))?;
    if samples.len() != planar.len() {
        return Err(ClapError::Plugin(
            "the plugin returned a different amount of audio".to_owned(),
        ));
    }
    for (channel, processed) in audio.iter_mut().zip(samples.chunks_exact(frames)) {
        channel[start..end].copy_from_slice(processed);
    }
    Ok(())
}
