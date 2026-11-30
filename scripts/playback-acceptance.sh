#!/bin/sh
set -eu

workspace=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$workspace"

cargo_bin=${CARGO:-cargo}
ffmpeg_bin=${PRISM_FFMPEG:-ffmpeg}
ffprobe_bin=${PRISM_FFPROBE:-ffprobe}

"$ffmpeg_bin" -version >/dev/null
"$ffprobe_bin" -version >/dev/null

run() {
    echo "playback-acceptance: $*"
    PRISM_FFMPEG="$ffmpeg_bin" \
    PRISM_FFPROBE="$ffprobe_bin" \
    PRISM_TEST_FFMPEG=1 \
        "$cargo_bin" test --locked "$@"
}

# Native audio output: sample-exact session output, the audio master clock,
# pause, seek and plan crossfades, and a simulated device in real time.
run -p prism-audio-output
# Mix-format decoding and read-ahead buffers against real FFmpeg.
run -p prism-media --test mix_audio -- --ignored
run -p prism-playback --test audio_buffers_media -- --ignored
# Task 8 done condition: three sources in sync with the video frame clock,
# and the playback mix equal to the exported mix (bit-exact before encoding).
run -p prism-audio-output --test done_condition -- --ignored --nocapture
# Studio picture playback.
run -p prism-studio --all-targets continuous_decode_reuses_process_and_stops_it -- --ignored
run -p prism-studio --all-targets real_video_frames_complete_under_repeated_playback_ticks -- --ignored
# Opt-in: latency and drift on the system audio device.
if [ "${PRISM_AUDIO_DEVICE_TEST:-}" = "1" ]; then
    run -p prism-audio-output --test device -- --ignored --nocapture
fi

echo "playback-acceptance: all playback qualification gates passed"
