# Development setup

Prism pins Rust 1.94.1. Install it through rustup with rustfmt and Clippy, then
run the commands in the root README. Xcode command-line tools are required on
macOS. Phase 1 media work will add a reproducible FFmpeg configuration after the
license matrix is approved; installing an arbitrary FFmpeg package is not proof
that Prism can distribute its enabled codecs.

Environment discovery on 2026-11-03 found macOS 26.6.2 on arm64 with Apple
Clang 21, CMake 4.4.3, Node 26.6.0, and Python 3.14.7. Rust, pkg-config, FFmpeg,
and ffprobe were absent.

Studio resolves media tools in this order: explicit `PRISM_FFMPEG` and
`PRISM_FFPROBE` paths; audited tools beside the executable
in portable Linux/Windows packages; audited tools embedded under the macOS
bundle's `Contents/Resources/bin`; then the process `PATH`. Finder-launched
builds should not rely on a developer shell's Homebrew path. Packaging accepts
an audited tool directory through `PRISM_CODEC_DIR`; legal and codec-feature
review remains mandatory before distributing those binaries. Audio plays
through the system device with `cpal` (on Linux this needs ALSA development
headers, for example `libasound2-dev`); set `PRISM_AUDIO_OUTPUT=simulated` to
play silently on a simulated device instead.

Transcribe (Text and Captions panels) runs whisper.cpp's `whisper-cli` on
this machine. Studio finds it through `PRISM_WHISPER`, beside the executable or
in the macOS bundle like the media tools, then `/opt/homebrew/bin` and
`/usr/local/bin`, then `PATH`. On macOS, `brew install whisper-cpp` installs
it. Recognition needs a ggml model file chosen in Studio on first use, or set
with `PRISM_WHISPER_MODEL`. Models are published by the whisper.cpp project,
for example `ggml-base.bin` (multilingual) or `ggml-base.en.bin` (English).
Prism never downloads a model itself. The real-media test
`crates/prism-export/tests/transcription.rs` runs when `PRISM_WHISPER` and
`PRISM_WHISPER_MODEL` are set and the macOS `say` command can speak its test
sentence; otherwise it reports that it skipped.

Run `scripts/package-macos.sh`, `scripts/package-linux.sh`, or
`scripts/package-windows.ps1` for a platform-native portable release archive.
Every package includes Studio, the CLI, branding, dependency metadata, and
third-party notices. CI builds and smoke-tests all three archive formats.
