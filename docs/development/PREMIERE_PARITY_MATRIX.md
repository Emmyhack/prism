# Premiere familiarity and capability coverage

Baseline: 2026-11-19. Visual reference: the supplied Premiere Pro 2023 Home,
Import, Edit and Export screenshots. Functional reference: Adobe's current public
help. Prism is not yet a Premiere replacement or a production-qualified editor.

This is a capability-family inventory, not an exhaustive enumeration of every
Premiere command, effect, format or preference. Unlisted items are **unverified**,
never implicitly complete. A release-specific command/effect/format catalog and
migration acceptance suite must expand this document before a parity claim.
Adobe service integrations and proprietary project/plugin formats require separate
interoperability work; familiar behavior does not establish binary compatibility.

Status: **Available** = usable Studio path, still subject to release qualification;
**Partial** = subset or engine foundation; **Missing** = no complete native workflow;
**Integration** = separate host/service/format compatibility work. Engine tests alone
do not make a Studio workflow available. See [feature evidence](../FEATURE_STATUS.md)
and [playback acceptance](PLAYBACK_ACCEPTANCE.md).

| Area / capability | Status | Present scope and completion gate |
|---|---|---|
| Home, recent projects, new/open/save/save as | Available | Verify moved media, recovery and long sessions on supported systems. |
| Import/Edit/Export navigation | Available | Familiar workflow shell; does not imply all Premiere panels exist. |
| Project/media panel | Partial | List, thumbnail grid and Freeform views, filtering, sorting, metadata, and nested bins with rename, removal, and media assignment. The bin picker and Move to Bin menu search folder paths. Save Layout preserves the Project view, thumbnail size, list metadata columns, and each bin’s Freeform card positions, including when a bin is renamed or that rename is undone. Media colour labels (the eight marker colours) are set from the media right-click Label menu as an undoable edit, saved with the project, shown on list rows, thumbnail and Freeform cards, matched by search, and sortable with Sort by Label. Further metadata column options remain open. |
| Media Browser | Available | Browse folders, filter by name or media type, choose list or grid, and import selected files. |
| Metadata and media logging | Partial | Technical media details, XMP tags exposed by the media container, Camera/XMP/Logging metadata sets, and editable description, scene, take, notes and project-wide custom schema fields searchable across media. Your own metadata sets (named field lists kept for every project) are created, changed and deleted from the Metadata panel's Sets… editor. Write XMP Sidecar saves the logging fields, label and custom fields as a standard `.xmp` sidecar beside the media (never rewriting the media or another app's sidecar), and the XMP set shows a sidecar's properties. Importing sidecar values into the logging fields remains open. |
| Markers | Available | Sequence and clip markers support colour, comments, rename, delete and next/previous navigation. Sequence marker flags drag along the ruler, and Move to Playhead moves the selected sequence marker, or a clip marker in source time, as one undoable step. The Markers panel finds sequence and clip markers by name or comment and filters them by kind and colour. |
| Search and Sequence Index | Partial | Project media search covers names, logging fields and media intelligence: Analyse Media finds, on this computer, the words said (whisper.cpp), sound or silence, and brightness, colourfulness and main colour from sampled frames, and Find Similar Visuals lists media by look. Sequence Index navigates clips in the active sequence. Recognising objects, faces and scenes by name remains open. |
| Prism Stock | Partial | In-app Wikimedia Commons search with thumbnails and pagination, source/license links, direct download/import, saved creator/license/source metadata, and CSV attribution reports. No API key or paid service; native search/download currently requires `curl`. |
| Libraries and shared assets | Partial | Browse/import from local folders, NAS/SMB mounts and locally synced Nextcloud folders; direct HTTPS WebDAV/Nextcloud browsing and download are available with an app password. Saved libraries keep favourite folders each; app passwords can be kept in the macOS Keychain and are never written to files. Listings show whether each entry is read only, editable or shareable, and Copy Share Link creates a read-only Nextcloud link. Managing other people's access stays in Nextcloud. |
| Device ingest and spanned clips | Missing | Browse camera packages, preserve metadata and validate partial/offline imports. |
| Source and Program monitors | Available | Both offer Full/Half/Quarter playback resolution, Fit/25/50/100/200% zoom with panning, safe-margin guides, held-frame comparison and dropped-frame estimates. Source jumps to In/Out, marks ranges, inserts/overwrites/appends, exports original frames, and has a context menu for those actions and Reverse Match Frame. Program repeats marked ranges or the sequence, shows scope overlays, nudges selected clips by one frame, and has a Gang toggle that follows the clip and source time under Program's playhead in Source. |
| Arbitrary panel docking, floating windows and monitor layouts | Missing | Persist tabs, splits, floating geometry and recover inaccessible windows. |
| Panel maximize and panel focus shortcuts | Missing | Focus-specific command routing and accessible navigation required. |
| Editing/Assembly saved layouts | Available | Fixed layouts and panel sizing; not arbitrary workspace parity. |
| Native application menu and complete context menus | Partial | Standard menu bar (native on macOS) and right-click menus on clips, track headers and the empty timeline; no central catalog with enabled state for every command. |
| Searchable command launcher | Partial | Curated working commands; not complete command catalog. |
| Premiere-oriented keyboard preset | Partial | Native Edit subset, visible Keys panel, retained Prism preset; no custom keymap editor/import or complete focus-aware bindings. |
| Shortcut persistence | Available | Stored with explicit Save workspace layout; legacy saved views default to Premiere preset. |
| Selection, Razor, Slip, Slide, Rolling tools | Partial | Existing pointer/precision paths; complete modifier, selection and trim-monitor semantics need acceptance tests. |
| Ripple Edit, Rate Stretch, Track Select, Hand tools | Partial | Built and tested offscreen (B, R, A, H); not yet tried by a person on each platform. |
| Pen, Type and Zoom tools | Available | The Tools strip's Pen tool draws editable Bezier path masks on the selected clip; Type adds a title at the playhead (T shortcut); Zoom doubles timeline magnification around the clicked point. Graphics templates and the Program title editor provide further authoring. |
| Timeline zoom/pan, fit, snap and safe guides | Available | Timeline zoom/pan and snap, exact clip/marker/title target snapping, and Program safe-margin guides are implemented. Editable/custom guide sets remain open. |
| Multiple selection, marquee and selection modifiers | Partial | Shift/Ctrl/Cmd-click multiselection across tracks moves and deletes as a group; marquee (drag a box from empty timeline space, Shift/Ctrl/Cmd adds); Track Select Forward (A). Not yet tried by a person on each platform; no Alt-click to select one side of a link. |
| Clip clipboard: cut/copy/paste/paste attributes | Partial | Cut, copy, paste and paste insert of the selected clip with its linked partners, keyframes and fades, undoable; Paste Attributes (motion, keyframes, speed, audio fades). In memory only; no Remove Attributes and no Ctrl/Cmd+Alt+V shortcut. |
| Source In/Out and append | Available | Source-only marks and atomic marked-range append; comma is not append in Premiere preset. |
| Insert and Overwrite | Partial | Source Insert (,), Overwrite (.) and Append through engine commands, onto targeted tracks, plus drag from Project onto a track; tested offscreen and in the journeys. Each track header's sync-lock toggle decides whether the track ripples with these edits. |
| Sequence In/Out, Lift and Extract | Available | I/O with Program or Timeline focused, ruler and scrub-bar range, Lift (;) and Extract (') on targeted or all unlocked tracks, each one undoable step. Not yet tried by a person on each platform. |
| Track targeting and source patching | Partial | Per-track targets saved with the workspace and used by Insert, Overwrite, Lift and Extract; locked tracks are never targets. Track header source patches override Insert and Overwrite destinations per stream for the session. Sync Lock controls ripple participation. |
| Add Edit | Available | Ctrl/Cmd+K cuts every crossing clip on unlocked targeted tracks as one edit, including straddling linked partners. With no targets, it uses the selected clip or uniquely aligned pair. |
| Add Edit to All Tracks | Available | Ctrl/Cmd+Shift+K splits crossing clips on all unlocked tracks in one saved undo transaction, including muted/hidden tracks. |
| Clear and Ripple Delete | Partial | Selected clip/unique aligned pair; full selection, sync-lock and gap semantics pending. |
| Persistent Link/Unlink and grouping | Partial | Imported and appended A/V pairs are saved as link groups and edit together; Clip › Link and Unlink (Ctrl/Cmd+L) create and dissolve groups. Timeline clips display a link badge. Grouping clips on the same track remains open. |
| Track lock, visibility, mute and reorder | Available | More complete header controls, audio solo, targeting and track management remain pending. |
| Track creation/deletion, track height and channel configuration | Partial | Model/command foundations; complete native track configuration workflow pending. |
| J/K/L shuttle, reverse and variable speed | Partial | J plays backward (picture only), K stops, L plays forward, Space toggles; J or L again doubles the speed up to 8×, picture only above normal forward speed. No scrubbing audio while shuttling. |
| Frame and edit navigation | Partial | Native frame/edit/start/end commands; targeted-track and full modifier semantics pending. |
| Program Match Frame | Available | F chooses visible video beneath playhead, resolves source offset and rejects gaps. |
| Reverse Match Frame, match across sequences | Partial | Reverse Match Frame cycles through matching occurrences of the current Source time in the active sequence. Matching across sequences remains open. |
| Precision trim and trim monitor | Available | Frame-based trim/slip/slide/roll controls. Trim mode (Shift+T, Sequence › Trim Edit) shows the outgoing and incoming frames side by side in Program at the edit nearest the playhead; Out and In ripple one side, Roll moves the edit, Ctrl/⌘ ← → trim one frame and with Shift five, each one undoable step. Previous/next edit, Play Around (two seconds either side) and Esc to exit. Trimming several tracks' edits at once and dragging in the two-up remain open. |
| Speed/duration, reverse, frame hold and time remapping | Available | Clip speed 10–1000% via Clip › Speed/Duration (with ripple) and Rate Stretch; reverse and frame holds; variable-speed Time Remapping controls and its preview/export path. Dissolves touching a held clip are refused at export. |
| Multiple open sequences, nesting and subsequences | Partial | Project supports sequence records; full native active-sequence/nesting workflow pending. |
| Multicam synchronization and switching | Missing | Sync methods, angle monitor, live cuts and flattening/export. |
| Clip and sequence markers | Available | Sequence and source clip marker lists show names and timecodes. Both support comments, duration, colour, and next/previous navigation. |
| Undo/redo and History | Available | Atomic saved edits, bounded session history; cross-session edit history pending. |
| Media relinking and offline state | Available | Single-source repair; bulk relink, metadata matching and offline delivery qualification pending. |
| Proxy generation, assignment and switching | Partial | Background jobs and fingerprint checks; ingest presets and broad camera-format qualification pending. |
| Media cache and background jobs | Partial | Derived cache cleanup and supervised workers; full resource scheduling/preferences pending. |
| Playback reliability and A/V sync | Partial | Continuous decoder and audio clock foundation; device latency, long media and broad format qualification remain open. |
| Scrub audio, native device I/O and external monitoring | Missing | Low-latency playback, output routing and supported-device acceptance. |
| Mixed codecs, VFR, interlace, image sequences and stills | Partial | FFmpeg inspection/decoding foundation; explicit supported-format matrix and edge-case qualification required. |
| Sequence frame rates and timecode | Partial | Rational time and sequence-rate work; DF/NDF, mixed-rate conversion and UI/export agreement need coverage. |
| GPU acceleration and full-resolution rendering | Partial | Engine foundations are not a qualified end-to-end accelerated pipeline. |
| Effects browser and Effect Controls | Partial | 32 video effects in editor groups (Blur & Sharpen, Distort & Transform, Stylize, Masks, Colour) and Audio Effects, with search terms matching names, descriptions, groups and categories in any order, drag-to-apply, a searchable Presets category with built-in and your own presets plus portable effect files, editable clip stacks, a property filter (by words or animated only), and value, velocity and bezier ease graphs. Third-party effects remain open. |
| Motion, opacity, blend modes and compositing | Partial | Engine foundations; complete native keyframed editing plus preview/export equality pending. |
| Keyframe timeline, interpolation and easing | Partial | Hold, linear, ease in/out and custom bezier eases authored in Effect Controls (value and velocity graphs, draggable ease handles), evaluated identically in playback, export and audio gain, saved and scriptable. A dedicated timeline keyframe lane editor remains open. |
| Masks, feathering, tracking and rotoscoping | Partial | Ellipse/rectangle and multi-shape bezier path masks drawn and edited on the Program monitor, feather and expansion, keyframed shapes, forward/backward tracking with scale and rotation or planar (perspective) tracking, Refine Edge (choke, soften, contrast), Luma and Colour masks, and clips that follow a tracked mask; all export-verified. A Mask or Path Mask can instead limit the next effect to its inside (several combine), export-verified, so blurs, colour and keys apply to part of the picture. Object masks remain open. |
| Video/audio transitions | Partial | Searchable Transitions category with video Cross Dissolve, audio Fade In and Fade Out with independent removal and timeline handles to create or resize fades, and audio crossfades (Constant Power, Constant Gain, Exponential Fade) that overlap into both clips' handles in playback and export. Further video transitions (wipes, pushes, dips) remain open. |
| Lumetri-style color controls, LUTs and curves | Partial | The Colour panel edits clip-level .cube/.3dl LUTs and intensity, basic correction, tone, four curves, colour wheels, hue/saturation, secondary colour keys, match and vignette. Sections can be reset; edits are effects in the clip stack and preview/export share the render path. Dedicated colour-grading monitor, shot-to-shot clip grid and reference matching workflow remain open. |
| Color scopes | Available | Scopes panel offers histogram, waveform, vectorscope and RGB parade, with an optional Program overlay and a Colour workspace preset. They read the Program frame as Rec.709 SDR (IRE, 8-bit or 10-bit levels), HDR PQ (nits, with 203-nit reference white and a 1,000-nit limit) or HLG (percent, with the 75% reference), using BT.709 or BT.2020 luma. Every pixel is measured while paused and 65,536 are sampled during playback. The vectorscope marks 75% and 100% colour bars and the skin-tone line, and a stats line gives the peak, clipped and crushed shares, or the share over 1,000 nits. The signal is chosen by hand, not read from the clip, and the scopes measure the 8-bit decoded preview, so 10-bit detail is rounded. |
| Color Mode (new) | Partial | The Colour workspace preset opens the Colour panel, Effects browser and RGB parade with Program scope overlay. A dedicated Clip Grid, Color Controls panel, Color Monitor, Comparison View and scope HUDs remain open. |
| Color management, HDR and tone mapping | Partial | Explicit source/working/output transforms and reference-image validation required. |
| Titles, text, shapes and graphics templates | Partial | T adds a title edited in Properties (text, font, size, colour, outline, background, timing, italic, caps, underline, tracking, leading, offset and drop shadow), rendered identically in preview and export, with a Layers list, find and replace across titles and captions, and local spell check. Graphics includes built-in Name and Role and Location templates. Titles can be saved and reopened as portable templates. Properties adds up to eight rectangles and ellipses to a title (position, size, rotation, roundness, fill and stroke, layer order), drawn under its text identically in preview and export. Shape-only graphics, polygons and gradient fills remain open. |
| Captions and subtitle editing | Partial | One caption track per sequence: add, edit and delete in the Captions panel, SRT and WebVTT import, SRT export, shown in the Program preview and on the ruler, burned into exports and/or written as a sidecar .srt, and scriptable. Local speech-to-text can generate captions using a user-selected whisper.cpp model. No caption styles, multiple tracks or languages, translation, embedded captions, or draggable caption lane. |
| Transcription and text-based editing | Partial | The Text panel imports timed WebVTT and SRT transcripts as editable captions in one undoable step; local whisper.cpp transcription replaces sequence captions in one undoable step, with selectable language and model. Mark Range sets sequence In and Out from selected caption timing so existing range edits can use it. Transcript-driven clip selection and edits, automatic speaker identification and diarization remain open. |
| Audio clip and track mixers | Partial | Track Mixer: gain, pan, mute, solo, stereo width, polarity, limiter and voice-triggered ducking, plus master. Up to eight saved submix buses can be created, assigned per track, and adjusted for gain and pan; the shared mix plan applies them in playback and export. Audio Clip Mixer exposes per-clip gain, faders and playhead keyframes. Track faders offer Read, Touch, Latch and Write modes with draggable fader caps; while playing, Touch, Latch and Write record the fader continuously (Write from Play, Latch from the first touch, Touch while held and then gliding back to the existing curve), the mix follows the ride, and Stop commits each pass as one undoable edit that replaces only the written range. Recorded automation can be cleared. Each track strip has up to five insert effects (any of the eight audio effects), run on the sum of its clips before the fader in playback and export, with bypass, reorder, remove and per-setting edits; inserts are not yet keyframable. Track input recording: each strip has a record-arm button, and the Mixer's Record button captures the default input from the playhead while the sequence plays, saves the take as a WAV beside the project and overwrites it onto every armed track as one undoable edit. A track keyframe lane for editing written points, input monitoring, latency compensation and per-track input choice remain open. |
| Audio meters and loudness normalization | Partial | Master meter shows momentary, short-term and integrated LUFS, loudness range and true peak against selectable targets; sequence loudness measurement and match are available. Every audio track is measured too, after its fader and pan: each Mixer strip shows its short-term loudness, the Loudness panel can read any one track instead of the mix, and Match sets that track's fader so its integrated loudness meets the target. Multichannel metering remains open. |
| Audio gain/pan, EQ, dynamics, fades and repair | Partial | Sound panel offers manual Dialogue/Music/SFX/Ambience types, rumble reduction, EQ, compression, noise reduction and de-essing; clip effects include hum removal and reverb. Broader effect automation and AI speech enhancement remain open. |
| Audio channel mapping, buses and multichannel delivery | Partial | Routing foundations; native configuration and end-to-end channel validation pending. |
| Essential Sound-style workflows | Partial | Clip type tags, set by hand or by Auto Tag (local listening that tells dialogue, music, effects and ambience apart), and dialogue cleanup controls led by Enhance Speech (one Amount for less rumble, noise and room echo and a clearer tone, built from signal processing rather than a trained model); track ducking and Match Loudness are available elsewhere in the interface. Enhance Speech cannot rebuild speech that noise or echo has buried, as a trained model can. |
| Export workspace and queue | Partial | Typed 1080p/4K paths, preflight and job retries; complete preset/range/codec/audio/color controls pending. |
| Preview/output agreement | Partial | Must verify every supported effect, transition, transform, track and source-time mapping in exported pixels/audio. |
| Captions, metadata, timecode and multiple deliverables | Missing | Round-trip metadata, embedded/sidecar outputs and batch validation. |
| Smart rendering, preview reuse and background render | Missing | Cache invalidation, frame identity and lossless reuse qualification. |
| Project Manager / collect and consolidate | Missing | Portable media collection, trimmed handles and missing-file reports. |
| XML, AAF, EDL, OMF and project interchange | Integration | Versioned supported subsets and real round-trip fixtures; no .prproj compatibility claim. |
| After Effects / Dynamic Link / template integration | Integration | Separate compatible integration; no proprietary-host compatibility claim. |
| VST/third-party video effects and extension panels | Integration | Manifest foundation exists; actual plugin hosts, lifecycle and compatibility pending. |
| Productions, shared projects and collaboration | Integration | Ownership, locking, conflict/recovery and shared-media workflows required. |
| Autosave, recovery and project integrity | Partial | Atomic persistence/recovery foundations; interruption, disk-full and migration qualification pending. |
| Preferences, accessibility and localization | Partial | Complete settings, screen-reader/keyboard coverage and localization pending. |
| Packaging, updates, crash reports and performance | Partial | Signed distribution, supported systems and measured long-project release gates pending. |

## Execution order and acceptance

1. Stabilize playback and ensure every exposed edit survives save/reopen and undo.
2. Complete familiar edit semantics: selection/clipboard, persistent linking,
   targeting/patching/sync-lock, then Insert/Overwrite, sequence ranges and J/K/L.
3. Establish an evaluated render graph shared by preview and export before exposing
   effects, keyframes, compositing, speed changes and transitions as deliverable.
4. Deliver graphics/captions, mixing/color workflows and export/interchange coverage.
5. Qualify long projects, devices, formats, recovery, accessibility and distribution.

Each capability needs a discoverable working UI, correct disabled states, keyboard
and menu agreement, persistence, undo where applicable, failure handling and real
media acceptance evidence. A panel mockup or reserved key never closes a row.
Preserve Prism's visual identity through restrained violet accents and branding;
keep editing terminology, icon meaning and interaction conventions familiar.

## References

- [Adobe default keyboard shortcuts](https://helpx.adobe.com/premiere/desktop/get-started/keyboard-shortcuts/default-keyboard-shortcuts.html)
- [Tools and options panels](https://helpx.adobe.com/premiere/desktop/get-started/tour-the-workspace/tools-panel-and-options-panel.html)
- [Rate Stretch](https://helpx.adobe.com/premiere/desktop/edit-projects/change-clip-speed/change-clip-speed-and-duration-using-the-rate-stretch-tool.html)
- [Rolling edits](https://helpx.adobe.com/ie/premiere/desktop/edit-projects/trim-clips/perform-rolling-edits.html)
- [Export settings overview](https://helpx.adobe.com/premiere/desktop/render-and-export/export-files/overview-of-export-settings.html)
