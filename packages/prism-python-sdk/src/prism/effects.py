"""Video and audio clip effects, colour wheels and curves, and LUTs for the
Prism protocol (re-exported by `prism.protocol` and `prism`)."""

from __future__ import annotations

from dataclasses import dataclass, field
import math
from typing import Any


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
    "antiFlicker": {"amount": (0.0, 1.0)},
    "pathMask": {"feather": (0.0, 0.5), "expansion": (-0.5, 0.5), "invert": (0.0, 1.0)},
    "mask": {"centerX": (0.0, 1.0), "centerY": (0.0, 1.0), "width": (0.0, 2.0), "height": (0.0, 2.0), "roundness": (0.0, 1.0), "feather": (0.0, 1.0), "invert": (0.0, 1.0)},
    "tone": {"highlights": (-1.0, 1.0), "shadows": (-1.0, 1.0), "whites": (-1.0, 1.0), "blacks": (-1.0, 1.0)},
    "shapedVignette": {"amount": (0.0, 1.0), "midpoint": (0.0, 1.0), "roundness": (0.0, 1.0), "feather": (0.0, 1.0)},
    "hslSecondary": {
        "keyHue": (0.0, 360.0), "keySaturation": (0.0, 1.0), "keyLightness": (0.0, 1.0), "range": (0.01, 1.0),
        "softness": (0.0, 1.0), "hue": (-180.0, 180.0), "saturation": (-1.0, 1.0), "brightness": (-1.0, 1.0),
    },
    "colorWheels": {},
    "curves": {},
    "lut": {},
    "hueSaturation": {},
    "colourMatch": {},
    "invert": {"amount": (0.0, 1.0)},
    "posterize": {"levels": (2.0, 32.0)},
    "mosaic": {"size": (2.0, 200.0)},
    "directionalBlur": {"angle": (0.0, 360.0), "length": (0.0, 100.0)},
    "tint": {"amount": (0.0, 1.0)},
    "flip": {"horizontal": (0.0, 1.0), "vertical": (0.0, 1.0)},
    "crop": {"left": (0.0, 1.0), "top": (0.0, 1.0), "right": (0.0, 1.0), "bottom": (0.0, 1.0)},
    "findEdges": {},
    "emboss": {},
    "lensDistortion": {"curvature": (-1.0, 1.0)},
    "gamma": {"gamma": (0.1, 10.0)},
    "cornerPin": {},
    "vibrance": {"amount": (-2.0, 2.0)},
    "chromaticAberration": {"amount": (0.0, 50.0)},
    "refineEdge": {"choke": (-20.0, 20.0), "soften": (0.0, 30.0), "contrast": (0.0, 1.0)},
    "lumaMask": {"low": (0.0, 1.0), "high": (0.0, 1.0), "softness": (0.0, 1.0), "invert": (0.0, 1.0)},
    "colourMask": {"keyHue": (0.0, 360.0), "keySaturation": (0.0, 1.0), "keyLightness": (0.0, 1.0),
                   "range": (0.01, 1.0), "softness": (0.0, 1.0), "invert": (0.0, 1.0)},
    "chromaKey": {"keyHue": (0.0, 360.0), "keySaturation": (0.0, 1.0), "keyLightness": (0.0, 1.0),
                  "range": (0.01, 1.0), "softness": (0.0, 1.0), "spill": (0.0, 1.0)},
    "stabilise": {"smoothing": (0.0, 1.0), "crop": (0.0, 1.0)},
}

# Settings that are lists of numbers: their length and each number's range.
_VIDEO_EFFECT_LISTS: dict[str, dict[str, tuple[int, float, float]]] = {
    "tint": {"black": (3, 0.0, 1.0), "white": (3, 0.0, 1.0)},
    "cornerPin": {"corners": (8, -1.0, 2.0)},
}

# Effects whose every setting has a default, so any may be left out.
_OPTIONAL_SETTINGS = (
    "basicColor", "tone", "shapedVignette", "hslSecondary", "mask", "invert", "posterize", "mosaic",
    "directionalBlur", "tint", "flip", "crop", "lensDistortion", "gamma", "vibrance", "chromaticAberration",
    "refineEdge", "lumaMask", "colourMask", "chromaKey", "stabilise",
)

# Colour Wheels' wheels and Curves' curves; any left out are neutral.
COLOR_WHEELS = ("shadows", "midtones", "highlights")
CURVES = ("master", "red", "green", "blue")


def _number(value: Any, low: float, high: float, what: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) \
            or not low <= value <= high:
        raise ValueError(f"{what} must be from {low:g} to {high:g}")
    return float(value)


# Hue/Saturation's colour ranges; any left out are unchanged.
HUE_RANGES = ("reds", "yellows", "greens", "cyans", "blues", "magentas")


def _hue_ranges(settings: dict[str, Any]) -> dict[str, Any]:
    unknown = sorted(set(settings) - set(HUE_RANGES))
    if unknown:
        raise ValueError(f"hueSaturation has no setting {unknown[0]!r}")
    values: dict[str, Any] = {}
    for name, value in settings.items():
        if not isinstance(value, dict) or set(value) - {"hue", "saturation", "luminance"}:
            raise ValueError(f"hueSaturation {name} accepts hue, saturation and luminance")
        values[name] = {
            "hue": _number(value.get("hue", 0.0), -180.0, 180.0, f"hueSaturation {name} hue"),
            "saturation": _number(value.get("saturation", 0.0), -1.0, 1.0, f"hueSaturation {name} saturation"),
            "luminance": _number(value.get("luminance", 0.0), -1.0, 1.0, f"hueSaturation {name} luminance"),
        }
    return values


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
    limits_next: bool = False
    """For a mask or pathMask: limit the next effect below to the mask's
    inside instead of cutting the clip (docs/QUESTIONS.md, "Masks that limit
    an effect")."""

    def as_dict(self) -> dict[str, Any]:
        if not isinstance(self.limits_next, bool):
            raise ValueError("limits_next must be a boolean")
        if self.limits_next and self.type not in ("mask", "pathMask"):
            raise ValueError("only a mask or pathMask can limit the next effect")
        effect = self._body()
        if self.limits_next:
            effect["limitsNext"] = True
        return effect

    def _body(self) -> dict[str, Any]:
        ranges = _VIDEO_EFFECTS.get(self.type)
        if ranges is None:
            raise ValueError(f"unknown video effect {self.type!r}")
        if self.type == "lut":
            lut_id = self.settings.get("lutId")
            if not set(self.settings) <= {"lutId", "intensity"} or not isinstance(lut_id, str) or not lut_id:
                raise ValueError("lut needs 'lutId' (the id given to AddLut) and optionally 'intensity'")
            effect = {"type": "lut", "enabled": self.enabled, "lutId": lut_id}
            if "intensity" in self.settings:
                effect["intensity"] = _number(self.settings["intensity"], 0.0, 1.0, "lut intensity")
            return effect
        if self.type == "colourMatch":
            unknown = sorted(set(self.settings) - {"gain", "offset"})
            if unknown:
                raise ValueError(f"colourMatch has no setting {unknown[0]!r}")
            effect: dict[str, Any] = {"type": "colourMatch", "enabled": self.enabled}
            for name, low, high in (("gain", 0.25, 4.0), ("offset", -1.0, 1.0)):
                if name in self.settings:
                    value = self.settings[name]
                    if not isinstance(value, (list, tuple)) or len(value) != 3:
                        raise ValueError(f"colourMatch {name} needs red, green and blue values")
                    effect[name] = [_number(part, low, high, f"colourMatch {name}") for part in value]
            return effect
        if self.type == "pathMask":
            settings = dict(self.settings)
            effect = {"type": "pathMask", "enabled": self.enabled, "points": _path_points(settings.pop("points", None))}
            if "shapes" in settings:
                effect["shapes"] = _path_shapes(settings.pop("shapes"), len(effect["points"]))
            for name, value in settings.items():
                if name not in ranges:
                    raise ValueError(f"pathMask has no setting {name!r}")
                effect[name] = _number(value, *ranges[name], f"pathMask {name}")
            return effect
        if self.type == "hueSaturation":
            return {"type": self.type, "enabled": self.enabled, **_hue_ranges(self.settings)}
        if self.type in ("colorWheels", "curves"):
            return {"type": self.type, "enabled": self.enabled, **_wheels_and_curves(self.type, self.settings)}
        lists = _VIDEO_EFFECT_LISTS.get(self.type, {})
        unknown = sorted(set(self.settings) - set(ranges) - set(lists))
        if unknown:
            raise ValueError(f"{self.type} has no setting {unknown[0]!r}")
        values: dict[str, Any] = {}
        for name, (length, low, high) in lists.items():
            if name in self.settings:
                value = self.settings[name]
                if not isinstance(value, (list, tuple)) or len(value) != length:
                    raise ValueError(f"{self.type} {name} needs {length} numbers")
                values[name] = [_number(part, low, high, f"{self.type} {name}") for part in value]
        for name, (low, high) in ranges.items():
            if name not in self.settings:
                if self.type in _OPTIONAL_SETTINGS:
                    continue
                raise ValueError(f"{self.type} needs {name!r}")
            value = self.settings[name]
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) \
                    or not low <= value <= high:
                raise ValueError(f"{self.type} {name} must be from {low:g} to {high:g}")
            values[name] = float(value)
        return {"type": self.type, "enabled": self.enabled, **values}


def _path_shapes(shapes: Any, point_count: int) -> list[dict[str, Any]]:
    """A path mask's shapes: up to 4 runs of the points, in order, each of at
    least 3 points with a mode (`add`, `subtract` or `intersect`; the first
    adds), together using every point."""
    if not isinstance(shapes, (list, tuple)) or not 1 <= len(shapes) <= 4:
        raise ValueError("pathMask shapes are 1 to 4 shapes")
    checked = []
    for index, shape in enumerate(shapes):
        if not isinstance(shape, dict) or set(shape) != {"points", "mode"}:
            raise ValueError("each pathMask shape has exactly 'points' and 'mode'")
        points, mode = shape["points"], shape["mode"]
        if isinstance(points, bool) or not isinstance(points, int) or points < 3:
            raise ValueError("each pathMask shape has at least 3 points")
        if mode not in ("add", "subtract", "intersect"):
            raise ValueError("a pathMask shape's mode is 'add', 'subtract' or 'intersect'")
        if index == 0 and mode != "add":
            raise ValueError("the first pathMask shape adds")
        checked.append({"points": points, "mode": mode})
    if sum(shape["points"] for shape in checked) != point_count:
        raise ValueError("pathMask shapes must use every point")
    return checked


# A path mask point's ranges other than its handles' -2 to 2.
_POINT_RANGES = {"x": (-1.0, 2.0), "y": (-1.0, 2.0), "feather": (0.0, 0.5)}


def _path_points(points: Any) -> list[dict[str, float]]:
    """A path mask's 3 to 16 points: `x` and `y` from -1 to 2 (picture
    fractions), optional bezier handles `inX`, `inY`, `outX`, `outY` from -2 to 2,
    and an optional `feather` from 0 to 0.5 added to the mask's own at the point."""
    if not isinstance(points, (list, tuple)) or not 3 <= len(points) <= 16:
        raise ValueError("pathMask needs 3 to 16 points")
    checked = []
    for point in points:
        if not isinstance(point, dict) or "x" not in point or "y" not in point:
            raise ValueError("each pathMask point needs 'x' and 'y'")
        unknown = sorted(set(point) - {"x", "y", "inX", "inY", "outX", "outY", "feather"})
        if unknown:
            raise ValueError(f"pathMask points have no {unknown[0]!r}")
        checked.append({
            name: _number(value, *_POINT_RANGES.get(name, (-2.0, 2.0)), f"pathMask point {name}")
            for name, value in point.items()
        })
    return checked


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
class SetAudioPlugin:
    """Lists or changes a CLAP plugin effect's plugin and settings under `id`,
    which a `plugin` AudioEffect names. `params` maps the plugin's parameter
    ids to values in its own units; parameters not listed stay at their
    defaults. An entry no effect uses is dropped when the transaction
    commits, so set it in the same transaction as the effect stack."""

    id: str
    path: str
    plugin_id: str
    name: str = ""
    params: dict[int, float] = field(default_factory=dict)

    def as_dict(self) -> dict[str, Any]:
        if not self.path.strip():
            raise ValueError("path is required")
        if not self.plugin_id.strip():
            raise ValueError("plugin_id is required")
        params = []
        for param_id, value in self.params.items():
            if isinstance(param_id, bool) or not isinstance(param_id, int) or not 0 <= param_id <= 0xFFFFFFFF:
                raise ValueError("param ids are whole numbers")
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
                raise ValueError(f"param {param_id} is not a number")
            params.append({"id": param_id, "value": float(value)})
        return {
            "type": "setAudioPlugin",
            "id": self.id,
            "path": self.path,
            "pluginId": self.plugin_id,
            "name": self.name,
            "params": params,
        }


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
    "noiseReduction": {"reductionDb": (0.0, 40.0, 12.0), "sensitivityDb": (0.0, 20.0, 6.0)},
    "humRemoval": {"frequencyHz": (40.0, 70.0, 50.0), "harmonics": (1.0, 8.0, 4.0), "reductionDb": (0.0, 60.0, 30.0)},
    "deEsser": {"frequencyHz": (3000.0, 10000.0, 6000.0), "thresholdDb": (-60.0, 0.0, -30.0), "reductionDb": (0.0, 24.0, 8.0)},
    "reverb": {"size": (0.0, 1.0, 0.5), "damping": (0.0, 1.0, 0.5), "mix": (0.0, 100.0, 20.0)},
    "enhanceSpeech": {"amount": (0.0, 100.0, 70.0)},
}


@dataclass(frozen=True)
class AudioEffect:
    """One audio clip effect: `type` is highPass (cutoffHz 20-1000), equalizer
    (lowDb, midDb, highDb, each -15 to 15, default 0), compressor
    (thresholdDb -60 to 0, ratio 1-20, makeupDb 0-24, default 0) or
    noiseReduction (reductionDb 0-40, default 12; sensitivityDb 0-20,
    default 6), humRemoval (frequencyHz 40-70, default 50; harmonics 1-8,
    default 4; reductionDb 0-60, default 30), deEsser (frequencyHz
    3000-10000, default 6000; thresholdDb -60-0, default -30; reductionDb
    0-24, default 8), reverb (size 0-1, default 0.5; damping 0-1, default
    0.5; mix 0-100 %, default 20), enhanceSpeech (amount 0-100 %, default
    70) or plugin (a CLAP plugin: `plugin` names the entry SetAudioPlugin
    lists, and `settings` stays empty).
    `enabled=False` bypasses it but keeps its settings."""

    type: str
    settings: dict[str, float] = field(default_factory=dict)
    enabled: bool = True
    plugin: str | None = None

    def as_dict(self) -> dict[str, Any]:
        if self.type == "plugin":
            if not self.plugin or self.settings:
                raise ValueError("plugin needs only plugin (the id given to SetAudioPlugin)")
            return {"type": "plugin", "enabled": self.enabled, "plugin": self.plugin}
        if self.plugin is not None:
            raise ValueError(f"{self.type} takes no plugin")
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
class SetTrackAudioEffects:
    """Replaces an audio track's insert effects, in the order they apply before
    its fader; `()` removes them. A track holds at most 5."""

    sequence_id: str
    track_id: str
    effects: tuple[AudioEffect, ...]

    def as_dict(self) -> dict[str, Any]:
        if len(self.effects) > 5:
            raise ValueError("a track can carry at most 5 insert effects")
        return {
            "type": "setTrackAudioEffects",
            "sequenceId": self.sequence_id,
            "trackId": self.track_id,
            "effects": [effect.as_dict() for effect in self.effects],
        }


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
