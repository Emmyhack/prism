"""Podcast Cleanup: removes long shared silences, fades every new cut and
levels each speaker's track to a target loudness."""

from fractions import Fraction
import math
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "packages" / "prism-python-sdk" / "src"))

from prism.recipe import emit, exact, export_request, inputs, media_tool, new_id, project, seconds  # noqa: E402

params = inputs()
snapshot = project()
wanted = params.get("sequence") or ""
sequence = next(
    (item for item in snapshot["sequences"] if wanted in ("", item["id"], item["name"])), None)
if sequence is None:
    raise ValueError(f"sequence not found: {wanted}")
min_silence = Fraction(params.get("minSilence", "1"))
threshold_db = Fraction(params.get("thresholdDb", "-40"))
pad = Fraction(params.get("padSeconds", "0.2"))
fade = Fraction(params.get("fadeSeconds", "0.02"))
target_lufs = float(params.get("targetLufs", "-16"))
level = bool(params.get("level", True))
if min_silence <= 2 * pad:
    raise ValueError("minSilence must be longer than twice padSeconds")
media_paths = {media["id"]: media["sourcePath"] for media in snapshot["media"]}
# Silence is found in source time and cut in timeline time, which differ on a
# re-timed clip.
if any(seconds(clip.get("speed", {"value": 1, "timescale": 1})) != 1
       for track in sequence["tracks"] for clip in track["clips"]):
    raise ValueError("podcast cleanup needs every clip at normal speed; set re-timed clips back to 100% first")
frame = 1 / seconds(sequence["frameRate"])
sequence_end = seconds(sequence["duration"])
sequence_id = sequence["id"]


def analyse(path, start, duration, audio_filter):
    """Runs ffmpeg on one source range and returns its diagnostic output."""
    result = subprocess.run(
        [media_tool("ffmpeg"), "-hide_banner", "-nostats", "-ss", f"{float(start):.9f}",
         "-t", f"{float(duration):.9f}", "-i", path, "-map", "0:a:0", "-af", audio_filter,
         "-f", "null", "-"],
        check=True, capture_output=True, text=True, timeout=120,
    )
    return result.stderr


def silences(clip):
    """Silent intervals of one clip, in timeline time."""
    start, duration = seconds(clip["sourceStart"]), seconds(clip["sourceDuration"])
    log = analyse(media_paths[clip["mediaId"]], start, duration,
                  f"silencedetect=noise={float(threshold_db)}dB:d={float(min_silence) / 2}")
    found, opened = [], None
    for kind, value in re.findall(r"silence_(start|end): (-?[0-9.]+)", log):
        moment = min(max(Fraction(value), Fraction(0)), duration)
        if kind == "start":
            opened = moment
        elif opened is not None:
            found.append((opened, moment))
            opened = None
    if opened is not None:
        found.append((opened, duration))
    offset = seconds(clip["timelineStart"])
    return [(offset + a, offset + b) for a, b in found if b > a]


def subtract(spans, holes):
    """`spans` minus `holes`; both sorted lists of (start, end)."""
    result = []
    for start, end in spans:
        cursor = start
        for hole_start, hole_end in holes:
            if hole_end <= cursor or hole_start >= end:
                continue
            if hole_start > cursor:
                result.append((cursor, hole_start))
            cursor = max(cursor, hole_end)
        if cursor < end:
            result.append((cursor, end))
    return result


def intersect(left, right):
    result = []
    for a_start, a_end in left:
        for b_start, b_end in right:
            start, end = max(a_start, b_start), min(a_end, b_end)
            if start < end:
                result.append((start, end))
    return sorted(result)


audio_tracks = [
    track for track in sequence["tracks"]
    if track["kind"] == "audio" and not track["muted"] and track["clips"]
]
if not audio_tracks:
    raise ValueError("the sequence has no audible audio track")

# A range is removable only when every speaker is silent.
shared = [(Fraction(0), sequence_end)]
for track in audio_tracks:
    speech = subtract(
        [(seconds(c["timelineStart"]), seconds(c["timelineStart"]) + seconds(c["sourceDuration"]))
         for c in track["clips"]],
        sorted(span for clip in track["clips"] for span in silences(clip)))
    shared = intersect(shared, subtract([(Fraction(0), sequence_end)], speech))

# Transitions cannot be cut through; keep their neighbourhoods.
clip_starts = {clip["id"]: seconds(clip["timelineStart"])
               for track in sequence["tracks"] for clip in track["clips"]}
protected = sorted(
    (clip_starts[t["incomingClip"]] - seconds(t["duration"]), clip_starts[t["incomingClip"]] + seconds(t["duration"]))
    for t in sequence["transitions"])


def snap_up(time):
    return math.ceil(time / frame) * frame


def snap_down(time):
    return math.floor(time / frame) * frame


cuts = []
for start, end in shared:
    if end - start < min_silence:
        continue
    cut_start = snap_up(start + pad) if start > 0 else Fraction(0)
    cut_end = snap_down(end - pad) if end < sequence_end else sequence_end
    if cut_end - cut_start >= frame and not any(a < cut_end and b > cut_start for a, b in protected):
        cuts.append((cut_start, cut_end))

operations = []
unlocked = [track for track in sequence["tracks"] if not track["locked"]]
target_ids = [track["id"] for track in unlocked]
# Pieces of every audio clip: [id, start, end, cut_at_start, cut_at_end, fade_in, fade_out].
pieces = {
    track["id"]: [[c["id"], seconds(c["timelineStart"]), seconds(c["timelineStart"]) + seconds(c["sourceDuration"]),
                   False, False, seconds(c["fadeIn"]), seconds(c["fadeOut"])] for c in track["clips"]]
    for track in unlocked if track["kind"] == "audio"
}
clip_spans = {
    track["id"]: [(c["id"], seconds(c["timelineStart"]), seconds(c["timelineStart"]) + seconds(c["sourceDuration"]))
                  for c in track["clips"]]
    for track in unlocked
}
# Latest first, so earlier ranges keep their original clip IDs.
for start, end in sorted(cuts, reverse=True):
    split_ids = []
    for track in unlocked:
        for clip_id, clip_start, clip_end in clip_spans[track["id"]]:
            if clip_start < start and clip_end > end:
                tail = new_id()
                split_ids.append({"clipId": clip_id, "newClipId": tail})
                if track["id"] in pieces:
                    for piece in pieces[track["id"]]:
                        if piece[0] == clip_id and piece[1] < start and piece[2] > end:
                            pieces[track["id"]].append([tail, end, piece[2], True, piece[4], Fraction(0), piece[6]])
                            piece[2], piece[4], piece[6] = start, True, Fraction(0)
                            break
    for track_pieces in pieces.values():
        kept = []
        for piece in track_pieces:
            if piece[1] >= start and piece[2] <= end:
                continue
            if piece[1] < start < piece[2] <= end:
                piece[2], piece[4], piece[6] = start, True, Fraction(0)
            elif start <= piece[1] < end < piece[2]:
                piece[1], piece[3], piece[5] = end, True, Fraction(0)
            kept.append(piece)
        track_pieces[:] = kept
    operations.append({"type": "extractRange", "sequenceId": sequence_id, "trackIds": target_ids,
                       "start": exact(start), "end": exact(end), "splitIds": split_ids})

# Short fades on every new cut so edits do not click.
for track_id, track_pieces in pieces.items():
    for clip_id, start, end, cut_in, cut_out, fade_in, fade_out in track_pieces:
        if not (cut_in or cut_out):
            continue
        limit = (end - start) / 2
        new_in = min(fade, limit) if cut_in else fade_in
        new_out = min(fade, limit) if cut_out else fade_out
        if new_in + new_out > end - start:
            continue
        operations.append({"type": "setClipFades", "sequenceId": sequence_id, "trackId": track_id,
                           "clipId": clip_id, "fadeIn": exact(new_in), "fadeOut": exact(new_out)})

# Level each speaker to the target loudness.
if level:
    for track in audio_tracks:
        energy, total = 0.0, Fraction(0)
        for clip in track["clips"]:
            duration = seconds(clip["sourceDuration"])
            log = analyse(media_paths[clip["mediaId"]], seconds(clip["sourceStart"]), duration,
                          "ebur128=framelog=quiet")
            match = re.findall(r"I:\s+(-?[0-9.]+) LUFS", log)
            if match and float(match[-1]) > -70:
                energy += float(duration) * 10 ** (float(match[-1]) / 10)
                total += duration
        if total == 0:
            continue
        loudness = 10 * math.log10(energy / float(total))
        gain = min(4.0, max(0.0, float(track["gain"]) * 10 ** ((target_lufs - loudness) / 20)))
        operations.append({"type": "setTrackGain", "sequenceId": sequence_id, "trackId": track["id"],
                           "gain": round(gain, 6)})

if not operations:
    raise ValueError("nothing to clean up: no shared silence and leveling is off")
output = params.get("output") or ""
# The whole mix, normalised to the speakers' target with a -1 dBTP ceiling.
loudness = {"lufs": target_lufs} if params.get("normaliseExport") else None
# A report beside the export, when normalising.
report = bool(params.get("loudnessReport")) and loudness is not None
# Peaks limited, when normalising, so speech reaches the target.
limit = bool(params.get("limitPeaks")) and loudness is not None
emit(operations, "Podcast Cleanup",
     export_request(sequence_id, output, params.get("preset") or "youtube-1080p", loudness,
                    loudness_report=report, limiter=limit)
     if output else None)
