# Supported formats

Prism reads media through the configured FFmpeg (`PRISM_FFMPEG`,
`PRISM_FFPROBE`). In principle it can open anything that FFmpeg decodes.
This page lists what has been **qualified**: checked end to end by
`crates/prism-export/tests/source_formats.rs` (#620).

## How a format is qualified

For each format, the test makes a two-second source with the configured
FFmpeg: a solid colour (RGB 64, 128, 192) and a quiet 1 kHz stereo tone
at 48 kHz. Then it:

1. **Inspects the source.** The length must read two seconds (±0.15 s).
   The frame size must be right. A sound stream must be found, and audio
   files must show no picture.
2. **Edits it.** The source is imported and placed on a sequence: on a
   video and an audio track, or on an audio track alone. The sequence is
   320×180.
3. **Exports it** to H.264 and AAC, and checks the export:
   - **Length:** two seconds (±0.1 s).
   - **Colour:** the centre pixel one second in must be within 12 of the
     source's colour on each channel.
   - **Loudness:** the source's loudness less 3 dB, within 0.75 dB. A
     centre-panned track mixes 3 dB down (the pan law).

If the local FFmpeg lacks a format's encoder, the test can't make that
source. It skips the format and names it, rather than failing.

Run it with:

```sh
PRISM_FFMPEG=… PRISM_FFPROBE=… cargo test -p prism-export \
  --test source_formats -- --ignored --nocapture
```

## Qualified formats

Results with FFmpeg 9.1 (Homebrew, macOS, arm64), 2026-12-27. All passed.

| Format | Container | Picture | Sound | Read colour | Export loudness |
| --- | --- | --- | --- | --- | --- |
| H.264 and AAC | MP4 | 320×180, 30 fps (also checked at 1280×720) | AAC | 62, 127, 192 | −38.1 LUFS |
| H.265 (hvc1) and AAC | MOV | 320×180, 30 fps | AAC | 62, 127, 192 | −38.1 LUFS |
| ProRes 422 HQ and 24-bit PCM | MOV | 320×180, 24 fps, 10-bit 4:2:2 | PCM 24-bit | 61, 126, 190 | −38.1 LUFS |
| DNxHR HQ and 24-bit PCM | MXF | 1280×720, 25 fps, 4:2:2 | PCM 24-bit | 53, 122, 193 † | −38.1 LUFS |
| MPEG-2 and MP2 | MPEG-TS | 320×180, 25 fps | MP2 | 62, 127, 192 | −38.0 LUFS |
| VP9 and Opus | WebM | 320×180, 30 fps | Opus | 62, 127, 192 | −38.1 LUFS |
| AV1 (SVT-AV1) and Opus | Matroska | 320×180, 30 fps | Opus | 62, 127, 192 | −38.1 LUFS |
| Motion JPEG and 16-bit PCM | AVI | 320×180, 30 fps, full range | PCM 16-bit | 63, 129, 191 | −38.1 LUFS |
| DV (PAL) and 16-bit PCM | DV | 720×576, 25 fps | PCM 16-bit | 62, 127, 192 | −38.1 LUFS |
| FFV1 and FLAC | Matroska | 320×180, 30 fps | FLAC | 62, 127, 192 | −38.1 LUFS |
| 24-bit PCM | WAV | — | PCM 24-bit | — | −38.1 LUFS |
| 16-bit PCM (big-endian) | AIFF | — | PCM 16-bit | — | −38.1 LUFS |
| FLAC | FLAC | — | FLAC | — | −38.1 LUFS |
| MP3 | MP3 | — | MP3 192 kb/s | — | −38.3 LUFS |
| AAC | M4A | — | AAC | — | −38.1 LUFS |
| Apple Lossless | M4A | — | ALAC | — | −38.1 LUFS |
| Opus | Ogg | — | Opus | — | −38.1 LUFS |

The sources measure −35.0 LUFS (MP3 −35.3), so every export is the
expected 3 dB down.

† DNxHR's coding shifts this colour. FFmpeg alone decodes the same file
as 55, 124, 195. Prism matches that within 2 per channel.

Other qualified inputs, each with tests of its own:

- **Image sequences and stills:** `docs/QUESTIONS.md`, "Image sequences
  (#507, part 2)".
- **Variable frame rate:** detected and conformed. See "Variable frame
  rate (#507, part 1)".
- **Camera cards:** Sony XAVC and XDCAM, AVCHD, Canon XF, GoPro and
  DCIM folders, with split recordings joined. See "Camera card ingest (#595)".

Export formats are listed in `docs/QUESTIONS.md`, "Export formats",
"DNxHR export", "AV1 and ProRes 4444 export (#638)" and "Transparency in
ProRes 4444 exports (#648)", and checked by
`crates/prism-export/tests/export_formats.rs`.

## Not qualified

These may open, because FFmpeg decodes them, but nothing has checked
them:

- **Camera raw:** ARRIRAW, REDCODE, Blackmagic RAW, ProRes RAW and
  CinemaDNG; also Panasonic P2 card folders. FFmpeg can't write them, and only some can be decoded.
- **Overriding field order.** Interlaced sources are deinterlaced from the
  field order the file declares (`docs/QUESTIONS.md`, "Interlaced
  sources (#624)", tested by `crates/prism-export/tests/interlaced.rs`).
  A file that declares the wrong order can't yet be corrected.
- **HDR** (PQ and HLG) and wide-gamut sources.
- **Alpha in sources:** ProRes 4444 and PNG sequences with transparency,
  beyond the image-sequence tests.
- **Long or very large files:** these checks last two seconds; see
  `docs/PERFORMANCE_BASELINES.md`.
- **Formats this FFmpeg cannot encode,** which a build without that
  encoder skips.
