"""Builders for Prism's language-neutral transaction envelope."""

from __future__ import annotations

from dataclasses import dataclass, field
import json
import math
from typing import Any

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
        if self.kind != "dissolve":
            raise ValueError("kind must be dissolve")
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


@dataclass(frozen=True)
class SetClipKeyframe:
    sequence_id: str
    track_id: str
    clip_id: str
    property: Any
    time: "RationalTime"
    value: float
    interpolation: str = "linear"

    def as_dict(self) -> dict[str, Any]:
        interpolations = {"hold", "linear", "easeIn", "easeOut", "easeInOut"}
        _check_keyframe_property(self.property)
        if not isinstance(self.time, RationalTime):
            raise TypeError("time must be RationalTime")
        if not isinstance(self.value, (int, float)) or not math.isfinite(self.value):
            raise ValueError("keyframe value must be finite")
        if self.interpolation not in interpolations:
            raise ValueError("unsupported keyframe interpolation")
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


# Each video effect's settings and their ranges (`docs/QUESTIONS.md`, "Video effects").
_VIDEO_EFFECTS: dict[str, dict[str, tuple[float, float]]] = {
    "basicColor": {
        "exposure": (-4.0, 4.0), "contrast": (-1.0, 1.0), "saturation": (-1.0, 1.0),
        "temperature": (-1.0, 1.0), "tint": (-1.0, 1.0),
    },
    "gaussianBlur": {"radius": (0.0, 100.0)},
    "sharpen": {"amount": (0.0, 3.0)},
    "blackAndWhite": {},
    "vignette": {"amount": (0.0, 1.0)},
    "colorWheels": {},
    "curves": {},
    "lut": {},
}

# Colour Wheels' wheels and Curves' curves; any left out are neutral.
COLOR_WHEELS = ("shadows", "midtones", "highlights")
CURVES = ("master", "red", "green", "blue")


def _number(value: Any, low: float, high: float, what: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) \
            or not low <= value <= high:
        raise ValueError(f"{what} must be from {low:g} to {high:g}")
    return float(value)


def _wheels_and_curves(kind: str, settings: dict[str, Any]) -> dict[str, Any]:
    names = COLOR_WHEELS if kind == "colorWheels" else CURVES
    unknown = sorted(set(settings) - set(names))
    if unknown:
        raise ValueError(f"{kind} has no setting {unknown[0]!r}")
    values: dict[str, Any] = {}
    for name, value in settings.items():
        if kind == "colorWheels":
            if not isinstance(value, dict) or set(value) - {"hue", "amount", "lightness"}:
                raise ValueError(f"colorWheels {name} accepts hue, amount and lightness")
            values[name] = {
                "hue": _number(value.get("hue", 0.0), 0.0, 360.0, f"colorWheels {name} hue"),
                "amount": _number(value.get("amount", 0.0), 0.0, 1.0, f"colorWheels {name} amount"),
            }
            if "lightness" in value:
                values[name]["lightness"] = _number(value["lightness"], -1.0, 1.0, f"colorWheels {name} lightness")
        else:
            if not isinstance(value, (list, tuple)) or len(value) != 5:
                raise ValueError(f"curves {name} needs five points")
            values[name] = [_number(point, 0.0, 1.0, f"curves {name} points") for point in value]
    return values


@dataclass(frozen=True)
class VideoEffect:
    """One video effect: `type` is basicColor, gaussianBlur, sharpen, blackAndWhite,
    vignette, colorWheels or curves, with its settings by name (Basic Colour
    settings default to 0). Colour Wheels settings are `shadows`, `midtones` and
    `highlights`, each `{"hue": 0-360, "amount": 0-1}`; Curves settings are
    `master`, `red`, `green` and `blue`, each five outputs 0-1 at inputs 0, 0.25,
    0.5, 0.75 and 1. Wheels and curves left out are neutral. `enabled=False`
    bypasses it but keeps its settings."""

    type: str
    settings: dict[str, Any] = field(default_factory=dict)
    enabled: bool = True

    def as_dict(self) -> dict[str, Any]:
        ranges = _VIDEO_EFFECTS.get(self.type)
        if ranges is None:
            raise ValueError(f"unknown video effect {self.type!r}")
        if self.type == "lut":
            lut_id = self.settings.get("lutId")
            if set(self.settings) != {"lutId"} or not isinstance(lut_id, str) or not lut_id:
                raise ValueError("lut needs only 'lutId', the id given to AddLut")
            return {"type": "lut", "enabled": self.enabled, "lutId": lut_id}
        if self.type in ("colorWheels", "curves"):
            return {"type": self.type, "enabled": self.enabled, **_wheels_and_curves(self.type, self.settings)}
        unknown = sorted(set(self.settings) - set(ranges))
        if unknown:
            raise ValueError(f"{self.type} has no setting {unknown[0]!r}")
        values: dict[str, float] = {}
        for name, (low, high) in ranges.items():
            if name not in self.settings:
                if self.type == "basicColor":
                    continue
                raise ValueError(f"{self.type} needs {name!r}")
            value = self.settings[name]
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) \
                    or not low <= value <= high:
                raise ValueError(f"{self.type} {name} must be from {low:g} to {high:g}")
            values[name] = float(value)
        return {"type": self.type, "enabled": self.enabled, **values}


@dataclass(frozen=True)
class AddLut:
    """Lists a LUT file (`.cube` or `.3dl`) under `id` for `lut` effects. A LUT no
    effect uses is dropped when the transaction commits, so add it in the same
    transaction as the SetClipEffects that uses it."""

    id: str
    source_path: str

    def as_dict(self) -> dict[str, Any]:
        if not self.source_path.strip():
            raise ValueError("source_path is required")
        return {"type": "addLut", "id": self.id, "sourcePath": self.source_path}


@dataclass(frozen=True)
class RelinkLut:
    """Points a listed LUT at another file; every clip using it follows."""

    id: str
    source_path: str

    def as_dict(self) -> dict[str, Any]:
        if not self.source_path.strip():
            raise ValueError("source_path is required")
        return {"type": "relinkLut", "id": self.id, "sourcePath": self.source_path}


# Each audio effect's settings, ranges and defaults (`docs/QUESTIONS.md`,
# "Audio clip effects"); a setting without a default is required.
_AUDIO_EFFECTS: dict[str, dict[str, tuple[float, float, float | None]]] = {
    "highPass": {"cutoffHz": (20.0, 1000.0, None)},
    "equalizer": {"lowDb": (-15.0, 15.0, 0.0), "midDb": (-15.0, 15.0, 0.0), "highDb": (-15.0, 15.0, 0.0)},
    "compressor": {"thresholdDb": (-60.0, 0.0, None), "ratio": (1.0, 20.0, None), "makeupDb": (0.0, 24.0, 0.0)},
}


@dataclass(frozen=True)
class AudioEffect:
    """One audio clip effect: `type` is highPass (cutoffHz 20-1000), equalizer
    (lowDb, midDb, highDb, each -15 to 15, default 0) or compressor
    (thresholdDb -60 to 0, ratio 1-20, makeupDb 0-24, default 0).
    `enabled=False` bypasses it but keeps its settings."""

    type: str
    settings: dict[str, float] = field(default_factory=dict)
    enabled: bool = True

    def as_dict(self) -> dict[str, Any]:
        ranges = _AUDIO_EFFECTS.get(self.type)
        if ranges is None:
            raise ValueError(f"unknown audio effect {self.type!r}")
        unknown = sorted(set(self.settings) - set(ranges))
        if unknown:
            raise ValueError(f"{self.type} has no setting {unknown[0]!r}")
        values: dict[str, float] = {}
        for name, (low, high, default) in ranges.items():
            if name not in self.settings:
                if default is None:
                    raise ValueError(f"{self.type} needs {name!r}")
                values[name] = default
                continue
            values[name] = _number(self.settings[name], low, high, f"{self.type} {name}")
        return {"type": self.type, "enabled": self.enabled, **values}


@dataclass(frozen=True)
class SetClipAudioEffects:
    """Replaces an audio clip's effects, in the order they apply; `()` removes them."""

    sequence_id: str
    track_id: str
    clip_id: str
    effects: tuple[AudioEffect, ...]

    def as_dict(self) -> dict[str, Any]:
        if len(self.effects) > 8:
            raise ValueError("a clip can carry at most 8 audio effects")
        return {
            "type": "setClipAudioEffects",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "effects": [effect.as_dict() for effect in self.effects],
        }


@dataclass(frozen=True)
class SetClipEffects:
    """Replaces a video clip's effects, in the order they apply; `()` removes them."""

    sequence_id: str
    track_id: str
    clip_id: str
    effects: tuple[VideoEffect, ...]

    def as_dict(self) -> dict[str, Any]:
        if len(self.effects) > 16:
            raise ValueError("a clip can carry at most 16 effects")
        return {
            "type": "setClipEffects",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "clipId": self.clip_id,
            "effects": [effect.as_dict() for effect in self.effects],
        }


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
    """One caption: `text` shown from `start` for `duration` (lines split by \\n)."""

    id: str
    start: RationalTime
    duration: RationalTime
    text: str

    def as_dict(self) -> dict[str, Any]:
        if not self.text.strip():
            raise ValueError("caption text must not be empty")
        return {"id": self.id, "start": self.start.as_dict(), "duration": self.duration.as_dict(), "text": self.text}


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
