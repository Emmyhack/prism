"""Helpers for first-party and user recipes.

A recipe reads its inputs and, with the ``project.read`` permission, a
read-only snapshot of the project in protocol shape (never storage details).
It answers with one transaction (and optionally one export) printed as JSON;
the host validates permissions, the revision and every operation before
anything changes.
"""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction
import json
import os
from pathlib import Path
import subprocess
from typing import Any
import uuid

__all__ = [
    "emit", "exact", "inputs", "media_tool", "new_id", "probe", "project", "revision", "seconds",
]

_MAX_TIMESCALE = 2**32 - 1


def inputs() -> dict[str, Any]:
    """The validated recipe inputs; decimals stay exact."""
    return json.loads(os.environ.get("PRISM_RECIPE_INPUTS", "{}"), parse_float=Decimal)


def revision() -> int:
    """The project revision the transaction must expect."""
    return int(os.environ["PRISM_PROJECT_REVISION"])


def project() -> dict[str, Any]:
    """The read-only project snapshot (requires the project.read permission)."""
    path = os.environ.get("PRISM_PROJECT_SNAPSHOT")
    if not path:
        raise PermissionError("the project snapshot needs the project.read permission")
    return json.loads(Path(path).read_text(encoding="utf-8"), parse_float=Decimal)


def exact(value: Any) -> dict[str, int]:
    """An exact protocol time from a Fraction, int, Decimal or decimal string."""
    fraction = Fraction(value)
    if fraction.denominator > _MAX_TIMESCALE:
        raise ValueError(f"time {value} needs a timescale above 2^32 - 1")
    return {"value": fraction.numerator, "timescale": fraction.denominator}


def seconds(time: dict[str, int]) -> Fraction:
    """A protocol time as an exact Fraction of seconds."""
    return Fraction(int(time["value"]), int(time["timescale"]))


def new_id() -> str:
    """A fresh object ID for operations that create objects."""
    return str(uuid.uuid4())


def media_tool(name: str) -> str:
    """The configured ffmpeg or ffprobe executable."""
    variable = {"ffmpeg": "PRISM_FFMPEG", "ffprobe": "PRISM_FFPROBE"}[name]
    executable = os.environ.get(variable)
    if not executable:
        raise RuntimeError(f"{variable} is not set")
    return executable


def probe(path: str | Path) -> dict[str, Any]:
    """Duration (exact; None for still images), video size and audio presence of a media file."""
    result = subprocess.run(
        [media_tool("ffprobe"), "-v", "error", "-show_entries",
         "format=duration:stream=codec_type,width,height,channels", "-of", "json", str(path)],
        check=True, capture_output=True, text=True, timeout=30,
    )
    metadata = json.loads(result.stdout, parse_float=Decimal)
    streams = metadata.get("streams", [])
    video = next((stream for stream in streams if stream.get("codec_type") == "video"), None)
    audio = next((stream for stream in streams if stream.get("codec_type") == "audio"), None)
    return {
        "duration": (Fraction(Decimal(metadata["format"]["duration"]))
                     if metadata.get("format", {}).get("duration") else None),
        "width": int(video["width"]) if video else None,
        "height": int(video["height"]) if video else None,
        "has_video": video is not None,
        "has_audio": audio is not None,
        "channels": int(audio.get("channels", 2)) if audio else 0,
    }


EXPORT_FORMATS = {
    "h264": "mp4", "h265": "mp4", "prores-hq": "mov", "prores": "mov", "prores-lt": "mov",
    "prores-proxy": "mov", "dnxhr-hqx": "mov", "dnxhr-hq": "mov", "dnxhr-sq": "mov",
    "dnxhr-lb": "mov", "dnxhr-444": "mov", "vp9": "webm", "wav": "wav", "mp3": "mp3",
}
"""Export formats (docs/QUESTIONS.md, "Export formats") and the extension each writes."""


def export_request(sequence_id: str, output: str, preset: str,
                   loudness: str | dict[str, float] | None = None,
                   loudness_report: bool = False, limiter: bool = False,
                   captions: dict[str, Any] | None = None,
                   format: str | None = None) -> dict[str, Any]:  # noqa: A002
    """One export for ``emit``. ``loudness`` normalises the mix: ``"web"``
    (-14 LUFS), ``"broadcast"`` (-23 LUFS), or ``{"lufs": -40 to -5,
    "truePeakDbtp": -12 to 0 (default -1)}``. ``loudness_report`` also
    writes ``<name>.loudness.txt`` beside the output, and ``limiter`` lets a
    true-peak limiter turn peaks down (up to 12 dB) so the mix reaches the
    target; both need ``loudness``. ``captions`` is ``{"burnIn": bool,
    "file": "srt" | "vtt", "embed": bool, "tracks": [int]}``: burn the shown
    caption tracks in, write a caption file per track beside the output,
    and/or embed each track as a subtitle stream; ``tracks`` limits the file
    and the streams to those track indices. ``format`` is one of
    ``EXPORT_FORMATS`` (H.264 MP4 when left out); ``output`` must end in its
    extension, and ``wav`` and ``mp3`` take only caption files."""
    request: dict[str, Any] = {"sequenceId": sequence_id, "output": output, "preset": preset}
    if format is not None:
        extension = EXPORT_FORMATS.get(format)
        if extension is None:
            raise ValueError(f"unknown export format {format!r}")
        if not output.lower().endswith("." + extension):
            raise ValueError(f"a {format} export ends in .{extension}")
        request["format"] = format
    if captions is not None:
        request["captions"] = caption_options(captions)
    if loudness_report:
        if loudness is None:
            raise ValueError("loudness_report needs a loudness target")
        request["loudnessReport"] = True
    if limiter:
        if loudness is None:
            raise ValueError("limiter needs a loudness target")
        request["limiter"] = True
    if loudness is None:
        return request
    if isinstance(loudness, str):
        if loudness not in ("web", "broadcast"):
            raise ValueError(f"unknown loudness target {loudness!r}")
        request["loudness"] = loudness
        return request
    lufs = float(loudness["lufs"])
    ceiling = float(loudness.get("truePeakDbtp", -1.0))
    if not (-40.0 <= lufs <= -5.0 and -12.0 <= ceiling <= 0.0):
        raise ValueError("loudness needs -40 to -5 LUFS and a -12 to 0 dBTP ceiling")
    request["loudness"] = {"lufs": lufs, "truePeakDbtp": ceiling}
    return request


def caption_options(captions: dict[str, Any]) -> dict[str, Any]:
    """Checks an export's ``captions`` options and keeps the ones set."""
    unknown = set(captions) - {"burnIn", "file", "embed", "tracks"}
    if unknown:
        raise ValueError(f"unknown caption options {sorted(unknown)}")
    file = captions.get("file")
    if file is not None and file not in ("srt", "vtt"):
        raise ValueError(f"unknown caption file {file!r}; use 'srt' or 'vtt'")
    options: dict[str, Any] = {}
    if captions.get("burnIn"):
        options["burnIn"] = True
    if file is not None:
        options["file"] = file
    if captions.get("embed"):
        options["embed"] = True
    tracks = captions.get("tracks")
    if tracks is not None:
        if (not isinstance(tracks, list) or not tracks
                or any(isinstance(index, bool) or not isinstance(index, int) or index < 0
                       for index in tracks)
                or len(set(tracks)) != len(tracks)):
            raise ValueError("caption tracks must be a non-empty list of distinct track indices")
        options["tracks"] = list(tracks)
    return options


def emit(operations: list[dict[str, Any]], label: str, export: dict[str, Any] | None = None,
         dry_run: bool = False, exports: list[dict[str, Any]] | None = None) -> None:
    """Prints the recipe's answer: one transaction and up to eight exports
    (``export`` for one, ``exports`` for several, run in order)."""
    transaction = {
        "requestId": new_id(), "apiVersion": "1", "expectedRevision": revision(),
        "label": label, "dryRun": dry_run, "operations": operations,
    }
    every = ([export] if export is not None else []) + list(exports or [])
    if len(every) > 8:
        raise ValueError("a recipe may request at most 8 exports")
    answer: dict[str, Any] = {"transaction": transaction}
    if every:
        answer["exports"] = every
    print(json.dumps(answer if every else transaction, separators=(",", ":")))
