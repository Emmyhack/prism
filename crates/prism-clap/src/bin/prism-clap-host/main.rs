//! `prism-clap-host`: loads one CLAP plugin and works for Prism over its
//! standard input and output (`prism_clap::protocol`).
//!
//! Prism starts one of these per plugin it opens and per file it
//! describes, so a plugin that crashes takes only this process down.

mod clap;

use prism_clap::protocol::{
    Reply, Request, bytes_to_samples, read_frame, read_json, samples_to_bytes, write_frame,
    write_json,
};
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(unix)]
    let mut replies = match clap::claim_stdout() {
        Ok(file) => io::BufWriter::new(file),
        Err(_) => return ExitCode::FAILURE,
    };
    #[cfg(not(unix))]
    let mut replies = io::BufWriter::new(io::stdout());
    let mut requests = io::stdin().lock();
    match serve(&mut requests, &mut replies) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn failed(message: impl Into<String>) -> Reply {
    Reply::Failed {
        message: message.into(),
    }
}

/// Answers the first request, and for `Open` every request after it until
/// `Close` or the end of the input.
fn serve(requests: &mut impl Read, replies: &mut impl Write) -> io::Result<()> {
    match read_json::<Request>(requests)? {
        Request::Describe { path } => {
            let reply = clap::Library::load(&path)
                .and_then(|library| library.describe())
                .map_or_else(failed, |plugins| Reply::Described { plugins });
            write_json(replies, &reply)
        }
        Request::Open {
            path,
            plugin_id,
            sample_rate,
            channels,
            max_frames,
        } => {
            let library = match clap::Library::load(&path) {
                Ok(library) => library,
                Err(message) => return write_json(replies, &failed(message)),
            };
            let opened = clap::Instance::create(&library, &plugin_id).and_then(|mut plugin| {
                plugin.activate(sample_rate, channels, max_frames)?;
                Ok(plugin)
            });
            match opened {
                Ok(mut plugin) => {
                    write_json(
                        replies,
                        &Reply::Opened {
                            params: plugin.params(),
                        },
                    )?;
                    run(&mut plugin, channels, max_frames, requests, replies)
                }
                Err(message) => write_json(replies, &failed(message)),
            }
        }
        _ => write_json(replies, &failed("open a plugin first")),
    }
}

/// Serves an open plugin.
fn run(
    plugin: &mut clap::Instance<'_>,
    channels: u32,
    max_frames: u32,
    requests: &mut impl Read,
    replies: &mut impl Write,
) -> io::Result<()> {
    let channels = usize::try_from(channels).unwrap_or(usize::MAX);
    loop {
        let request = match read_json::<Request>(requests) {
            Ok(request) => request,
            // Prism went away.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(error) => return Err(error),
        };
        match request {
            Request::SetParam { id, value } => {
                plugin.set_param(id, value);
                write_json(replies, &Reply::Done)?;
            }
            Request::Process { frames } => {
                let samples = bytes_to_samples(&read_frame(requests)?)?;
                let frames_count = usize::try_from(frames).unwrap_or(usize::MAX);
                if frames > max_frames || samples.len() != frames_count.saturating_mul(channels) {
                    write_json(replies, &failed("the audio is not the size asked for"))?;
                    continue;
                }
                match plugin.process(&samples, frames_count) {
                    Ok(output) => {
                        write_json(replies, &Reply::Processed)?;
                        write_frame(replies, &samples_to_bytes(&output))?;
                    }
                    Err(message) => write_json(replies, &failed(message))?,
                }
            }
            Request::Reset => {
                plugin.reset();
                write_json(replies, &Reply::Done)?;
            }
            Request::Close => return Ok(()),
            Request::Describe { .. } | Request::Open { .. } => {
                write_json(replies, &failed("a plugin is already open"))?;
            }
        }
    }
}
