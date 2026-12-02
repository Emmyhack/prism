# Prism editing icons

Original 24×24 monochrome SVG assets for Prism, drawn for Prism using familiar
nonlinear-editor conventions. None is copied or traced from another product.

The editing rail uses a selection pointer, diagonal razor, edge trim, slip, slide,
rolling-edit and rate-stretch (two bars with arrows between them) symbols. Track
headers add a sync-lock symbol: two upright bars joined by rungs.
Transport uses play/stop, frame-step and edit-boundary symbols. Other controls
use source In/Out braces, marker, snapping magnet, lock, visibility eye,
safe-margin guides, zoom, fit, undo/redo, Home and search symbols.
Audio track mute retains its familiar M label.

The shared Action component renders icons at 16px and preserves enabled/disabled,
active, hover, focus, keyboard and accessible-label behavior. Active tools and
toggles are tinted with the workspace's violet accent. Tooltips name the operation
and its shortcut. Monitors also use Insert, Overwrite and Append arrows; the header
uses a workspaces grid and a Progress list.

File and clip actions also use folder-open, new-project, save/save-as, import/export,
duplicate, delete and link/unlink icons. Named actions use `with-icon` so their labels
remain visible; navigation may use a trailing arrow. Icon-only tools retain their
accessible names and hover help. The same SVG tinting handles disabled and active
states across both variants.
