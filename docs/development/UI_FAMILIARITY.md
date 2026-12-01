# UI familiarity audit

Editors move between Premiere Pro, DaVinci Resolve, Final Cut Pro and CapCut
with little retraining because those tools share one visual grammar. Prism
should speak that grammar so a new user's hands and eyes already know where
things are, and keep its differences where they add value rather than where
they only look different.

This audit compares Studio (Edit workspace at 1440 and 1100 px, Home, Import,
Export, every inspector tab) with the conventions the four tools share, and
lists the changes in priority order. "Shared" means at least three of the four
do it.

## Conventions the major editors share

| Area | Shared convention | Prism before this audit |
|---|---|---|
| Menus | Native menu bar: File, Edit, Clip, Sequence/Timeline, Markers, View, Window, Help, with shortcuts shown next to each item | No menu bar; actions only in buttons and the command palette |
| Right-click | Context menu on clips, tracks and media with cut/copy/paste, split, delete, ripple delete, speed, enable | None |
| Tooltips | Hover tooltip with the tool name and its shortcut | Hint text in the status bar only |
| Layout | Viewer(s) top centre, inspector top right, timeline across the full width below (Resolve, Final Cut, CapCut; Premiere puts Effect Controls next to Source) | Inspector is a full-height right column that shortens the timeline |
| Panel tabs | Text tabs across the top of each panel | Inspector uses a vertical strip of abbreviated labels ("Props", "Keys") |
| Track names | V1, V2… and A1, A2… numbered per kind | Numbered by overall position, so the first audio track can be "A2" |
| Track order | Video tracks stacked upward from V1 (higher tracks composite on top and sit higher); audio tracks below, A1 first | Creation order, top to bottom |
| Track header | Lock, target/patch, eye (video) or mute/solo (audio), name; targeting shown by a highlighted track name | Separate "T" button with no icon |
| Video/audio divider | A visible boundary between video and audio tracks | None |
| Clip colours | Video blue/violet, audio green | Same (kept) |
| Timeline timecode | Large playhead timecode at the top left of the timeline | Small 11 px label plus "V / SNAP ON" text |
| Audio meters | Vertical master meters beside the timeline | Master meter only inside the Mixer tab |
| Inspector | Grouped sections (Transform, Opacity, Crop, Audio) with label/value rows; values apply on Return | Long column of captions, fields and Apply buttons; raw identifiers such as `positionX` and `easeInOut` as button labels |
| Monitors | Timecode left, transport centre, duration right; Mark In/Out; Insert/Overwrite | Same (kept) |
| Home | New project, Open project, recent projects | New/Open and the current project; no recent list |
| Footer tool legend | Not shown; tooltips carry the keys | Permanent "V SELECT C RAZOR…" strip |

## What stays Prism

These are real differences and stay, styled so they sit naturally inside the
familiar frame:

- **Command palette** (⌘/Ctrl ⇧ P): kept in the header and listed in the View
  menu, the way VS Code and newer Premiere builds expose search.
- **Recipes and scripting**: automation is Prism's core difference; reachable
  from the CLI and SDKs, never hidden behind unfamiliar UI.
- **Exact timing** (fractions such as 3/2 accepted anywhere a time is typed).
- **History panel** showing every reversible step.
- **Violet accent and brand**: Premiere is blue, Resolve red, Final Cut
  yellow-blue; a distinct accent does not hurt familiarity, layout does.
- **Workspaces Home / Import / Edit / Export** across the header: the same
  model Premiere has used since 2023 and close to Resolve's page tabs.

## Changes, in priority order

Each change is small and independently reviewable.

1. **Native menu bar** with the standard menus and shortcuts, routed to the
   existing command IDs (no new behaviour, only a familiar way in).
2. **Right-click menus** on timeline clips and media items.
3. **Hover tooltips** on every icon button, naming the action and its key.
4. **Track names and order**: per-kind numbering (V1, V2, A1, A2), video
   tracks stacked above V1, audio below, a divider between them; targeting by
   clicking the track name, as in Premiere.
5. **Layout**: inspector moves to the top row beside Program with text tabs
   across its top; the timeline spans the full width; a vertical master meter
   sits at the timeline's right edge. "Editing" keeps the Premiere
   arrangement (Source and Program); "Assembly" follows Resolve, Final Cut and
   CapCut (media browser, one viewer, inspector).
6. **Inspector as Effect Controls**: grouped Transform, Crop, Opacity, Timing
   and Audio sections with label/value rows that apply on Return; human
   labels for keyframe properties and easing.
7. **Timeline header**: large playhead timecode; remove the "SNAP ON" text and
   the permanent tool legend (the magnet state and tooltips carry them).
8. **Home**: recent projects list.

Not in scope here (behaviour, not presentation): J/K/L shuttle, dragging media
from the browser onto the timeline, Rate Stretch, Hand and Pen tools. They are
tracked in `docs/FEATURE_STATUS.md` and the Premiere shortcut map already
reports each gap when its key is pressed.

## Status

| # | Change | Status |
|---|---|---|
| 1 | Native menu bar | Done: File, Edit, Clip, Sequence, Markers, Playback, View, Window, Help. Native on macOS, drawn by Slint elsewhere. Every item runs an existing command. Only ⌘ shortcuts that text fields never need are bound (New, Open, Save, Save As, Import, Add Edit, Add Edit to All Tracks, Command Palette), because menu-bar shortcuts see keys before any widget. |
| 2 | Right-click menus | Done: timeline clips (Cut, Copy, Clear, Ripple Delete, Add Edit, Duplicate, Cross Dissolve, Match Frame, Move Track Up/Down, Reset Transform, Properties), media items (Insert, Overwrite, Append, Find in Timeline, Relink, Proxy, Import) and track headers (Lock, Target, Mute/Solo or Output, Move Track Up/Down). An item acts on the clip you right-clicked; a multi-clip selection is kept. |
| 3 | Hover tooltips | Done: every icon button, and every text button with a hint, shows a tooltip naming the action and its key. |
| 4 | Track names and order | Done: V1, V2… and A1, A2… per kind, in the timeline and the Mixer. Video is stacked above V1, audio below, with a divider. Clicking the track name targets it. Move Track Up and Down follow the screen and skip tracks of the other kind. |
| 5 | Layout | Done: the inspector sits beside the viewers with text tabs (Inspector, Mixer, Scopes, History, Jobs). The timeline spans the full width, with a master meter at its right edge (click it for the Mixer). Each viewer has one header row ("Source: clip", "Program: sequence"). Keyboard Shortcuts opens from the Edit and Help menus. |
| 6 | Inspector as Effect Controls | Done: Motion (with Reset), Opacity, Crop, Volume, Time, Keyframes and Clip groups, each collapsible, with label/value rows that apply on Return. Keyframe properties and easing have readable labels. |
| 7 | Timeline header | Done: large playhead timecode; the "SNAP ON" text and the footer tool legend are gone. |
| 8 | Recent projects | Done: Home lists the last 10 projects opened, created or saved, newest first, and File › Open Recent shows the same list. A project whose file has gone stays listed as Missing and is refused with a message; File › Clear Recent Projects empties the list. It is the one app-level file Prism keeps: `recent-projects.json` in the platform config folder (or `PRISM_CONFIG_DIR`), written atomically, and never overwritten if a newer Prism wrote it. |

Found while testing: the clip's In trim handle had no `x`, so Slint centred it
and the middle of every clip trimmed instead of selecting. It now sits at the
left edge. `familiarity_tests.rs` clicks the middle of each clip with real
pointer events to keep it there.

Evidence: `native_ui/track_layout.rs` unit tests (names, rows, on-screen moves)
and `native_ui/familiarity_tests.rs`, which runs inside the offscreen workspace
test. It checks real left and right clicks on timeline clips, per-kind names in
the timeline and Mixer, Move Track Up, and the recent list (order, a missing
project, opening from it, clearing). `recent_projects.rs` unit tests cover the
store (de-duplication, the cap, unreadable and newer files). The full workspace suite and every
ignored real-media test pass. Snapshots: `PRISM_UI_SNAPSHOTS=<dir> cargo test -p
prism-studio native_workspace_renders`.
