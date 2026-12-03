# ADR-015: Replace Slint with egui

Status: Done (2026-12-03). Supersedes ADR-001's choice of Slint.

## Context

Slint is offered under GPL-3.0, its Royalty-free 2.0 licence or a paid
commercial licence. Prism is Apache-2.0, so ADR-012 proposed the Royalty-free
licence, whose terms require a visible "Made with Slint" attribution; Studio
showed Slint's `AboutSlint` widget on Home to meet them. The project owner does
not want any third-party tag in the product, and did not want to relicense
Studio under GPL-3.0 or buy a commercial licence.

## Decision

Studio's interface moves to egui with eframe (0.35, the newest release that
builds on the pinned Rust 1.94), licensed MIT OR Apache-2.0. Neither licence
asks for anything to be shown in the application; like every other dependency,
their licence texts go in the shipped third-party notices (ADR-012). egui's
bundled default fonts are turned off and Studio uses its own Inter (OFL-1.1),
so no extra font licences are added. This is an explicit exception to the "no
new dependencies" rule.

The domain crates already avoid the toolkit (ADR-001), and `desktop.rs` holds
Studio's toolkit-neutral workspace model. The port proceeds in stages, one PR
each, keeping Studio working on `main` throughout:

1. A seam: the runtime builds lists, images and timers only through
   `native_ui/toolkit.rs`.
2. A toolkit-free `PrismStudio` state type with the same properties and
   callbacks as the Slint component, and an eframe window behind the
   `egui-ui` cargo feature.
3. Screens ported one at a time (Home, menus and panel layout, Project panel,
   Source and Program monitors, Timeline, Effect Controls, Mixer, Export,
   dialogs), with their offscreen tests moved to an egui headless harness.
4. egui becomes the default; Slint, the `.slint` files and the attribution
   are removed, and ADR-012's Slint row is closed.

## Progress

- Stage 1 (seam): done.
- Stage 2 (state and shell): `native_ui/egui_state.rs` is generated from the
  Slint files by `tools/slint-state/generate.py` (rerun after changing the
  root component's properties, callbacks or structs) and `toolkit_plain.rs`
  holds plain list, string, image and window types. `cargo run -p
  prism-studio --no-default-features --features egui-ui` opens the egui
  window with the workspace bar, the recent-projects list on Home and the
  status line; other workspaces show a placeholder. Tests that drive the
  Slint offscreen window build only in the Slint build until stage 3 moves
  them.

- Stage 3, Home (done): the header (Prism mark, Home, Import / Edit /
  Export tabs, project name, Commands, Workspaces menu, Progress) and Home
  (New, Open, Continue, autosave recovery, the filterable recent table) are
  drawn in egui as in Slint, with Studio's SVG icons rasterized by resvg
  (already shipped inside Slint) and no attribution. The window's keyboard
  handling is ported. `egui_ui/offscreen.rs` renders the interface into a
  wgpu texture with no window, so tests click real pointer positions and
  check pixels (`PRISM_UI_SNAPSHOTS` saves `<name>-egui.ppm`), as the Slint
  software renderer allowed.
- Stage 3, Import (done): sources, the media grid (thumbnails uploaded once
  as textures and freed when no longer held, selection, the media
  right-click menu, sort, filter and search) and import settings, as in
  Slint. The grid is shared with the Project panel to come.
- Stage 3, Export and the status line (done): destinations, Media File
  settings (destination, presets, caption options, summaries, preflight),
  the preview with range, progress, error and Cancel / Retry / Clear Job /
  Export; the status line shows hover help, feedback (with Dismiss) or the
  project summary, and export progress.
- Stage 3, overlays (done): Commands (search with focus on open, Up/Down,
  Return, click, backdrop and Esc close), Clip Speed / Duration (Return in
  either field applies; typing in Duration makes it decide the speed) and
  Paste Attributes (OK only with something ticked; Return applies), each
  over a dimmed backdrop as in Slint.
- Stage 3, Edit layout and Source monitor (done): the Editing and Assembly
  geometry, panel groups (tabs that shrink when narrow, focus outline), the
  monitor splitter, and the Source monitor (frame, timecodes, scrub bar
  with In/Out and clip markers, transport). Program, the Project panel,
  Effect Controls, the Mixer, Scopes, Shortcuts, Tools, the Timeline and the
  meters show placeholders in their groups until their own PRs. Timecodes
  use Inter until a monospace face is chosen (Slint used the system one).
- Stage 3, Effect Controls (done): Clip, Title and Source sections;
  twirl-down groups with fx badges and reset; violet value fields that apply
  on Return or when they lose focus after an edit; frame nudges; Motion,
  Opacity, Crop, the effect stack, Volume and the waveform; Time, Keyframes,
  Clip, Linked Audio and Video, Precision Edits; title text, appearance and
  time; the source range and media and proxies.
- Stage 3, Mixer, Scopes and Keyboard Shortcuts (done): mixer strips (pan,
  mute, solo, centre, ±1 dB, gain, meters with peak hold) and the mix strip;
  histogram, waveform and vectorscope with the Program overlay toggle; the
  keyboard layout choice and shortcut search. Meters and the scope plot are
  shared painters for the Program monitor and Audio Meters to come.
- Stage 3, Program monitor (done): the composed frame, safe margins, the
  scope overlay (click to change), timecode and duration, the sequence
  scrub bar with In/Out, and the transport.
- Stage 3, Project group (done): Project media (search, filter, sort,
  thumbnails, uses, the media menu, Find in Timeline, Import), Markers with
  clip markers and renaming, Captions with editing and SRT, the Effects
  browser, Info, History with undo and redo, and Progress. Dragging media
  onto the timeline comes with the Timeline. The offscreen renderer now
  advances egui's clock 1/60 s per frame, so double-clicks work in tests.
- Stage 3, Tools, Timeline and Audio Meters (done): the tool strip; track
  headers (lock, targeting, output or mute/solo, sync lock, level meter,
  right-click menu); the ruler (timecodes, In/Out range, ticks, captions,
  markers, click or drag to seek); lanes with clips (waveforms, clip
  markers), transitions and the playhead; clicking, Selection-tool box
  select, move with a landing outline, moving between tracks, edge trims,
  every edit tool's drag, the Razor, Track Select Forward, the Hand tool,
  clip and lane right-click menus; dragging media from the Project panel
  onto a track; the scroll bar with zoom; the stereo meters (click for the
  Mixer). Every scroll area has its own id.
- Stage 3, menu bar (done): File, Edit, Clip, Sequence, Markers, Playback,
  View, Window and Help with every Slint item, its enabled state and ticks.
  egui draws it in the window, above the header, on every platform; Slint
  used the native menu bar on macOS. A native macOS menu would need another
  dependency and is not planned. Animations are off, as in Slint.
- Stage 4 (done): egui is Studio's only interface. Slint, its `.slint`
  files, the build script, the state generator and the "Made with Slint"
  attribution are removed; `egui_state.rs` is maintained by hand. Every
  Studio test, including the offscreen workspace test and the five
  real-media journeys, drives the egui interface through
  `egui_ui/test_window.rs`: real pointer and key events, positions taken
  from a per-frame layout probe rather than fixed coordinates. Commands'
  search keeps focus on Tab, and the Hand tool pans over clips, as before.

## Consequences

Since stage 4 Studio has no Slint code and shows no attribution. The visual design (graphite panels, one violet accent) and the
familiar layout carry over; layout written declaratively in `.slint` becomes
immediate-mode Rust. egui's accessibility goes through AccessKit, as Slint's
did.
