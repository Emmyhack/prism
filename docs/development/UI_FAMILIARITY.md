# Studio interface: the classic editing layout

Editors move between professional editing tools with little retraining because
those tools share one visual grammar. Studio now follows one established
layout closely, so a new user's hands and eyes already know where things are:
the classic arrangement shown in the reference screenshots and interface study
in `docs/research/` (Home, Import, Edit and Export). This page records what
Studio copies, what it deliberately does not, and the evidence.

Prism copies layout, panel arrangement, proportions, labels and
interaction conventions, and keeps its own graphite and violet colours. It
does not copy another product's logo, icons,
fonts, artwork or trademarked panel names: Prism's icons are its own
(`assets/icons/README.md`), and the colour-analysis panel is called Scopes.

## Layout

| Area | Studio |
|---|---|
| Header | Prism mark, Home, then Import, Edit and Export as text tabs (the current one bold and underlined); the project name centred; Commands, Workspaces and Progress buttons at the right. The menus (File, Edit, Clip, Sequence, Markers, Playback, View, Window, Help) are in the system menu bar on macOS and above the header elsewhere. |
| Panels | Graphite panels on a darker gutter (Prism's own colours, violet accent), grouped with text tabs. The group that last took a click has a violet outline and a violet front tab. Tabs shrink and elide in narrow groups; the front tab keeps its full name. |
| Edit, top row | Left: a group with **Source**, **Effect Controls**, **Audio Track Mixer** and **Scopes** (and **Keyboard Shortcuts** while open). Right: **Program**. Each monitor shows the current time in violet at the left, the duration at the right, a scrub bar, and a centred button row. |
| Edit, bottom row | **Project** group (Project, Markers, Info, History, Progress), a vertical **Tools** strip, the **Timeline**, and **Audio Meters** (left and right channels) at the right edge. |
| Assembly | Window › Workspaces › Assembly, or the header's Workspaces button, gives the Project group the full height at the left. |
| Source buttons | Mark In, Mark Out, Clear In and Out, then Insert, Overwrite and Append. |
| Program buttons | Add Marker, Mark In, Mark Out; Go to Previous Edit, Step Back, Play/Stop, Step Forward, Go to Next Edit; Lift, Extract, Export Frame, Safe Margins. The marked sequence range shows on the Program scrub bar and the timeline ruler. |
| Effect Controls | A list of twirl-down effects with fx badges (Motion with Reset, Opacity, Crop for video; Volume for audio), plus Time, Keyframes, Clip, Linked Audio and Video, and Precision Edits. Values are violet numbers that apply on Return or when the field loses focus. Clip / Title / Source sub-tabs cover titles and source footage. |
| Audio Track Mixer | One vertical strip per audio track: pan, M / S / C, a meter with ±1 dB steps, the gain in dB and the track name; a Mix strip at the right. |
| Timeline | Large violet playhead timecode over the track headers, with Snap, Add Marker and Zoom to Sequence below it; a ruler with ticks, green markers and a violet playhead head. Headers: lock, the track name as the targeting toggle, filled when targeted (V1, A1…), then eye for video or M / S for audio, then the sync-lock button (on, in violet, by default). Video tracks stack above V1, audio below, with a divider. Violet video clips and green audio clips with waveforms. A scroll bar with zoom buttons at its ends. |
| Tools | Selection, Track Select Forward (A), Trim, Ripple Edit (B), Rolling Edit, Razor, Slip, Slide, Hand (H), in that order. |
| Project panel | Search, a media filter, a Name / Uses list with a label colour chip and thumbnail per item, item count and Find / Import buttons in the footer. Click the column header to sort. |
| Right-click menus | Timeline clips, media items and track headers, acting on the item clicked. |
| Home | New project (violet) and Open project at the left; Welcome, the open project, any recovery, and a Recent table (Name, Location, Missing) with a filter field. File › Open Recent shows the same list. |
| Import | Sources at the left, a thumbnail grid with sort, filter and search, Import settings at the right, and Browse / Continue to Edit at the bottom. |
| Export | Destinations at the left (Media File), settings in the middle (file name and location, preset, format, video, audio, summary), a preview at the right with the range, duration and a violet Export button. |
| Keyboard | The standard layout (the keys most editors share) is the default; the Prism layout remains. |

## What stays Prism

- The Prism mark and name.
- **Command palette** (⌘/Ctrl ⇧ P), from the header's search button and View.
- **Recipes and scripting**, from the CLI and SDKs.
- **Exact timing**: fractions such as 3/2 anywhere a time is typed.
- **History** of every reversible step, in the Project group.

## Not provided

These are features of the reference layout that Prism does not have yet, so
the interface does not pretend to have them: panel menus (≡) and free docking,
floating and maximised panels; a Media Browser (Import uses the system file
picker); the Pen tool; and
faster J/L shuttle speeds (J plays backward, picture only, and L forward, at
normal speed). They are tracked in `docs/FEATURE_STATUS.md`.

## Evidence

- Offscreen renders of every screen at 1440 × 900 and 1100 × 720
  (`PRISM_UI_SNAPSHOTS=<dir> cargo test -p prism-studio native_workspace_renders`).
- `native_ui/familiarity_tests.rs`, inside the offscreen workspace test: real
  left and right pointer clicks on timeline clips at their new positions,
  per-kind track names in the timeline and Mixer, Move Track Up, and the
  recent-projects list (order, a missing project, opening, clearing).
- `native_ui/track_layout.rs` unit tests (names, rows, on-screen moves) and
  `recent_projects.rs` unit tests (order, cap, unreadable and newer files).
- `view_preferences.rs` tests: every tab the panel groups offer can be saved.
  Views saved before History and Progress moved into the Project group reopen
  with those tabs there.
- Not yet tried by a person on each platform.
