"""Builders for Prism's language-neutral transaction envelope."""

from __future__ import annotations

from dataclasses import dataclass, field
import json
import math
import re
from typing import Any

from .effects import (  # noqa: F401  (re-exported)
    COLOR_WHEELS, CURVES, HUE_RANGES, AddLut, AudioEffect, RelinkLut, SetAudioPlugin, SetClipAudioEffects, SetClipEffects, SetTrackAudioEffects, VideoEffect,
)

API_VERSION = "1"


@dataclass(frozen=True)
class RecipeRequest:
    """Language-neutral recipe invocation envelope.

    Manifest validation, permission authorization, and execution remain host
    responsibilities; this builder only emits the shared JSON shape.
    """

    manifest: dict[str, Any]
    inputs: dict[str, Any] = field(default_factory=dict)

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.manifest, dict):
            raise TypeError("manifest must be a mapping")
        if not isinstance(self.inputs, dict):
            raise TypeError("inputs must be a mapping")
        return {"manifest": self.manifest, "inputs": self.inputs}

    def to_json(self) -> str:
        return json.dumps(self.as_dict(), indent=2, sort_keys=True) + "\n"


@dataclass(frozen=True)
class ImportMedia:
    id: str
    source_path: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "importMedia", "id": self.id, "sourcePath": self.source_path}


@dataclass(frozen=True)
class SetMediaProxy:
    media_id: str
    proxy_path: str | None
    source_sha256: str | None = None
    source_bytes: int | None = None

    def as_dict(self) -> dict[str, Any]:
        if self.proxy_path is not None and not self.proxy_path.strip():
            raise ValueError("proxy_path must not be empty")
        if self.proxy_path is None and (self.source_sha256 is not None or self.source_bytes is not None):
            raise ValueError("cleared proxies cannot retain a source fingerprint")
        if (self.source_sha256 is None) != (self.source_bytes is None):
            raise ValueError("source_sha256 and source_bytes must be supplied together")
        if self.source_sha256 is not None and (
            len(self.source_sha256) != 64
            or any(character not in "0123456789abcdef" for character in self.source_sha256)
            or not isinstance(self.source_bytes, int)
            or self.source_bytes <= 0
        ):
            raise ValueError("proxy assignments require a lowercase SHA-256 and positive source byte length")
        return {
            "type": "setMediaProxy",
            "mediaId": self.media_id,
            "proxyPath": self.proxy_path,
            "sourceSha256": self.source_sha256,
            "sourceBytes": self.source_bytes,
        }


@dataclass(frozen=True)
class CreateSequence:
    id: str
    name: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "createSequence", "id": self.id, "name": self.name}


@dataclass(frozen=True)
class RenameSequence:
    sequence_id: str
    name: str

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.name, str) or not self.name.strip():
            raise ValueError("sequence names must not be empty")
        return {"type": "renameSequence", "sequenceId": self.sequence_id, "name": self.name}


@dataclass(frozen=True)
class DuplicateSequence:
    sequence_id: str
    id: str
    name: str

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.name, str) or not self.name.strip():
            raise ValueError("sequence names must not be empty")
        return {"type": "duplicateSequence", "sequenceId": self.sequence_id, "id": self.id,
                "name": self.name}


@dataclass(frozen=True)
class NestSequence:
    id: str
    sequence_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "nestSequence", "id": self.id, "sequenceId": self.sequence_id}


@dataclass(frozen=True)
class AddAdjustmentLayer:
    """Adds an adjustment layer: media with no picture whose clips apply their
    effects and opacity to the video tracks beneath them."""

    id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "addAdjustmentLayer", "id": self.id}


@dataclass(frozen=True)
class DeleteSequence:
    sequence_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteSequence", "sequenceId": self.sequence_id}


@dataclass(frozen=True)
class SetSequenceCanvas:
    sequence_id: str
    width: int
    height: int

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.width, int) or not isinstance(self.height, int) or self.width <= 0 or self.height <= 0:
            raise ValueError("canvas dimensions must be positive integers")
        return {"type": "setSequenceCanvas", "sequenceId": self.sequence_id, "width": self.width, "height": self.height}


@dataclass(frozen=True)
class CreateTrack:
    sequence_id: str
    id: str
    kind: str

    def as_dict(self) -> dict[str, Any]:
        if self.kind not in {"video", "audio"}:
            raise ValueError("kind must be video or audio")
        return {"type": "createTrack", "sequenceId": self.sequence_id, "id": self.id, "kind": self.kind}


@dataclass(frozen=True)
class SetTrackLocked:
    sequence_id: str
    track_id: str
    locked: bool

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.locked, bool):
            raise TypeError("locked must be a boolean")
        return {
            "type": "setTrackLocked",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "locked": self.locked,
        }


@dataclass(frozen=True)
class SetTrackSyncLock:
    """Whether a track stays in sync when another track's edit shifts later material."""

    sequence_id: str
    track_id: str
    sync_locked: bool

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.sync_locked, bool):
            raise TypeError("sync_locked must be a boolean")
        return {
            "type": "setTrackSyncLock",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "syncLocked": self.sync_locked,
        }


@dataclass(frozen=True)
class SetTrackVisible:
    sequence_id: str
    track_id: str
    visible: bool

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.visible, bool):
            raise TypeError("visible must be a boolean")
        return {
            "type": "setTrackVisible",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "visible": self.visible,
        }


@dataclass(frozen=True)
class SetTrackMuted:
    sequence_id: str
    track_id: str
    muted: bool

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.muted, bool):
            raise TypeError("muted must be a boolean")
        return {
            "type": "setTrackMuted",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "muted": self.muted,
        }


@dataclass(frozen=True)
class ReorderTrack:
    sequence_id: str
    track_id: str
    destination_index: int

    def as_dict(self) -> dict[str, Any]:
        if self.destination_index < 0:
            raise ValueError("destination_index must be nonnegative")
        return {
            "type": "reorderTrack",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "destinationIndex": self.destination_index,
        }


@dataclass(frozen=True)
class AddMarker:
    sequence_id: str
    id: str
    time: RationalTime
    label: str

    def as_dict(self) -> dict[str, Any]:
        if not self.label.strip():
            raise ValueError("label must not be empty")
        return {"type": "addMarker", "sequenceId": self.sequence_id, "id": self.id, "time": self.time.as_dict(), "label": self.label}


@dataclass(frozen=True)
class AddClipMarker:
    """Marks a media file at a source time; it shows on every clip using that footage."""

    id: str
    media_id: str
    time: RationalTime
    label: str

    def as_dict(self) -> dict[str, Any]:
        if not self.label.strip():
            raise ValueError("label must not be empty")
        return {"type": "addClipMarker", "id": self.id, "mediaId": self.media_id, "time": self.time.as_dict(), "label": self.label}


@dataclass(frozen=True)
class RenameClipMarker:
    marker_id: str
    label: str

    def as_dict(self) -> dict[str, Any]:
        if not self.label.strip():
            raise ValueError("label must not be empty")
        return {"type": "renameClipMarker", "markerId": self.marker_id, "label": self.label}


@dataclass(frozen=True)
class DeleteClipMarker:
    marker_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteClipMarker", "markerId": self.marker_id}


MARKER_COLORS = ("amber", "red", "rose", "violet", "blue", "cyan", "green", "yellow")


@dataclass(frozen=True)
class SetMarkerColor:
    """Colours a sequence or clip marker: one of `MARKER_COLORS` (amber is the default)."""

    marker_id: str
    color: str

    def as_dict(self) -> dict[str, Any]:
        if self.color not in MARKER_COLORS:
            raise ValueError(f"color must be one of {', '.join(MARKER_COLORS)}")
        return {"type": "setMarkerColor", "markerId": self.marker_id, "color": self.color}


@dataclass(frozen=True)
class SetMarkerDuration:
    """Sets the duration of either kind of marker. Zero restores a point marker."""

    marker_id: str
    duration: RationalTime

    def as_dict(self) -> dict[str, Any]:
        if self.duration.value < 0:
            raise ValueError("duration must be non-negative")
        return {"type": "setMarkerDuration", "markerId": self.marker_id, "duration": self.duration.as_dict()}


@dataclass(frozen=True)
class SetMarkerComment:
    """Updates either kind of marker comment. An empty string clears it."""

    marker_id: str
    comment: str

    def as_dict(self) -> dict[str, Any]:
        if "\0" in self.comment or len(self.comment.encode("utf-8")) > 4096:
            raise ValueError("comment must be at most 4096 UTF-8 bytes and contain no NUL")
        return {"type": "setMarkerComment", "markerId": self.marker_id, "comment": self.comment}


@dataclass(frozen=True)
class DeleteMarker:
    sequence_id: str
    marker_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteMarker", "sequenceId": self.sequence_id, "markerId": self.marker_id}


@dataclass(frozen=True)
class RgbaColor:
    red: float
    green: float
    blue: float
    alpha: float

    def as_dict(self) -> dict[str, float]:
        values = (self.red, self.green, self.blue, self.alpha)
        if not all(math.isfinite(value) and 0 <= value <= 1 for value in values):
            raise ValueError("color channels must be finite and normalized")
        return {"red": self.red, "green": self.green, "blue": self.blue, "alpha": self.alpha}


@dataclass(frozen=True)
class TitleStroke:
    color: RgbaColor
    width: float

    def as_dict(self) -> dict[str, Any]:
        if not math.isfinite(self.width) or self.width <= 0:
            raise ValueError("title stroke width must be positive")
        return {"color": self.color.as_dict(), "width": self.width}


@dataclass(frozen=True)
class TitleValue:
    id: str
    text: str
    font_family: str
    font_size: float
    start: RationalTime
    duration: RationalTime
    font_weight: str = "regular"
    alignment: str = "center"
    fill: RgbaColor = RgbaColor(1.0, 1.0, 1.0, 1.0)
    stroke: TitleStroke | None = None
    background: RgbaColor | None = None

    def as_dict(self) -> dict[str, Any]:
        if not self.text.strip() or not self.font_family.strip():
            raise ValueError("title text and font_family must not be empty")
        if not math.isfinite(self.font_size) or self.font_size <= 0:
            raise ValueError("font_size must be positive")
        if self.font_weight not in {"regular", "bold"}:
            raise ValueError("font_weight must be regular or bold")
        if self.alignment not in {"left", "center", "right"}:
            raise ValueError("alignment must be left, center, or right")
        if self.duration.value <= 0:
            raise ValueError("title duration must be positive")
        return {
            "id": self.id, "text": self.text, "fontFamily": self.font_family,
            "fontSize": self.font_size, "fontWeight": self.font_weight,
            "alignment": self.alignment, "fill": self.fill.as_dict(),
            "stroke": None if self.stroke is None else self.stroke.as_dict(),
            "background": None if self.background is None else self.background.as_dict(),
            "start": self.start.as_dict(), "duration": self.duration.as_dict(),
        }


@dataclass(frozen=True)
class AddTitle:
    sequence_id: str
    title: TitleValue

    def as_dict(self) -> dict[str, Any]:
        return {"type": "addTitle", "sequenceId": self.sequence_id, "title": self.title.as_dict()}


@dataclass(frozen=True)
class UpdateTitle:
    sequence_id: str
    title: TitleValue

    def as_dict(self) -> dict[str, Any]:
        return {"type": "updateTitle", "sequenceId": self.sequence_id, "title": self.title.as_dict()}


def _within(value: Any, low: float, high: float, what: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) \
            or not low <= value <= high:
        raise ValueError(f"{what} must be from {low} to {high}")
    return value


@dataclass(frozen=True)
class TitleShadow:
    """A title's drop shadow: distance 0 to 200 px, angle 0 to 360 degrees
    clockwise from right, softness 0 to 50 px."""

    color: RgbaColor
    distance: float
    angle: float
    softness: float = 0.0

    def as_dict(self) -> dict[str, Any]:
        return {"color": self.color.as_dict(),
                "distance": _within(self.distance, 0, 200, "shadow distance"),
                "angle": _within(self.angle, 0, 360, "shadow angle"),
                "softness": _within(self.softness, 0, 50, "shadow softness")}


MAX_TITLE_SHAPES = 8


@dataclass(frozen=True)
class TitleShape:
    """A rectangle, ellipse or line under a title's text (docs/QUESTIONS.md,
    "Shapes in titles"): center each -0.5 to 1.5 and size each above 0 to 2,
    in fractions of the frame; rotation -360 to 360 degrees; corner_radius 0
    to 0.5 of the shorter side; a fill, a stroke or both; opacity 0 to 1. A
    line runs across the box's width with the stroke, so it needs one."""

    kind: str
    center: tuple[float, float]
    size: tuple[float, float]
    rotation: float = 0.0
    corner_radius: float = 0.0
    fill: RgbaColor | None = None
    stroke: TitleStroke | None = None
    opacity: float = 1.0

    def as_dict(self) -> dict[str, Any]:
        if self.kind not in ("rectangle", "ellipse", "line"):
            raise ValueError("shape kind must be rectangle, ellipse or line")
        if self.kind == "line" and self.stroke is None:
            raise ValueError("a line needs a stroke")
        if len(self.center) != 2 or len(self.size) != 2:
            raise ValueError("center and size must be pairs")
        if self.fill is None and self.stroke is None:
            raise ValueError("a shape needs a fill, a stroke or both")
        if any(part == 0 for part in self.size):
            raise ValueError("shape size must be above 0")
        shape: dict[str, Any] = {
            "kind": self.kind,
            "center": [_within(part, -0.5, 1.5, "shape center") for part in self.center],
            "size": [_within(part, 0, 2, "shape size") for part in self.size],
            "rotation": _within(self.rotation, -360, 360, "shape rotation"),
            "cornerRadius": _within(self.corner_radius, 0, 0.5, "shape corner radius"),
            "opacity": _within(self.opacity, 0, 1, "shape opacity"),
        }
        if self.fill is not None:
            shape["fill"] = self.fill.as_dict()
        if self.stroke is not None:
            if _within(self.stroke.width, 0, 200, "shape stroke width") == 0:
                raise ValueError("shape stroke width must be above 0")
            shape["stroke"] = self.stroke.as_dict()
        return shape


TITLE_MOVE_KINDS = ("fade", "slide", "scale", "typewriter")
TITLE_EDGES = ("left", "right", "top", "bottom")
TITLE_REVEAL_UNITS = ("character", "word")
TITLE_EASES = ("linear", "easeIn", "easeOut", "easeInOut")
TITLE_MOTIONS = ("still", "roll", "crawl")


@dataclass(frozen=True)
class TitleMove:
    """A title's move in or out (docs/QUESTIONS.md, "Animated titles and
    credit rolls"): a slide takes an edge, a typewriter a unit (character or
    word), and no other kind takes either; the duration is above 0 and at
    most 60 seconds. Moves that together outlast the title shorten to fit."""

    kind: str
    duration: RationalTime
    edge: str | None = None
    unit: str | None = None
    ease: str = "linear"

    def as_dict(self) -> dict[str, Any]:
        if self.kind not in TITLE_MOVE_KINDS:
            raise ValueError(f"move kind must be one of {', '.join(TITLE_MOVE_KINDS)}")
        if (self.kind == "slide") != (self.edge is not None):
            raise ValueError("a slide, and only a slide, takes an edge")
        if (self.kind == "typewriter") != (self.unit is not None):
            raise ValueError("a typewriter, and only a typewriter, takes a unit")
        if self.edge is not None and self.edge not in TITLE_EDGES:
            raise ValueError(f"edge must be one of {', '.join(TITLE_EDGES)}")
        if self.unit is not None and self.unit not in TITLE_REVEAL_UNITS:
            raise ValueError(f"unit must be one of {', '.join(TITLE_REVEAL_UNITS)}")
        if self.ease not in TITLE_EASES:
            raise ValueError(f"ease must be one of {', '.join(TITLE_EASES)}")
        if self.duration.value <= 0 or self.duration.value > 60 * self.duration.timescale:
            raise ValueError("move duration must be above 0 and at most 60 seconds")
        move: dict[str, Any] = {"kind": self.kind, "duration": self.duration.as_dict(), "ease": self.ease}
        if self.edge is not None:
            move["edge"] = self.edge
        if self.unit is not None:
            move["unit"] = self.unit
        return move


@dataclass(frozen=True)
class TitleAnimation:
    """How a title moves: an entrance, an exit and a motion, "still", "roll"
    (bottom to top over the whole title) or "crawl" (right to left)."""

    entrance: TitleMove | None = None
    exit: TitleMove | None = None
    motion: str = "still"

    def as_dict(self) -> dict[str, Any]:
        if self.motion not in TITLE_MOTIONS:
            raise ValueError(f"motion must be one of {', '.join(TITLE_MOTIONS)}")
        animation: dict[str, Any] = {"motion": self.motion}
        if self.entrance is not None:
            animation["entrance"] = self.entrance.as_dict()
        if self.exit is not None:
            animation["exit"] = self.exit.as_dict()
        return animation


@dataclass(frozen=True)
class SetTitleAnimation:
    """Animates a title, keeping the rest of its style."""

    sequence_id: str
    title_id: str
    animation: TitleAnimation = TitleAnimation()

    def as_dict(self) -> dict[str, Any]:
        return {"type": "setTitleAnimation", "sequenceId": self.sequence_id, "titleId": self.title_id,
                "animation": self.animation.as_dict()}


@dataclass(frozen=True)
class TitleStyle:
    """A title's text style (docs/QUESTIONS.md, "Title text styles and
    layers"): tracking -0.2 to 1 em, leading 0.5 to 3, offset each -1 to 1 of
    the frame, up to 8 shapes drawn under the text, and an animation."""

    italic: bool = False
    all_caps: bool = False
    underline: bool = False
    tracking: float = 0.0
    leading: float = 1.0
    offset: tuple[float, float] = (0.0, 0.0)
    shadow: TitleShadow | None = None
    shapes: tuple[TitleShape, ...] = ()
    animation: TitleAnimation | None = None

    def as_dict(self) -> dict[str, Any]:
        if len(self.offset) != 2:
            raise ValueError("offset must be (x, y)")
        style: dict[str, Any] = {
            "italic": bool(self.italic), "allCaps": bool(self.all_caps), "underline": bool(self.underline),
            "tracking": _within(self.tracking, -0.2, 1, "tracking"),
            "leading": _within(self.leading, 0.5, 3, "leading"),
            "offset": [_within(part, -1, 1, "offset") for part in self.offset],
        }
        if self.shadow is not None:
            style["shadow"] = self.shadow.as_dict()
        if len(self.shapes) > MAX_TITLE_SHAPES:
            raise ValueError(f"a title holds at most {MAX_TITLE_SHAPES} shapes")
        if self.shapes:
            style["shapes"] = [shape.as_dict() for shape in self.shapes]
        if self.animation is not None:
            style["animation"] = self.animation.as_dict()
        return style


@dataclass(frozen=True)
class SetTitleStyle:
    """Styles a title's text; the default style removes it."""

    sequence_id: str
    title_id: str
    style: TitleStyle = TitleStyle()

    def as_dict(self) -> dict[str, Any]:
        return {"type": "setTitleStyle", "sequenceId": self.sequence_id, "titleId": self.title_id,
                "style": self.style.as_dict()}


@dataclass(frozen=True)
class DeleteTitle:
    sequence_id: str
    title_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteTitle", "sequenceId": self.sequence_id, "titleId": self.title_id}


@dataclass(frozen=True)
class DuplicateClip:
    """Duplicate a clip. For a linked clip, ``linked_ids`` maps every other
    member to its duplicate's ID as ``(clip_id, new_clip_id)`` pairs and
    ``new_link_id`` names the group the duplicates form."""

    sequence_id: str
    track_id: str
    clip_id: str
    new_clip_id: str
    timeline_start: RationalTime
    linked_ids: tuple[tuple[str, str], ...] = ()
    new_link_id: str | None = None

    def as_dict(self) -> dict[str, Any]:
        return _with_linked_ids({
            "type": "duplicateClip", "sequenceId": self.sequence_id, "trackId": self.track_id,
            "clipId": self.clip_id, "newClipId": self.new_clip_id,
            "timelineStart": self.timeline_start.as_dict(),
        }, self.linked_ids, self.new_link_id)


def _with_linked_ids(
    operation: dict[str, Any], linked_ids: tuple[tuple[str, str], ...], new_link_id: str | None
) -> dict[str, Any]:
    members = [clip_id for clip_id, _ in linked_ids]
    if len(set(members)) != len(members):
        raise ValueError("each linked clip may be named once")
    if linked_ids:
        operation["linkedIds"] = [
            {"clipId": clip_id, "newClipId": new_clip_id} for clip_id, new_clip_id in linked_ids
        ]
    if new_link_id is not None:
        operation["newLinkId"] = new_link_id
    return operation


@dataclass(frozen=True)
class RippleDelete:
    sequence_id: str
    track_id: str
    clip_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "rippleDelete", "sequenceId": self.sequence_id, "trackId": self.track_id, "clipId": self.clip_id}


@dataclass(frozen=True)
class LinkClips:
    """Group two or more clips on distinct tracks so they edit together."""

    sequence_id: str
    link_id: str
    clip_ids: tuple[str, ...]

    def as_dict(self) -> dict[str, Any]:
        clip_ids = list(self.clip_ids)
        if len(clip_ids) < 2:
            raise ValueError("a link needs at least two clips")
        if len(set(clip_ids)) != len(clip_ids):
            raise ValueError("linked clips must be distinct")
        return {"type": "linkClips", "sequenceId": self.sequence_id, "linkId": self.link_id, "clipIds": clip_ids}


def _clip_refs(clips: tuple[tuple[str, str], ...]) -> list[dict[str, str]]:
    refs = [{"trackId": track_id, "clipId": clip_id} for track_id, clip_id in clips]
    if not refs:
        raise ValueError("a selection needs at least one clip")
    if len({ref["clipId"] for ref in refs}) != len(refs):
        raise ValueError("selected clips must be distinct")
    return refs


@dataclass(frozen=True)
class MoveClips:
    """Move a multiselection (and linked partners) by one exact delta."""

    sequence_id: str
    clips: tuple[tuple[str, str], ...]
    delta: "RationalTime"

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.delta, RationalTime):
            raise TypeError("delta must be RationalTime")
        return {"type": "moveClips", "sequenceId": self.sequence_id, "clips": _clip_refs(self.clips),
                "delta": self.delta.as_dict()}


@dataclass(frozen=True)
class DeleteClips:
    """Delete a multiselection (and linked partners), leaving gaps."""

    sequence_id: str
    clips: tuple[tuple[str, str], ...]

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteClips", "sequenceId": self.sequence_id, "clips": _clip_refs(self.clips)}


@dataclass(frozen=True)
class RippleDeleteClips:
    """Ripple-delete a multiselection (and linked partners) in one step; other
    sync-locked tracks close the same range, or the delete is refused."""

    sequence_id: str
    clips: tuple[tuple[str, str], ...]

    def as_dict(self) -> dict[str, Any]:
        return {"type": "rippleDeleteClips", "sequenceId": self.sequence_id, "clips": _clip_refs(self.clips)}


@dataclass(frozen=True)
class RippleDeleteGap:
    """Close the empty range [start, end) on a track; other sync-locked tracks
    close the same range, or the edit is refused."""

    sequence_id: str
    track_id: str
    start: "RationalTime"
    end: "RationalTime"

    def as_dict(self) -> dict[str, Any]:
        if self.start.value * self.end.timescale >= self.end.value * self.start.timescale:
            raise ValueError("gap start must be before its end")
        return {"type": "rippleDeleteGap", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "start": self.start.as_dict(), "end": self.end.as_dict()}


@dataclass(frozen=True)
class RippleTrim:
    """Move one clip edge and ripple later material on unlocked tracks."""

    sequence_id: str
    track_id: str
    clip_id: str
    edge: str
    delta: "RationalTime"

    def as_dict(self) -> dict[str, Any]:
        if self.edge not in {"start", "end"}:
            raise ValueError("edge must be start or end")
        if not isinstance(self.delta, RationalTime):
            raise TypeError("delta must be RationalTime")
        if self.delta.value == 0:
            raise ValueError("delta must be non-zero")
        return {"type": "rippleTrim", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "clipId": self.clip_id, "edge": self.edge, "delta": self.delta.as_dict()}


@dataclass(frozen=True)
class EditPlacement:
    """One source range placed on one target track by an insert or overwrite."""

    track_id: str
    clip_id: str
    media_id: str
    source_start: "RationalTime"
    source_duration: "RationalTime"

    def as_dict(self) -> dict[str, Any]:
        return {
            "trackId": self.track_id, "clipId": self.clip_id, "mediaId": self.media_id,
            "sourceStart": self.source_start.as_dict(), "sourceDuration": self.source_duration.as_dict(),
        }


def _placements(placements: tuple[EditPlacement, ...]) -> list[dict[str, Any]]:
    if not placements:
        raise ValueError("an edit needs at least one placement")
    if len({placement.track_id for placement in placements}) != len(placements):
        raise ValueError("each target track may be used once")
    first = placements[0].source_duration
    if any(
        placement.source_duration.value * first.timescale != first.value * placement.source_duration.timescale
        for placement in placements
    ):
        raise ValueError("placements must share one duration")
    return [placement.as_dict() for placement in placements]


def _id_pairs(pairs: tuple[tuple[str, str], ...], key: str, new_key: str) -> list[dict[str, str]]:
    if len({first for first, _ in pairs}) != len(pairs):
        raise ValueError(f"each {key} may be named once")
    return [{key: first, new_key: second} for first, second in pairs]


@dataclass(frozen=True)
class InsertEdit:
    """Split clips straddling ``time`` on unlocked tracks, ripple later
    material by the placement duration, and place new clips at ``time``.
    ``split_ids`` pairs each straddling clip with its right half's ID;
    ``split_link_ids`` pairs each split group with the ID of its right-hand
    group when that side keeps two or more clips."""

    sequence_id: str
    time: "RationalTime"
    placements: tuple[EditPlacement, ...]
    split_ids: tuple[tuple[str, str], ...] = ()
    split_link_ids: tuple[tuple[str, str], ...] = ()
    link_id: str | None = None

    def as_dict(self) -> dict[str, Any]:
        operation: dict[str, Any] = {
            "type": "insertEdit", "sequenceId": self.sequence_id, "time": self.time.as_dict(),
            "placements": _placements(self.placements),
            "splitIds": _id_pairs(self.split_ids, "clipId", "newClipId"),
            "splitLinkIds": _id_pairs(self.split_link_ids, "linkId", "newLinkId"),
        }
        if self.link_id is not None:
            operation["linkId"] = self.link_id
        return operation


@dataclass(frozen=True)
class OverwriteEdit:
    """Replace material under [time, time + duration) on the target tracks
    with new clips, without rippling. ``split_ids`` pairs each clip spanning
    the whole range with the ID of its trailing part."""

    sequence_id: str
    time: "RationalTime"
    placements: tuple[EditPlacement, ...]
    split_ids: tuple[tuple[str, str], ...] = ()
    link_id: str | None = None

    def as_dict(self) -> dict[str, Any]:
        operation: dict[str, Any] = {
            "type": "overwriteEdit", "sequenceId": self.sequence_id, "time": self.time.as_dict(),
            "placements": _placements(self.placements),
            "splitIds": _id_pairs(self.split_ids, "clipId", "newClipId"),
        }
        if self.link_id is not None:
            operation["linkId"] = self.link_id
        return operation


def _range(kind: str, sequence_id: str, track_ids: tuple[str, ...], start: "RationalTime",
           end: "RationalTime", split_ids: tuple[tuple[str, str], ...]) -> dict[str, Any]:
    if not track_ids:
        raise ValueError("a range edit needs at least one target track")
    if len(set(track_ids)) != len(track_ids):
        raise ValueError("target tracks must be distinct")
    if start.value * end.timescale >= end.value * start.timescale:
        raise ValueError("range start must be before its end")
    return {
        "type": kind, "sequenceId": sequence_id, "trackIds": list(track_ids),
        "start": start.as_dict(), "end": end.as_dict(),
        "splitIds": _id_pairs(split_ids, "clipId", "newClipId"),
    }


@dataclass(frozen=True)
class LiftRange:
    """Remove material in [start, end) on the target tracks, leaving a gap.
    ``split_ids`` pairs each clip spanning the whole range with the ID of its
    trailing part."""

    sequence_id: str
    track_ids: tuple[str, ...]
    start: "RationalTime"
    end: "RationalTime"
    split_ids: tuple[tuple[str, str], ...] = ()

    def as_dict(self) -> dict[str, Any]:
        return _range("liftRange", self.sequence_id, self.track_ids, self.start, self.end, self.split_ids)


@dataclass(frozen=True)
class ExtractRange:
    """Lift [start, end) on the target tracks, then move later material on
    every unlocked track, plus markers and titles, earlier to close the gap."""

    sequence_id: str
    track_ids: tuple[str, ...]
    start: "RationalTime"
    end: "RationalTime"
    split_ids: tuple[tuple[str, str], ...] = ()

    def as_dict(self) -> dict[str, Any]:
        return _range("extractRange", self.sequence_id, self.track_ids, self.start, self.end, self.split_ids)


CLIPBOARD_VERSION = 1


@dataclass(frozen=True)
class PasteClips:
    """Paste a clipboard payload (the JSON a host produced from a copy) at
    ``time`` from ``base_track_id`` down. ``clip_ids`` and ``link_ids`` give
    every payload clip and link a new ID; ``split_ids`` and
    ``split_link_ids`` name clips and groups the paste splits, as in
    ``InsertEdit`` and ``OverwriteEdit``."""

    sequence_id: str
    payload: dict[str, Any]
    time: "RationalTime"
    base_track_id: str
    mode: str
    clip_ids: tuple[tuple[str, str], ...]
    link_ids: tuple[tuple[str, str], ...] = ()
    split_ids: tuple[tuple[str, str], ...] = ()
    split_link_ids: tuple[tuple[str, str], ...] = ()

    def as_dict(self) -> dict[str, Any]:
        if self.mode not in {"insert", "overwrite"}:
            raise ValueError("mode must be insert or overwrite")
        if self.payload.get("version") != CLIPBOARD_VERSION or not self.payload.get("clips"):
            raise ValueError("payload must be a non-empty version 1 clipboard")
        sources = {clip["sourceId"] for clip in self.payload["clips"]}
        if {clip_id for clip_id, _ in self.clip_ids} != sources or len(self.clip_ids) != len(sources):
            raise ValueError("clip_ids must give every payload clip exactly one new ID")
        links = {link["sourceId"] for link in self.payload.get("links", [])}
        if {link_id for link_id, _ in self.link_ids} != links or len(self.link_ids) != len(links):
            raise ValueError("link_ids must give every payload link exactly one new ID")
        return {
            "type": "pasteClips", "sequenceId": self.sequence_id, "payload": self.payload,
            "time": self.time.as_dict(), "baseTrackId": self.base_track_id, "mode": self.mode,
            "clipIds": _id_pairs(self.clip_ids, "clipId", "newClipId"),
            "linkIds": _id_pairs(self.link_ids, "linkId", "newLinkId"),
            "splitIds": _id_pairs(self.split_ids, "clipId", "newClipId"),
            "splitLinkIds": _id_pairs(self.split_link_ids, "linkId", "newLinkId"),
        }


@dataclass(frozen=True)
class UnlinkClips:
    """Dissolve a link group; its clips stay on the timeline."""

    sequence_id: str
    link_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "unlinkClips", "sequenceId": self.sequence_id, "linkId": self.link_id}


@dataclass(frozen=True)
class AddTransition:
    sequence_id: str
    id: str
    outgoing_clip: str
    incoming_clip: str
    duration: RationalTime
    alignment: str = "centered"
    kind: str = "dissolve"

    def as_dict(self) -> dict[str, Any]:
        if self.kind not in {*VIDEO_TRANSITION_KINDS, "constantPower", "constantGain", "exponentialFade"}:
            raise ValueError(
                f"kind must be one of {', '.join(VIDEO_TRANSITION_KINDS)}, constantPower, constantGain or exponentialFade")
        if self.alignment not in {"startAtCut", "centered", "endAtCut"}:
            raise ValueError("alignment must be startAtCut, centered, or endAtCut")
        return {"type": "addTransition", "sequenceId": self.sequence_id, "id": self.id, "outgoingClip": self.outgoing_clip, "incomingClip": self.incoming_clip, "duration": self.duration.as_dict(), "alignment": self.alignment, "kind": self.kind}


@dataclass(frozen=True)
class DeleteTransition:
    sequence_id: str
    transition_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteTransition", "sequenceId": self.sequence_id, "transitionId": self.transition_id}


@dataclass(frozen=True)
class InsertClip:
    sequence_id: str
    track_id: str
    id: str
    media_id: str
    timeline_start: RationalTime
    source_start: RationalTime
    source_duration: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "insertClip", "sequenceId": self.sequence_id, "trackId": self.track_id,
            "id": self.id, "mediaId": self.media_id,
            "timelineStart": self.timeline_start.as_dict(),
            "sourceStart": self.source_start.as_dict(),
            "sourceDuration": self.source_duration.as_dict(),
        }


@dataclass(frozen=True)
class ClipTransform:
    position_x: float = 0.0
    position_y: float = 0.0
    scale_x: float = 1.0
    scale_y: float = 1.0
    rotation_degrees: float = 0.0
    anchor_x: float = 0.5
    anchor_y: float = 0.5
    opacity: float = 1.0
    crop_left: float = 0.0
    crop_top: float = 0.0
    crop_right: float = 0.0
    crop_bottom: float = 0.0

    def as_dict(self) -> dict[str, float]:
        values = tuple(self.__dict__.values())
        if not all(isinstance(value, (int, float)) and math.isfinite(value) for value in values):
            raise ValueError("transform values must be finite numbers")
        if self.scale_x <= 0 or self.scale_y <= 0:
            raise ValueError("transform scale must be positive")
        normalized = (self.anchor_x, self.anchor_y, self.opacity, self.crop_left, self.crop_top, self.crop_right, self.crop_bottom)
        if not all(0 <= value <= 1 for value in normalized):
            raise ValueError("anchor, opacity, and crop values must be normalized")
        if self.crop_left + self.crop_right >= 1 or self.crop_top + self.crop_bottom >= 1:
            raise ValueError("crop must retain a positive source area")
        return {
            "positionX": self.position_x, "positionY": self.position_y,
            "scaleX": self.scale_x, "scaleY": self.scale_y,
            "rotationDegrees": self.rotation_degrees,
            "anchorX": self.anchor_x, "anchorY": self.anchor_y,
            "opacity": self.opacity, "cropLeft": self.crop_left,
            "cropTop": self.crop_top, "cropRight": self.crop_right,
            "cropBottom": self.crop_bottom,
        }


@dataclass(frozen=True)
class SetClipTransform:
    sequence_id: str
    track_id: str
    clip_id: str
    transform: ClipTransform

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.transform, ClipTransform):
            raise TypeError("transform must be ClipTransform")
        return {"type": "setClipTransform", "sequenceId": self.sequence_id, "trackId": self.track_id, "clipId": self.clip_id, "transform": self.transform.as_dict()}


_KEYFRAME_PROPERTIES = {"positionX", "positionY", "scaleX", "scaleY", "rotation", "opacity", "audioGain"}


def effect_property(index: int, setting: int) -> dict[str, Any]:
    """The keyframe property for setting `setting` of the effect at stack position
    `index` (settings in the order the effect lists them)."""
    for name, value in (("index", index), ("setting", setting)):
        if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= 255:
            raise ValueError(f"effect {name} must be an integer from 0 to 255")
    return {"effect": {"index": index, "setting": setting}}


def _check_keyframe_property(value: Any) -> None:
    if isinstance(value, str) and value in _KEYFRAME_PROPERTIES:
        return
    if isinstance(value, dict) and set(value) == {"effect"} and isinstance(value["effect"], dict):
        effect = value["effect"]
        effect_property(effect.get("index", -1), effect.get("setting", -1))
        return
    raise ValueError("unsupported keyframe property")


def bezier_ease(out_x: float, out_y: float, in_x: float, in_y: float) -> dict[str, Any]:
    """A custom keyframe ease (docs/QUESTIONS.md, "Keyframe graphs"): the
    curve leaves through (out_x, out_y) and arrives through (in_x, in_y), each
    a fraction 0 to 1 of the segment's time and value change."""
    handles = [_within(value, 0, 1, "bezier handle") for value in (out_x, out_y, in_x, in_y)]
    return {"bezier": {"outX": handles[0], "outY": handles[1], "inX": handles[2], "inY": handles[3]}}


def _check_interpolation(value: Any) -> None:
    if isinstance(value, str) and value in {"hold", "linear", "easeIn", "easeOut", "easeInOut"}:
        return
    if isinstance(value, dict) and set(value) == {"bezier"} and isinstance(value["bezier"], dict):
        handles = value["bezier"]
        bezier_ease(handles.get("outX"), handles.get("outY"), handles.get("inX"), handles.get("inY"))
        return
    raise ValueError("unsupported keyframe interpolation")


@dataclass(frozen=True)
class SetClipKeyframe:
    sequence_id: str
    track_id: str
    clip_id: str
    property: Any
    time: "RationalTime"
    value: float
    interpolation: Any = "linear"

    def as_dict(self) -> dict[str, Any]:
        _check_keyframe_property(self.property)
        if not isinstance(self.time, RationalTime):
            raise TypeError("time must be RationalTime")
        if not isinstance(self.value, (int, float)) or not math.isfinite(self.value):
            raise ValueError("keyframe value must be finite")
        _check_interpolation(self.interpolation)
        return {"type": "setClipKeyframe", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "clipId": self.clip_id, "property": self.property, "time": self.time.as_dict(),
                "value": self.value, "interpolation": self.interpolation}


@dataclass(frozen=True)
class DeleteClipKeyframe:
    sequence_id: str
    track_id: str
    clip_id: str
    property: Any
    time: "RationalTime"

    def as_dict(self) -> dict[str, Any]:
        _check_keyframe_property(self.property)
        if not isinstance(self.time, RationalTime):
            raise TypeError("time must be RationalTime")
        return {"type": "deleteClipKeyframe", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "clipId": self.clip_id, "property": self.property, "time": self.time.as_dict()}


@dataclass(frozen=True)
class RationalTime:
    value: int
    timescale: int

    def __post_init__(self) -> None:
        if self.timescale <= 0:
            raise ValueError("timescale must be greater than zero")

    def as_dict(self) -> dict[str, int]:
        return {"value": self.value, "timescale": self.timescale}


@dataclass(frozen=True)
class MoveClip:
    sequence_id: str
    track_id: str
    clip_id: str
    timeline_start: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "moveClip",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "timelineStart": self.timeline_start.as_dict(),
        }


@dataclass(frozen=True)
class DeleteTrack:
    sequence_id: str
    track_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteTrack", "sequenceId": self.sequence_id, "trackId": self.track_id}


@dataclass(frozen=True)
class MoveClipToTrack:
    sequence_id: str
    clip_id: str
    from_track_id: str
    to_track_id: str
    timeline_start: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "moveClipToTrack",
            "sequenceId": self.sequence_id,
            "clipId": self.clip_id,
            "fromTrackId": self.from_track_id,
            "toTrackId": self.to_track_id,
            "timelineStart": self.timeline_start.as_dict(),
        }


@dataclass(frozen=True)
class SetClipSpeed:
    """Plays a clip at `speed` (1/10 to 10, exact): 1 normal, 1/2 half, 2 double."""

    sequence_id: str
    track_id: str
    clip_id: str
    speed: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipSpeed",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "speed": self.speed.as_dict(),
        }


MAX_TIME_REMAP_POINTS = 64


@dataclass(frozen=True)
class TimeRemapPoint:
    """Clip-local `time` plays `source`, measured from the clip's source start."""

    time: "RationalTime"
    source: "RationalTime"

    def as_dict(self) -> dict[str, Any]:
        return {"time": self.time.as_dict(), "source": self.source.as_dict()}


@dataclass(frozen=True)
class SetClipTimeRemap:
    """Reshapes how source time flows inside a video clip; `None` removes the remap."""

    sequence_id: str
    track_id: str
    clip_id: str
    points: "tuple[TimeRemapPoint, ...] | None"

    def as_dict(self) -> dict[str, Any]:
        if self.points is not None and not 2 <= len(self.points) <= MAX_TIME_REMAP_POINTS:
            raise ValueError(f"a time remap has 2 to {MAX_TIME_REMAP_POINTS} points")
        return {
            "type": "setClipTimeRemap",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "points": None if self.points is None else [point.as_dict() for point in self.points],
        }


@dataclass(frozen=True)
class SetClipHold:
    """Holds a video clip on the frame at source time `hold`; `None` releases it."""

    sequence_id: str
    track_id: str
    clip_id: str
    hold: "RationalTime | None"

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipHold",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "hold": None if self.hold is None else self.hold.as_dict(),
        }


MAX_MULTICAM_ANGLES = 9


@dataclass(frozen=True)
class MulticamAngle:
    """One angle of a multicam source: a media file and how far into the shared time it starts."""

    media_id: str
    delay: "RationalTime"

    def __post_init__(self) -> None:
        if self.delay.value < 0:
            raise ValueError("delay must not be negative")

    def as_dict(self) -> dict[str, Any]:
        return {"mediaId": self.media_id, "delay": self.delay.as_dict()}


@dataclass(frozen=True)
class CreateMulticamSource:
    """Adds a multicam source of 2 to 9 angles; `sound_angle` (from 0) keeps the sound on one angle."""

    id: str
    name: str
    angles: tuple[MulticamAngle, ...]
    sound_angle: int | None = None

    def __post_init__(self) -> None:
        if not 2 <= len(self.angles) <= MAX_MULTICAM_ANGLES:
            raise ValueError("a multicam source needs 2 to 9 angles")
        if self.sound_angle is not None and not 0 <= self.sound_angle < len(self.angles):
            raise ValueError("sound_angle must be one of the angles, from 0")

    def as_dict(self) -> dict[str, Any]:
        operation: dict[str, Any] = {
            "type": "createMulticamSource",
            "id": self.id,
            "name": self.name,
            "angles": [angle.as_dict() for angle in self.angles],
        }
        if self.sound_angle is not None:
            operation["soundAngle"] = self.sound_angle
        return operation


@dataclass(frozen=True)
class RemoveMulticamSource:
    """Removes a multicam source no clip uses."""

    id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "removeMulticamSource", "id": self.id}


@dataclass(frozen=True)
class SetMulticamSound:
    """Keeps a multicam source's sound on one angle (from 0); `None` lets it follow the picture."""

    id: str
    sound_angle: int | None

    def as_dict(self) -> dict[str, Any]:
        return {"type": "setMulticamSound", "id": self.id, "soundAngle": self.sound_angle}


@dataclass(frozen=True)
class SetClipAngle:
    """Plays an angle (from 0) of a multicam source in a clip, at the same moment."""

    sequence_id: str
    track_id: str
    clip_id: str
    multicam_id: str
    angle: int

    def __post_init__(self) -> None:
        if not 0 <= self.angle < MAX_MULTICAM_ANGLES:
            raise ValueError("angle must be from 0 to 8")

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipAngle",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "multicamId": self.multicam_id,
            "angle": self.angle,
        }


AUDIO_TYPES = ("dialogue", "music", "sfx", "ambience")


@dataclass(frozen=True)
class SetClipAudioType:
    """Sets or clears (None) what an audio clip holds."""

    sequence_id: str
    track_id: str
    clip_id: str
    audio_type: str | None = None

    def __post_init__(self) -> None:
        if self.audio_type is not None and self.audio_type not in AUDIO_TYPES:
            raise ValueError(f"audio_type must be None or one of {', '.join(AUDIO_TYPES)}")

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipAudioType",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "audioType": self.audio_type,
        }


BLEND_MODES = ("normal", "multiply", "screen", "add", "overlay")
@dataclass(frozen=True)
class SetClipMaintainPitch:
    """Sets whether a re-timed audio clip keeps its pitch, or lets it follow its speed like tape."""

    sequence_id: str
    track_id: str
    clip_id: str
    maintain: bool = True

    def __post_init__(self) -> None:
        if not isinstance(self.maintain, bool):
            raise ValueError("maintain must be True or False")

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipMaintainPitch",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "maintain": self.maintain,
        }


FRAME_SAMPLINGS = ("nearest", "blend", "opticalFlow")


@dataclass(frozen=True)
class SetClipFrameSampling:
    """Sets how a retimed video clip makes the frames between its source frames."""

    sequence_id: str
    track_id: str
    clip_id: str
    sampling: str = "nearest"

    def __post_init__(self) -> None:
        if self.sampling not in FRAME_SAMPLINGS:
            raise ValueError(f"sampling must be one of {', '.join(FRAME_SAMPLINGS)}")

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipFrameSampling",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "sampling": self.sampling,
        }


@dataclass(frozen=True)
class SetClipBlendMode:
    """Sets how a video clip combines with the tracks beneath it."""

    sequence_id: str
    track_id: str
    clip_id: str
    mode: str = "normal"

    def __post_init__(self) -> None:
        if self.mode not in BLEND_MODES:
            raise ValueError(f"mode must be one of {', '.join(BLEND_MODES)}")

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipBlendMode",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "mode": self.mode,
        }


VIDEO_TRANSITION_KINDS = ("dissolve", "dipToBlack", "dipToWhite", "dipToColor", "wipe", "push", "slide", "irisRound",
                          "irisBox", "clockWipe")
SOFT_EDGED_TRANSITION_KINDS = ("wipe", "irisRound", "irisBox", "clockWipe")
TRANSITION_DIRECTIONS = ("left", "right", "up", "down")


@dataclass(frozen=True)
class SetTransitionStyle:
    """Changes a video transition to another video kind, keeping its duration.

    ``direction`` applies to wipe, push and slide (Prism defaults to left);
    ``softness``, 0 to 50 percent, to wipe, irisRound, irisBox and clockWipe
    (default 0, a hard edge); ``color``, ``#rrggbb``, to dipToColor only
    (default black).
    """

    sequence_id: str
    transition_id: str
    kind: str = "dissolve"
    direction: str | None = None
    softness: int | None = None
    color: str | None = None

    def __post_init__(self) -> None:
        if self.kind not in VIDEO_TRANSITION_KINDS:
            raise ValueError(f"kind must be one of {', '.join(VIDEO_TRANSITION_KINDS)}")
        if self.direction is not None:
            if self.kind not in ("wipe", "push", "slide"):
                raise ValueError("direction applies to wipe, push and slide")
            if self.direction not in TRANSITION_DIRECTIONS:
                raise ValueError(f"direction must be one of {', '.join(TRANSITION_DIRECTIONS)}")
        if self.softness is not None:
            if self.kind not in SOFT_EDGED_TRANSITION_KINDS:
                raise ValueError("softness applies to wipe, irisRound, irisBox and clockWipe")
            if isinstance(self.softness, bool) or not isinstance(self.softness, int) or not 0 <= self.softness <= 50:
                raise ValueError("softness must be a whole number from 0 to 50")
        if self.color is not None:
            if self.kind != "dipToColor":
                raise ValueError("color applies to dipToColor")
            if not isinstance(self.color, str) or not re.fullmatch(r"#[0-9A-Fa-f]{6}", self.color):
                raise ValueError("color must be #rrggbb")

    def as_dict(self) -> dict[str, Any]:
        value: dict[str, Any] = {
            "type": "setTransitionStyle",
            "sequenceId": self.sequence_id,
            "transitionId": self.transition_id,
            "kind": self.kind,
        }
        if self.direction is not None:
            value["direction"] = self.direction
        if self.softness is not None:
            value["softness"] = self.softness
        if self.color is not None:
            value["color"] = self.color.lower()
        return value


@dataclass(frozen=True)
class SetClipSource:
    """Points a clip at other media and a new source start, keeping everything else."""

    sequence_id: str
    track_id: str
    clip_id: str
    media_id: str
    source_start: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "setClipSource",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "mediaId": self.media_id,
            "sourceStart": self.source_start.as_dict(),
        }


@dataclass(frozen=True)
class CaptionValue:
    """One caption: `text` shown from `start` for `duration` (lines split by \\n).
    `style` gives it a look of its own; None uses its track's
    (docs/QUESTIONS.md, "Caption styles for one caption")."""

    id: str
    start: RationalTime
    duration: RationalTime
    text: str
    style: CaptionStyle | None = None

    def as_dict(self) -> dict[str, Any]:
        if not self.text.strip():
            raise ValueError("caption text must not be empty")
        value = {"id": self.id, "start": self.start.as_dict(), "duration": self.duration.as_dict(), "text": self.text}
        if self.style is not None:
            value["style"] = self.style.as_dict()
        return value


@dataclass(frozen=True)
class AddCaption:
    sequence_id: str
    caption: CaptionValue

    def as_dict(self) -> dict[str, Any]:
        return {"type": "addCaption", "sequenceId": self.sequence_id, "caption": self.caption.as_dict()}


@dataclass(frozen=True)
class UpdateCaption:
    sequence_id: str
    caption: CaptionValue

    def as_dict(self) -> dict[str, Any]:
        return {"type": "updateCaption", "sequenceId": self.sequence_id, "caption": self.caption.as_dict()}


@dataclass(frozen=True)
class DeleteCaption:
    sequence_id: str
    caption_id: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteCaption", "sequenceId": self.sequence_id, "captionId": self.caption_id}


@dataclass(frozen=True)
class ReplaceCaptions:
    """Replaces every caption of a sequence (for example from a transcript)."""

    sequence_id: str
    captions: tuple[CaptionValue, ...]

    def as_dict(self) -> dict[str, Any]:
        return {"type": "replaceCaptions", "sequenceId": self.sequence_id, "captions": [c.as_dict() for c in self.captions]}


def _track_name(name: str) -> str:
    if not name.strip() or name != name.strip() or len(name) > 60:
        raise ValueError("a caption track name needs 1 to 60 characters, without spaces at either end")
    return name


@dataclass(frozen=True)
class AddCaptionTrack:
    """Adds an empty caption track after the others and makes it active."""

    sequence_id: str
    name: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "addCaptionTrack", "sequenceId": self.sequence_id, "name": _track_name(self.name)}


@dataclass(frozen=True)
class SelectCaptionTrack:
    """Makes the caption track at `index` (from 0) active."""

    sequence_id: str
    index: int

    def as_dict(self) -> dict[str, Any]:
        return {"type": "selectCaptionTrack", "sequenceId": self.sequence_id, "index": self.index}


@dataclass(frozen=True)
class RenameCaptionTrack:
    sequence_id: str
    index: int
    name: str

    def as_dict(self) -> dict[str, Any]:
        return {"type": "renameCaptionTrack", "sequenceId": self.sequence_id, "index": self.index, "name": _track_name(self.name)}


@dataclass(frozen=True)
class DeleteCaptionTrack:
    """Removes a caption track and its captions; a sequence keeps one."""

    sequence_id: str
    index: int

    def as_dict(self) -> dict[str, Any]:
        return {"type": "deleteCaptionTrack", "sequenceId": self.sequence_id, "index": self.index}


@dataclass(frozen=True)
class ShowCaptionTrackWith:
    """Shows a second caption track with the active one in Program and burn-in; None for none."""

    sequence_id: str
    index: int | None

    def as_dict(self) -> dict[str, Any]:
        return {"type": "showCaptionTrackWith", "sequenceId": self.sequence_id, "index": self.index}


@dataclass(frozen=True)
class SetCaptionTrackLanguage:
    """Sets a caption track's ISO 639-2 language (three lowercase letters, such as "eng"); None clears it.

    Only the shape is checked here; Prism refuses codes not on the ISO 639-2 list."""

    sequence_id: str
    index: int
    language: str | None

    def as_dict(self) -> dict[str, Any]:
        if self.language is not None and not (
            len(self.language) == 3 and self.language.isascii() and self.language.isalpha() and self.language.islower()
        ):
            raise ValueError("a caption track language is three lowercase letters, such as 'eng'")
        return {"type": "setCaptionTrackLanguage", "sequenceId": self.sequence_id, "index": self.index, "language": self.language}


@dataclass(frozen=True)
class CaptionOutline:
    """A caption outline: colour and width as a fraction of the text size (0.01 to 0.3)."""

    color: RgbaColor
    width: float

    def as_dict(self) -> dict[str, Any]:
        return {"color": self.color.as_dict(), "width": _within(self.width, 0.01, 0.3, "outline width")}


FONT_FAMILIES: tuple[str, ...] = ("Inter", "Montserrat", "Oswald", "Merriweather", "JetBrains Mono")
"""The font families Prism packages for captions and titles (docs/QUESTIONS.md,
"Caption and title fonts")."""


@dataclass(frozen=True)
class CaptionStyle:
    """How captions look (docs/QUESTIONS.md, "Caption style scripting"). The
    defaults are the Standard preset: size is the text height as a fraction
    of the picture (0.02 to 0.12); outline, background (a box) and shadow are
    None for off; alignment is left, center or right; placement is bottom,
    middle or top; font is one of FONT_FAMILIES."""

    size: float = 0.05
    bold: bool = True
    italic: bool = False
    all_caps: bool = False
    fill: RgbaColor = RgbaColor(1.0, 1.0, 1.0, 1.0)
    outline: CaptionOutline | None = None
    background: RgbaColor | None = RgbaColor(0.0, 0.0, 0.0, 0.6)
    shadow: RgbaColor | None = None
    alignment: str = "center"
    placement: str = "bottom"
    font: str = "Inter"

    def as_dict(self) -> dict[str, Any]:
        if self.alignment not in ("left", "center", "right"):
            raise ValueError("caption alignment is left, center or right")
        if self.font not in FONT_FAMILIES:
            raise ValueError(f"caption font is one of {', '.join(FONT_FAMILIES)}")
        if self.placement not in ("bottom", "middle", "top"):
            raise ValueError("caption placement is bottom, middle or top")
        return {
            "size": _within(self.size, 0.02, 0.12, "caption size"),
            "bold": bool(self.bold), "italic": bool(self.italic), "allCaps": bool(self.all_caps),
            "fill": self.fill.as_dict(),
            "outline": None if self.outline is None else self.outline.as_dict(),
            "background": None if self.background is None else self.background.as_dict(),
            "shadow": None if self.shadow is None else self.shadow.as_dict(),
            "alignment": self.alignment, "placement": self.placement, "font": self.font,
        }


CAPTION_STYLE_PRESETS: dict[str, CaptionStyle] = {
    "Standard": CaptionStyle(),
    "Broadcast": CaptionStyle(size=0.045, bold=False, background=RgbaColor(0.0, 0.0, 0.0, 0.85)),
    "Outline": CaptionStyle(outline=CaptionOutline(RgbaColor(0.0, 0.0, 0.0, 1.0), 0.12), background=None,
                            shadow=RgbaColor(0.0, 0.0, 0.0, 0.6)),
    "Social": CaptionStyle(size=0.08, all_caps=True, fill=RgbaColor(1.0, 0.86, 0.2, 1.0),
                           outline=CaptionOutline(RgbaColor(0.0, 0.0, 0.0, 1.0), 0.16), background=None,
                           placement="middle"),
}


@dataclass(frozen=True)
class SetCaptionStyle:
    """Sets a sequence's caption style; None gives it the standard look."""

    sequence_id: str
    style: CaptionStyle | None

    def as_dict(self) -> dict[str, Any]:
        style = None if self.style is None else self.style.as_dict()
        return {"type": "setCaptionStyle", "sequenceId": self.sequence_id, "style": style}


@dataclass(frozen=True)
class SetCaptionTrackStyle:
    """Gives a caption track its own style; None makes it use the sequence's."""

    sequence_id: str
    index: int
    style: CaptionStyle | None

    def as_dict(self) -> dict[str, Any]:
        style = None if self.style is None else self.style.as_dict()
        return {"type": "setCaptionTrackStyle", "sequenceId": self.sequence_id, "index": self.index, "style": style}


@dataclass(frozen=True)
class ReplaceTrackCaptions:
    """Replaces every caption of one caption track, active or not."""

    sequence_id: str
    index: int
    captions: tuple[CaptionValue, ...]

    def as_dict(self) -> dict[str, Any]:
        return {"type": "replaceTrackCaptions", "sequenceId": self.sequence_id, "index": self.index, "captions": [c.as_dict() for c in self.captions]}


@dataclass(frozen=True)
class SlipClip:
    sequence_id: str
    track_id: str
    clip_id: str
    source_delta: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "slipClip",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "sourceDelta": self.source_delta.as_dict(),
        }


@dataclass(frozen=True)
class RollEdit:
    sequence_id: str
    track_id: str
    left_clip_id: str
    right_clip_id: str
    delta: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "rollEdit",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "leftClipId": self.left_clip_id,
            "rightClipId": self.right_clip_id,
            "delta": self.delta.as_dict(),
        }


@dataclass(frozen=True)
class SlideEdit:
    sequence_id: str
    track_id: str
    previous_clip_id: str
    clip_id: str
    next_clip_id: str
    delta: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "slideEdit",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "previousClipId": self.previous_clip_id,
            "clipId": self.clip_id,
            "nextClipId": self.next_clip_id,
            "delta": self.delta.as_dict(),
        }


@dataclass(frozen=True)
class TrimClip:
    sequence_id: str
    track_id: str
    clip_id: str
    timeline_start: RationalTime
    source_start: RationalTime
    source_duration: RationalTime

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "trimClip",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "timelineStart": self.timeline_start.as_dict(),
            "sourceStart": self.source_start.as_dict(),
            "sourceDuration": self.source_duration.as_dict(),
        }


@dataclass(frozen=True)
class SplitClip:
    """Split a clip. For a linked clip, ``linked_ids`` maps every other member
    that strictly contains the position to its right half's ID, and
    ``new_link_id`` names the right-hand group when it has two or more clips."""

    sequence_id: str
    track_id: str
    clip_id: str
    right_clip_id: str
    timeline_position: RationalTime
    linked_ids: tuple[tuple[str, str], ...] = ()
    new_link_id: str | None = None

    def as_dict(self) -> dict[str, Any]:
        return _with_linked_ids({
            "type": "splitClip",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "rightClipId": self.right_clip_id,
            "timelinePosition": self.timeline_position.as_dict(),
        }, self.linked_ids, self.new_link_id)


@dataclass(frozen=True)
class DeleteClip:
    sequence_id: str
    track_id: str
    clip_id: str

    def as_dict(self) -> dict[str, Any]:
        return {
            "type": "deleteClip",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
        }


@dataclass(frozen=True)
class TransactionRequest:
    request_id: str
    expected_revision: int
    label: str
    operations: tuple[Any, ...]
    dry_run: bool = True
    api_version: str = API_VERSION

    def as_dict(self) -> dict[str, Any]:
        if not self.label.strip():
            raise ValueError("label must not be empty")
        if not isinstance(self.expected_revision, int) or self.expected_revision < 0:
            raise ValueError("expected_revision must be a nonnegative integer")
        if not isinstance(self.operations, tuple):
            raise TypeError("operations must be a tuple")
        if not isinstance(self.dry_run, bool):
            raise TypeError("dry_run must be a boolean")
        return {
            "requestId": self.request_id,
            "apiVersion": self.api_version,
            "expectedRevision": self.expected_revision,
            "label": self.label,
            "dryRun": self.dry_run,
            "operations": [operation.as_dict() for operation in self.operations],
        }

    def to_json(self) -> str:
        return json.dumps(self.as_dict(), indent=2, sort_keys=True) + "\n"


def _audio_gain(gain: float) -> float:
    if isinstance(gain, bool) or not isinstance(gain, (int, float)) or not math.isfinite(gain) or not 0 <= gain <= 4:
        raise ValueError("gain must be from 0 to 4")
    return float(gain)


@dataclass(frozen=True)
class SetTrackGain:
    """Set an audio track's linear gain (0 to 4)."""

    sequence_id: str
    track_id: str
    gain: float

    def as_dict(self) -> dict[str, Any]:
        return {"type": "setTrackGain", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "gain": _audio_gain(self.gain)}


@dataclass(frozen=True)
class SetTrackPan:
    """Set an audio track's pan from -1 (left) to 1 (right)."""

    sequence_id: str
    track_id: str
    pan: float

    def as_dict(self) -> dict[str, Any]:
        if isinstance(self.pan, bool) or not isinstance(self.pan, (int, float)) or not math.isfinite(self.pan) \
                or not -1 <= self.pan <= 1:
            raise ValueError("pan must be from -1 to 1")
        return {"type": "setTrackPan", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "pan": float(self.pan)}


@dataclass(frozen=True)
class SetTrackLimiter:
    """Set a pre-fader limiter ceiling in dBFS, or None to bypass."""

    sequence_id: str
    track_id: str
    ceiling_db: float | None

    def as_dict(self) -> dict[str, Any]:
        ceiling = self.ceiling_db
        if ceiling is not None and (isinstance(ceiling, bool) or not isinstance(ceiling, (int, float))
                                    or not -40 <= ceiling <= 0):
            raise ValueError("ceiling_db must be from -40 to 0, or None")
        return {"type": "setTrackLimiter", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "ceilingDb": ceiling}


@dataclass(frozen=True)
class Ducking:
    """How a track ducks under voice tracks."""

    depth_db: float = 12.0
    threshold_db: float = -40.0
    fade_ms: float = 250.0

    def as_dict(self) -> dict[str, Any]:
        values = {"depthDb": (self.depth_db, 1, 40), "thresholdDb": (self.threshold_db, -70, -10),
                  "fadeMs": (self.fade_ms, 10, 2000)}
        for name, (value, low, high) in values.items():
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not low <= value <= high:
                raise ValueError(f"{name} must be from {low} to {high}")
        return {name: float(value) for name, (value, _, _) in values.items()}


@dataclass(frozen=True)
class SetTrackDucking:
    """Mark a voice track, or set how a track ducks under voice tracks."""

    sequence_id: str
    track_id: str
    voice: bool = False
    ducking: Ducking | None = None

    def as_dict(self) -> dict[str, Any]:
        if self.voice and self.ducking is not None:
            raise ValueError("a voice track cannot duck")
        return {"type": "setTrackDucking", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "voice": bool(self.voice),
                "ducking": None if self.ducking is None else self.ducking.as_dict()}


@dataclass(frozen=True)
class SetTrackEffects:
    """Set an audio track's stereo width (0 to 2) and polarity."""

    sequence_id: str
    track_id: str
    stereo_width: float
    invert_polarity: bool

    def as_dict(self) -> dict[str, Any]:
        if isinstance(self.stereo_width, bool) or not isinstance(self.stereo_width, (int, float)) \
                or not 0 <= self.stereo_width <= 2:
            raise ValueError("stereo_width must be from 0 to 2")
        if not isinstance(self.invert_polarity, bool):
            raise TypeError("invert_polarity must be a boolean")
        return {"type": "setTrackEffects", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "stereoWidth": float(self.stereo_width), "invertPolarity": self.invert_polarity}


@dataclass(frozen=True)
class SetTrackSolo:
    """Solo or unsolo an audio track."""

    sequence_id: str
    track_id: str
    solo: bool

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.solo, bool):
            raise TypeError("solo must be a boolean")
        return {"type": "setTrackSolo", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "solo": self.solo}


@dataclass(frozen=True)
class SetClipFades:
    """Set linear fades at an audio clip's start and end."""

    sequence_id: str
    track_id: str
    clip_id: str
    fade_in: RationalTime
    fade_out: RationalTime

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.fade_in, RationalTime) or not isinstance(self.fade_out, RationalTime):
            raise TypeError("fades must be RationalTime")
        if self.fade_in.value < 0 or self.fade_out.value < 0:
            raise ValueError("fades must not be negative")
        return {"type": "setClipFades", "sequenceId": self.sequence_id, "trackId": self.track_id,
                "clipId": self.clip_id, "fadeIn": self.fade_in.as_dict(), "fadeOut": self.fade_out.as_dict()}


@dataclass(frozen=True)
class SetMasterGain:
    """Set a sequence's linear master gain (0 to 4)."""

    sequence_id: str
    gain: float

    def as_dict(self) -> dict[str, Any]:
        return {"type": "setMasterGain", "sequenceId": self.sequence_id, "gain": _audio_gain(self.gain)}


@dataclass(frozen=True)
class SetSequenceFrameRate:
    """Set a sequence's exact frames per second."""

    sequence_id: str
    frame_rate: RationalTime

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.frame_rate, RationalTime) or self.frame_rate.value <= 0:
            raise ValueError("frame_rate must be a positive RationalTime")
        return {"type": "setSequenceFrameRate", "sequenceId": self.sequence_id,
                "frameRate": self.frame_rate.as_dict()}


@dataclass(frozen=True)
class SetSequenceTimecode:
    """Set whether a 29.97 or 59.94 fps sequence shows drop-frame timecode
    (HH:MM:SS;FF); Prism refuses drop-frame at other rates."""

    sequence_id: str
    drop_frame: bool

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.drop_frame, bool):
            raise ValueError("drop_frame must be a boolean")
        return {"type": "setSequenceTimecode", "sequenceId": self.sequence_id,
                "dropFrame": self.drop_frame}
