#!/bin/sh
# Generates stand-in media for the five dogfood projects (docs/development/DOGFOOD.md).
# Real footage is better; these clips exercise the mechanics.
# Usage: scripts/dogfood-media.sh <output-folder>
set -eu

out=${1:?usage: scripts/dogfood-media.sh <output-folder>}
ffmpeg_bin=${PRISM_FFMPEG:-ffmpeg}
mkdir -p "$out"

gen() {
    name=$1
    shift
    echo "dogfood-media: $name"
    "$ffmpeg_bin" -v error -y "$@" "$out/$name"
}

# Speech-like audio: a voiced tone whose loudness pulses like syllables,
# with real pauses. $1 = pitch in Hz, $2 = seconds, $3 = phase offset.
voice() {
    echo "aevalsrc='0.3*sin(2*PI*$1*t)*(0.5+0.5*sin(2*PI*3*t+$3))*gt(sin(2*PI*0.15*t+$3),-0.4)':s=48000:d=$2"
}

# 1. Talking head: H.264 main take, H.265 intro and outro.
gen talking-head-main.mp4 -f lavfi -i "testsrc2=size=1920x1080:rate=30:duration=180" \
    -f lavfi -i "$(voice 140 180 0)" -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest
gen talking-head-intro.mp4 -f lavfi -i "smptehdbars=size=1920x1080:rate=30:duration=6" \
    -f lavfi -i "sine=frequency=523:sample_rate=48000:duration=6" \
    -c:v libx265 -tag:v hvc1 -pix_fmt yuv420p -c:a aac -shortest
gen talking-head-outro.mp4 -f lavfi -i "smptebars=size=1920x1080:rate=30:duration=6" \
    -f lavfi -i "sine=frequency=392:sample_rate=48000:duration=6" \
    -c:v libx265 -tag:v hvc1 -pix_fmt yuv420p -c:a aac -shortest

# 2. Podcast: two speakers, ten minutes, different pitch, level and pauses.
gen podcast-host.wav -f lavfi -i "$(voice 120 600 0)"
gen podcast-guest.wav -f lavfi -i "$(voice 210 600 2.5)" -af volume=0.4

# 3. Vertical short: landscape source to reframe.
gen short-source.mp4 -f lavfi -i "mandelbrot=size=1920x1080:rate=30" \
    -f lavfi -i "$(voice 160 60 1)" -t 60 -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest

# 4. Tutorial: screen-like 1440p clip, separate voice-over, a logo PNG.
gen tutorial-screen.mp4 -f lavfi -i "testsrc=size=2560x1440:rate=30:duration=300" \
    -c:v libx264 -pix_fmt yuv420p
gen tutorial-voiceover.wav -f lavfi -i "$(voice 150 300 0.7)"
gen logo.png -f lavfi -i "color=c=orange:size=640x360:duration=1" -frames:v 1

# 5. Montage: short clips, stills and a 120 bpm music bed.
for index in 1 2 3 4 5 6; do
    gen "montage-clip-$index.mp4" -f lavfi \
        -i "testsrc2=size=1920x1080:rate=30:duration=4,hue=h=$((index * 50))" \
        -c:v libx264 -pix_fmt yuv420p
done
for index in 1 2 3; do
    gen "montage-photo-$index.jpg" -f lavfi \
        -i "color=c=0x$((index * 3))0$((index * 2))080:size=1920x1080:duration=1" -frames:v 1
done
gen montage-music.wav -f lavfi \
    -i "aevalsrc='0.25*sin(2*PI*220*t)+0.5*exp(-20*mod(t,0.5))*sin(2*PI*60*t)':s=48000:d=120"

echo "dogfood-media: done in $out"
