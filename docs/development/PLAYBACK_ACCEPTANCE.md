# Playback acceptance evidence

This is evidence for the current Studio playback path, not a production-readiness
certificate. Audio plays through the native mix session (`prism-audio-output`);
picture follows its audio master clock. Automated results cover synthetic and
fixture media, a simulated device and, on demand, the system output device of the
machine running the test. They do not measure a display, speakers, or the
acoustic delay between them (physical A/V sync).

| Requirement | Current evidence | Remaining qualification |
| --- | --- | --- |
| Playback plays the shared mix exactly | A session driven by a hand-stepped device outputs the same samples as an offline `render_mix` of the plan, bit for bit after the 256-frame start fade | Long sessions on many devices |
| The clock reports the audible frame | At every callback the clock equals frames handed to the device minus reported latency, advances with elapsed time within a block, and never runs more than one block ahead of a stalled device | Physical display/speaker sync |
| Pause and resume | Pause ramps out over 128 frames, outputs silence and holds the clock; resume continues from the first unplayed frame | — |
| Seek | Buffered audio from before a seek is discarded; the next audio and clock are the new position | Long-session seek stress |
| Live edits do not click | A plan change crossfades over one 1,024-frame block, stays between the old and new mixes, then matches the new plan exactly | — |
| Decoding keeps up | Chunks decode ahead of the playhead; a block waits up to 2 s for its chunks and then plays silence; real AAC/WAV windows match one continuous decode (AAC priming included) | Long and variable-frame-rate recordings, slow storage |
| No wedge on shutdown | Repeated seeks with no device never block the output thread; dropping a session or Studio stops it promptly | — |
| Real device timing | Opt-in test on the system device: this Mac (MacBook Pro Speakers) reported 12.92 ms latency, 512-frame callbacks, 0 underruns, 0 backend errors and 3.86 ms of drift from monotonic time over 600 s | Other devices and platforms, device changes |
| Transport follows audio | Native UI tests start playback on a simulated device and require the playhead to move only once audio flows; a clock that never starts stops playback after 5 s; a preview watchdog timeout stops audio | Installed-platform matrix |
| Waveform project/worker teardown | A controlled decoder is killed and reaped after worker drop; queued work is not restarted | Long-source decoding and OS-blocked reads |
| Scrubs supersede old results | Generation tests reject stale replies and distinguish explicit seeks from paced playback requests | Repeated long-session seek stress |
| Preview subprocess cancellation | Controlled processes verify deadline/cancellation kill-and-reap; old tokens stay cancelled after restart | Platform/process-tree behavior |

## Preview supervisor limits

Metadata inspection and reference RGBA decoding capture output through a child
supervisor. Existing entry points have a 30-second default deadline. Studio preview
requests use five seconds per probe/frame operation and distinct cancellation tokens;
a new seek, project change or worker drop cancels the old request. Probe stdout is
capped at 4 MiB, frame stdout at the expected RGBA byte count, and diagnostic stderr
at 64 KiB. Mix-format audio chunks use the same supervisor with a 30-second deadline.

Cancellation/deadline/output-limit errors kill and reap the tool's direct child.
This is not a general process-tree sandbox.

## Still open

- Measure physical A/V sync (display and speakers) on approved hardware.
- Qualify the system device path on Windows and Linux, and device changes.
- Persist and evaluate the sequence's native frame rate; preview currently uses 30 fps.
- Measure drift, seek accuracy, presentation delay and dropped frames with long and
  variable-frame-rate recordings.

## Executable qualification

Run the focused acceptance gate from a checkout with FFmpeg and FFprobe:

```sh
PRISM_FFMPEG=ffmpeg PRISM_FFPROBE=ffprobe ./scripts/playback-acceptance.sh
```

It runs the `prism-audio-output` suite (exact session output, clock, pause, seek,
crossfade, shutdown, and a simulated device in real time), the real-media
mix-decoding and read-ahead tests, and Studio's continuous video decoding and
playback-tick tests. Add `PRISM_AUDIO_DEVICE_TEST=1` to include the system device
run; `PRISM_AUDIO_DRIFT_SECONDS=600` lengthens it to ten minutes.

The real-media tests are marked ignored so ordinary unit runs need no media
runtime, and the device test also needs its opt-in variable, so headless CI
never touches audio hardware.
