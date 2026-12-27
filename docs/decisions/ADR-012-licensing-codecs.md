# ADR-012: Licensing and codec distribution

Status: Accepted as the review plan (Task 10, 2026-11-30). Legal review is
still required before any distribution; nothing here is a distribution claim or
legal advice. Project code is Apache-2.0.

## How Prism touches FFmpeg

- **Separate executables only, on every shipped path.** Prism runs `ffmpeg` and
  `ffprobe` as child processes (supervised, with deadlines) and exchanges data
  over pipes and temporary files. It does not link the FFmpeg libraries.
  `ffplay` is no longer used: playback audio is Prism's own mixer on `cpal`.
- **Optional library linking is off by default.** `prism-playback`'s
  `library-decoder-spike` feature links `ffmpeg-next` 9.1.0 /
  `ffmpeg-sys-next` (dynamic `libav*`). It is not enabled in any shipped build
  and must stay off until reviewed.
- **Tool resolution.** `PRISM_FFMPEG` / `PRISM_FFPROBE`, then audited tools
  packaged beside the executable (or in the macOS bundle's
  `Contents/Resources/bin`), then `PATH`. Packaging embeds tools only from an
  explicitly audited `PRISM_CODEC_DIR`; by default no FFmpeg binary ships.

## Inventory

Codecs and formats actually invoked by shipped code paths:

| Use | FFmpeg component | Where | FFmpeg license of component | Review needed |
| --- | --- | --- | --- | --- |
| H.264 encode (all export presets, Studio proxies) | first available of `libx264`, `h264_videotoolbox`, `h264_mf`, `libopenh264` (`prism_media::detect_h264_encoder`; `PRISM_H264_ENCODER` forces one) | `prism-export` exports, Studio proxy profile | `libx264` is **GPL-2.0-or-later** (needs `--enable-gpl`); the others work in an LGPL build (OpenH264 itself is BSD-2-Clause) | Copyleft only if `libx264` ships; H.264/AVC patent pool licensing (Via LA) for encoders in each market; OS encoders are licensed through the platform, OpenH264 patent coverage only with Cisco's prebuilt binary |
| AAC encode (exports, proxies) | native `aac` | export, proxies | LGPL-2.1 | AAC patent pool licensing (Via LA) per market |
| MP4 mux | `mp4`/`mov` muxer, `+faststart` | export, proxies | LGPL-2.1 | None expected beyond notices |
| Raw PCM in/out | `f32le`, `pcm_s16le`, `rawvideo`, PAM images | mix audio, analysis, thumbnails, title layers | LGPL-2.1 | None expected |
| Decode of user media | every decoder present in the shipped build (typically H.264, HEVC, ProRes, AAC, MP3, AC-3/E-AC-3, Opus, VP9, AV1) | probe, preview, waveforms, mix decoding, export inputs | LGPL-2.1 (or GPL if the build enables GPL components) | Decoder patent exposure (H.264, HEVC, AAC, AC-3/E-AC-3) per market; HEVC has several pools (Access Advance, Via LA) |
| Video filters | `scale`, `pad`, `crop`, `format`, `fps`, `setpts`, `trim`, `overlay`, `rotate`, `colorchannelmixer`, `xfade`, `concat`, `color` (lavfi) | export compositing, preview | LGPL-2.1 | None expected |
| Effect filters | colour and look effects (`lutyuv`, `lutrgb`, `hue`, `exposure`, `colortemperature`, `curves`, `lut3d`, `colorkey`, `chromakey`, `gblur`, `unsharp`, `vignette`, `edgedetect`, `convolution`, `lenscorrection`, `drawbox` and others); the corner pin through `geq` | clip effects in preview and export | LGPL-2.1. `eq` and `perspective`, which are GPL-only, were replaced by `lutyuv` and `geq` with identical output (#539). `crates/prism-render/tests/no_gpl_filters.rs` fails if shipped code names any GPL-only filter | None expected |
| Audio filters | `aresample`, `aformat`, `pan`, `atrim`, `asetpts`, `anullsrc`, `volume`, `concat` | mix decoding, legacy filter builder | LGPL-2.1 | None expected |
| Analysis filters | `silencedetect`, `ebur128` | Podcast Cleanup recipe | LGPL-2.1 | None expected |
| Probe | `ffprobe` JSON | import, catalog | LGPL-2.1 | None expected |

Named by the export codec-policy model but **not invoked by any shipped export
path today**: `libx265` (GPL; HEVC pools), `prores_ks` (LGPL; ProRes is an
Apple trademark and format, review naming and patents), `libvpx-vp9`
(BSD-3-Clause, royalty-free intent), `libaom-av1` (BSD-2-Clause plus the AOM
patent licence), `libopus` (BSD-3-Clause), `pcm_s24le` (LGPL). Each needs the
same row-level review before a path ships that uses it.

Test-only generators (`testsrc`, `sine`, `aevalsrc`) run only in tests.

The developer machine's Homebrew FFmpeg 9.0.2 reports
`--enable-gpl --enable-version3 --enable-libx264 --enable-libx265 ...`, i.e. a
GPLv3 build. It is suitable for development and testing, not as a shipped
binary without the decisions below.

## Rust and bundled dependencies

| Component | Licence | Obligation / decision |
| --- | --- | --- |
| egui 0.35 / eframe 0.35 (UI toolkit), resvg 0.48 (icons) | MIT OR Apache-2.0; resvg Apache-2.0 OR MIT | Resolved (ADR-015): Slint was removed, so its Royalty-free licence's "Made with Slint" attribution no longer applies. These licences need only their texts in the third-party notices; nothing is shown in the product. egui's bundled fonts are not built; Studio uses Inter (OFL-1.1). |
| `cpal` 0.18 and platform crates (`coreaudio-rs`, `objc2-*`, `alsa` on Linux) | Apache-2.0 / MIT / Zlib / BSD | Notices. Linux links the system `libasound` (LGPL-2.1) dynamically. |
| `rusqlite` with bundled SQLite | MIT; SQLite public domain | Notices. |
| ICU4X crates (`icu_*`, `fixed_decimal`, ...) | Unicode-3.0 | Include the Unicode licence text. |
| `r-efi` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | Use under MIT/Apache-2.0. |
| `clipboard-win`, `error-code` | BSL-1.0 | Notices. |
| Remaining crates | MIT, Apache-2.0, BSD, ISC, Zlib, CC0 | Notices via `tools/license-inventory` from `Cargo.lock`. |
| Inter, Montserrat, Oswald, Merriweather and JetBrains Mono fonts (`assets/fonts`, regular and bold, embedded in the title renderer; Merriweather added in #578 with the others) | SIL OFL-1.1 | Ship each family's `OFL-<family>.txt`; the fonts are unmodified, so Merriweather's Reserved Font Name is not affected. Text rendered into exported video is not restricted by the OFL. |
| UI icons (`assets/icons`) | Original Prism artwork | Confirm no third-party (including Adobe) artwork or trade dress is copied; the README cites Premiere screenshots as visual references only. |
| Brand logo (`assets/brand`) | Supplied by the project owner | Confirm ownership and trademark clearance. |
| Recipe runtimes (Python, Node) if shipped in a runtime bundle | PSF-2.0; Node MIT plus bundled OpenSSL (Apache-2.0), ICU (Unicode-3.0), libuv (MIT) and others | Notices for exactly the bundled runtime versions. |

## Packaging decisions

1. **No GPL or nonfree component may be distributed with Prism until legal
   approves one of the paths below.** Today the shipped export and proxy paths
   require `libx264`, so a compliant distributable FFmpeg does not yet exist.
   Resolving this is a product decision, still open for legal sign-off.
   Option (a) is now supported in code (2026-11-30): export and proxies pick
   the first available of `libx264`, `h264_videotoolbox`, `h264_mf` and
   `libopenh264`, so an LGPL FFmpeg with a platform encoder works, and
   `libx264` is still preferred where present so existing quality gates hold.
   A real-media test exports the same sequence with `libx264` and
   VideoToolbox (mean pixel difference 0.37). Shipping still needs the
   chosen option approved:
   - **(a) LGPL FFmpeg plus OS encoders (proposed).** Ship FFmpeg configured
     without `--enable-gpl`, `--enable-nonfree` or `--enable-version3`, and
     encode H.264 with the platform encoder (`h264_videotoolbox` on macOS,
     `h264_mf` on Windows, VA-API on Linux) or `libopenh264` (BSD, with
     Cisco's binary patent coverage only when Cisco's prebuilt library is
     used). Requires code changes: export and proxy encoder selection by
     runtime capability instead of a fixed `libx264`, plus new quality gates.
   - **(b) GPL FFmpeg as a separate, replaceable executable.** Prism only runs
     it as a subprocess, which may count as aggregation rather than a derived
     work; legal must confirm. Obligations would include shipping the GPL
     text, the exact FFmpeg source and build scripts, and keeping the binary
     replaceable (`PRISM_FFMPEG`).
   - **(c) Bring your own FFmpeg.** Ship no FFmpeg; users point Prism at
     their own tools. Smallest distribution scope, weakest user experience.
2. **FFmpeg stays a separate executable.** The `library-decoder-spike` feature
   remains off in every distributed build until this ADR is revisited.
3. **No `ffplay`** is packaged (packaging scripts no longer copy it).
4. **Codec presence is discovered at runtime** (`ffmpeg -encoders`,
   `-decoders`), never inferred from container support, and export refuses an
   encoder the configured binary lacks (`scripts/release-check.sh` requires
   an approved H.264 encoder, `aac` and `mp4`).
5. **Notices and SBOM are generated, not hand-written**, from `Cargo.lock`
   (`tools/license-inventory`) plus the audited native components.

## Release review checklist

Complete for every release candidate and platform; attach the evidence to the
release record. A failed item blocks distribution.

FFmpeg binaries (each shipped `ffmpeg`/`ffprobe`):

- [ ] Record `ffmpeg -version` and `ffmpeg -buildconf` verbatim.
- [ ] Confirm the configure line matches the approved decision 1 option
      (for (a): no `--enable-gpl`, `--enable-nonfree`, `--enable-version3`).
- [ ] Confirm which H.264 encoder Prism selects with the shipped binary
      (Studio's media status names a missing one; `PRISM_H264_ENCODER`
      forces a choice) and run the export gates with it.
- [ ] Record `ffmpeg -encoders`, `-decoders`, `-muxers`, `-filters`; confirm
      every component in the Inventory tables is present and approved, and that
      no unapproved encoder is reachable from a shipped export preset.
- [ ] Provide the exact FFmpeg source, configure line and build scripts
      (LGPL/GPL corresponding source), and the licence texts.
- [ ] Confirm the binary is user-replaceable (`PRISM_FFMPEG`, `PRISM_FFPROBE`)
      and document how.
- [ ] Confirm `library-decoder-spike` is disabled (`cargo tree -e features`).

Patents and trademarks (per target market):

- [ ] H.264 encode and decode: pool licensing position decided.
- [ ] AAC encode and decode: pool licensing position decided.
- [ ] HEVC, AC-3/E-AC-3 and other decoders present in the build: position
      decided or decoders removed from the build.
- [ ] Codec and format names shown in the UI (H.264, AAC, ProRes, Dolby, ...)
      reviewed for trademark use.

Rust and assets:

- [x] Slint removed (ADR-015); no UI-toolkit attribution is required.
- [ ] Third-party notices regenerated from the release `Cargo.lock`
      (`cargo run --locked -p prism-license-inventory -- <notices file>`) and shipped.
- [ ] Unicode-3.0, OFL-1.1 (Inter, Montserrat, Oswald, Merriweather, JetBrains Mono), BSL-1.0 and Zlib texts included.
- [ ] Icons and brand assets confirmed original or licensed.
- [ ] Bundled Python/Node runtime licences included (if a runtime bundle ships).
- [ ] SBOM produced for the exact artifact.

Statements:

- [ ] No marketing, store listing or documentation states codec support or
      licensing status beyond what legal approved for that market.

## Consequences

The plan is concrete, but distribution remains blocked on decision 1. Until then Prism is a development build that uses the
developer's own FFmpeg.
