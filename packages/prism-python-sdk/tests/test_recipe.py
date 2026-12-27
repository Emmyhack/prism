import contextlib
from fractions import Fraction
import io
import json
import os
import tempfile
import unittest
from unittest import mock

from prism import recipe


class RecipeHelperTests(unittest.TestCase):
    def test_exact_times_round_trip(self) -> None:
        self.assertEqual(recipe.exact(Fraction(3, 2)), {"value": 3, "timescale": 2})
        self.assertEqual(recipe.exact("0.25"), {"value": 1, "timescale": 4})
        self.assertEqual(recipe.seconds({"value": 1001, "timescale": 30000}), Fraction(1001, 30000))
        with self.assertRaises(ValueError):
            recipe.exact(Fraction(1, 2**33))

    def test_inputs_keep_decimals_exact_and_project_needs_permission(self) -> None:
        with mock.patch.dict(os.environ, {"PRISM_RECIPE_INPUTS": '{"pad": 0.1}'}, clear=False):
            self.assertEqual(Fraction(recipe.inputs()["pad"]), Fraction(1, 10))
        with mock.patch.dict(os.environ, {}, clear=True):
            with self.assertRaises(PermissionError):
                recipe.project()
        with tempfile.TemporaryDirectory() as directory:
            path = os.path.join(directory, "project.json")
            with open(path, "w", encoding="utf-8") as handle:
                json.dump({"version": 1, "sequences": []}, handle)
            with mock.patch.dict(os.environ, {"PRISM_PROJECT_SNAPSHOT": path}, clear=False):
                self.assertEqual(recipe.project()["version"], 1)

    def test_emit_prints_a_transaction_with_an_optional_export(self) -> None:
        with mock.patch.dict(os.environ, {"PRISM_PROJECT_REVISION": "7"}, clear=False):
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                recipe.emit([{"type": "createSequence", "id": "s", "name": "S"}], "Label")
            transaction = json.loads(out.getvalue())
            self.assertEqual(transaction["expectedRevision"], 7)
            self.assertEqual(transaction["label"], "Label")
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                recipe.emit([], "Export", {"sequenceId": "s", "output": "o.mp4", "preset": "youtube-1080p"})
            answer = json.loads(out.getvalue())
            self.assertEqual(answer["exports"][0]["preset"], "youtube-1080p")
            self.assertFalse(answer["transaction"]["dryRun"])
            several = [{"sequenceId": str(index), "output": f"{index}.mp4", "preset": "youtube-1080p"}
                       for index in range(3)]
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                recipe.emit([], "Pack", exports=several)
            self.assertEqual([item["output"] for item in json.loads(out.getvalue())["exports"]],
                             ["0.mp4", "1.mp4", "2.mp4"])
            with self.assertRaises(ValueError):
                recipe.emit([], "Too many", exports=several * 3)

    def test_export_requests_carry_a_checked_loudness_target(self) -> None:
        self.assertEqual(recipe.export_request("s", "o.mp4", "youtube-1080p"),
                         {"sequenceId": "s", "output": "o.mp4", "preset": "youtube-1080p"})
        self.assertEqual(recipe.export_request("s", "o.mp4", "youtube-1080p", "web")["loudness"], "web")
        self.assertEqual(recipe.export_request("s", "o.mp4", "youtube-1080p", {"lufs": -16})["loudness"],
                         {"lufs": -16.0, "truePeakDbtp": -1.0})
        for bad in ("loud", {"lufs": -2}, {"lufs": -16, "truePeakDbtp": 1}):
            with self.assertRaises(ValueError):
                recipe.export_request("s", "o.mp4", "youtube-1080p", bad)
        self.assertNotIn("loudnessReport", recipe.export_request("s", "o.mp4", "youtube-1080p", "web"))
        self.assertTrue(recipe.export_request("s", "o.mp4", "youtube-1080p", "web",
                                              loudness_report=True)["loudnessReport"])
        with self.assertRaises(ValueError):
            recipe.export_request("s", "o.mp4", "youtube-1080p", loudness_report=True)
        self.assertNotIn("limiter", recipe.export_request("s", "o.mp4", "youtube-1080p", "web"))
        self.assertTrue(recipe.export_request("s", "o.mp4", "youtube-1080p", "web",
                                              limiter=True)["limiter"])
        with self.assertRaises(ValueError):
            recipe.export_request("s", "o.mp4", "youtube-1080p", limiter=True)

    def test_export_requests_carry_checked_caption_options(self) -> None:
        self.assertNotIn("captions", recipe.export_request("s", "o.mp4", "youtube-1080p"))
        request = recipe.export_request("s", "o.mp4", "youtube-1080p",
                                        captions={"burnIn": True, "file": "vtt", "embed": False})
        self.assertEqual(request["captions"], {"burnIn": True, "file": "vtt"})
        for bad in ({"file": "ass"}, {"burn": True}):
            with self.assertRaises(ValueError):
                recipe.export_request("s", "o.mp4", "youtube-1080p", captions=bad)

    def test_caption_tracks_are_distinct_indices(self) -> None:
        request = recipe.export_request("s", "o.mp4", "youtube-1080p",
                                        captions={"embed": True, "tracks": [2, 0]})
        self.assertEqual(request["captions"], {"embed": True, "tracks": [2, 0]})
        for bad in ([], [1, 1], [-1], [True], ["0"], 0):
            with self.assertRaises(ValueError):
                recipe.export_request("s", "o.mp4", "youtube-1080p",
                                      captions={"embed": True, "tracks": bad})

    def test_export_formats_are_checked_against_the_output(self) -> None:
        self.assertNotIn("format", recipe.export_request("s", "o.mp4", "youtube-1080p"))
        request = recipe.export_request("s", "Film.MOV", "youtube-1080p", format="prores-hq")
        self.assertEqual(request["format"], "prores-hq")
        request = recipe.export_request("s", "Film.mov", "youtube-1080p", format="dnxhr-hqx")
        self.assertEqual(request["format"], "dnxhr-hqx")
        self.assertEqual(recipe.export_request("s", "mix.wav", "youtube-1080p", format="wav")["format"], "wav")
        for output, format in (("o.mp4", "prores"), ("o.avi", "avi"), ("o.mp3", "wav")):
            with self.assertRaises(ValueError):
                recipe.export_request("s", output, "youtube-1080p", format=format)


if __name__ == "__main__":
    unittest.main()
