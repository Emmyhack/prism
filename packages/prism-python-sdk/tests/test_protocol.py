import unittest

from prism import (
    MulticamAngle, CreateMulticamSource, RemoveMulticamSource, SetMulticamSound, SetClipAngle,
    RgbaColor, SetTitleAnimation, SetTitleStyle, TitleAnimation, TitleMove, TitleShadow, TitleShape, TitleStroke, TitleStyle, bezier_ease,
    AddLut, RelinkLut, SetAudioPlugin, AudioEffect, SetClipAudioEffects, SetTrackAudioEffects, effect_property, API_VERSION, VideoEffect, SetClipEffects, AddCaption, AddCaptionTrack, SelectCaptionTrack, RenameCaptionTrack, DeleteCaptionTrack, ShowCaptionTrackWith, SetCaptionTrackLanguage, CaptionOutline, CaptionStyle, CAPTION_STYLE_PRESETS, FONT_FAMILIES, SetCaptionStyle, SetCaptionTrackStyle, ReplaceTrackCaptions, AddClipMarker, AddMarker, CaptionValue, DeleteCaption, ReplaceCaptions, UpdateCaption, DeleteClipMarker, RenameClipMarker, SetMarkerColor, SetMarkerDuration, SetMarkerComment, AddTitle, AddTransition, ClipTransform, CreateSequence, RenameSequence, DuplicateSequence, NestSequence, AddAdjustmentLayer, DeleteSequence, CreateTrack, DeleteTrack, DeleteClip, DeleteClipKeyframe, DeleteClips, DeleteMarker, DeleteTitle, DeleteTransition, DuplicateClip, EditPlacement, ExtractRange, ImportMedia, InsertClip, InsertEdit, LiftRange, LinkClips, MoveClip, MoveClipToTrack, MoveClips, OverwriteEdit, PasteClips, SetClipHold, SetClipTimeRemap, TimeRemapPoint, SetClipBlendMode, SetClipFrameSampling, SetClipMaintainPitch, SetTransitionStyle, SetClipAudioType, SetClipKeyframe, SetClipSource, SetClipSpeed, SetClipTransform, SetMediaProxy, SetSequenceCanvas,
    RationalTime, RecipeRequest, ReorderTrack, SetClipFades, SetMasterGain, SetSequenceFrameRate, SetSequenceTimecode, SetTrackEffects, SetTrackDucking, Ducking, SetTrackGain, SetTrackLimiter, SetTrackPan, SetTrackSolo, RippleDelete, RippleDeleteClips, RippleDeleteGap, RippleTrim, RollEdit, SetTrackLocked, SetTrackMuted, SetTrackSyncLock, SetTrackVisible, SlideEdit, SlipClip, SplitClip, TitleValue, TransactionRequest, TrimClip, UnlinkClips, UpdateTitle,
)


class ProtocolTests(unittest.TestCase):
    def test_exports_protocol_version(self) -> None:
        self.assertEqual(API_VERSION, "1")

    def test_emits_sequence_canvas(self) -> None:
        self.assertEqual(
            SetSequenceCanvas("s", 1280, 720).as_dict(),
            {"type": "setSequenceCanvas", "sequenceId": "s", "width": 1280, "height": 720},
        )
        with self.assertRaises(ValueError):
            SetSequenceCanvas("s", 0, 720).as_dict()

    def test_emits_cli_compatible_exact_transaction(self) -> None:
        request = TransactionRequest(
            "python-test",
            4,
            "Move opening clip",
            (
                MoveClip(
                    "11111111-1111-4111-8111-111111111111",
                    "22222222-2222-4222-8222-222222222222",
                    "33333333-3333-4333-8333-333333333333",
                    RationalTime(1, 8),
                ),
            ),
        )
        payload = request.as_dict()
        self.assertEqual(payload["apiVersion"], "1")
        self.assertEqual(payload["operations"][0]["timelineStart"], {"value": 1, "timescale": 8})

    def test_rejects_zero_timescale(self) -> None:
        with self.assertRaises(ValueError):
            RationalTime(1, 0)

    def test_rejects_invalid_transaction_envelope_fields(self) -> None:
        with self.assertRaises(ValueError):
            TransactionRequest("x", -1, "label", ()).as_dict()
        with self.assertRaises(TypeError):
            TransactionRequest("x", 0, "label", []).as_dict()
        with self.assertRaises(TypeError):
            TransactionRequest("x", 0, "label", (), dry_run="yes").as_dict()

    def test_emits_shared_recipe_request(self) -> None:
        request = RecipeRequest(
            {"id": "prism.example.recipe", "apiVersion": 1},
            {"clipCount": 5},
        )
        self.assertEqual(
            request.as_dict(),
            {
                "manifest": {"id": "prism.example.recipe", "apiVersion": 1},
                "inputs": {"clipCount": 5},
            },
        )
        self.assertTrue(request.to_json().endswith("\n"))
        self.assertEqual(RecipeRequest({"id": "minimal"}).as_dict()["inputs"], {})

    def test_emits_remaining_core_clip_operations(self) -> None:
        time = RationalTime(1, 8)
        self.assertEqual(
            TrimClip("s", "t", "c", time, time, time).as_dict()["type"], "trimClip"
        )
        self.assertEqual(
            SplitClip("s", "t", "c", "r", time).as_dict()["type"], "splitClip"
        )
        self.assertEqual(DeleteClip("s", "t", "c").as_dict()["type"], "deleteClip")
        self.assertEqual(
            SlipClip("s", "t", "c", time).as_dict()["sourceDelta"],
            {"value": 1, "timescale": 8},
        )
        self.assertEqual(
            RollEdit("s", "t", "a", "b", time).as_dict()["delta"],
            {"value": 1, "timescale": 8},
        )
        self.assertEqual(
            SlideEdit("s", "t", "a", "b", "c", time).as_dict()["delta"],
            {"value": 1, "timescale": 8},
        )

    def test_emits_project_building_operations(self) -> None:
        time = RationalTime(0, 1)
        self.assertEqual(ImportMedia("m", "source.mp4").as_dict()["type"], "importMedia")
        self.assertEqual(CreateSequence("s", "Main").as_dict()["type"], "createSequence")
        self.assertEqual(CreateTrack("s", "t", "video").as_dict()["kind"], "video")
        self.assertEqual(DeleteTrack("s", "t").as_dict(), {"type": "deleteTrack", "sequenceId": "s", "trackId": "t"})
        self.assertEqual(
            SetClipSpeed("s", "t", "c", RationalTime(1, 2)).as_dict(),
            {
                "type": "setClipSpeed",
                "sequenceId": "s",
                "trackId": "t",
                "clipId": "c",
                "speed": {"value": 1, "timescale": 2},
            },
        )
        self.assertEqual(
            MoveClipToTrack("s", "c", "t1", "t2", RationalTime(3, 2)).as_dict(),
            {
                "type": "moveClipToTrack",
                "sequenceId": "s",
                "clipId": "c",
                "fromTrackId": "t1",
                "toTrackId": "t2",
                "timelineStart": {"value": 3, "timescale": 2},
            },
        )
        self.assertEqual(
            InsertClip("s", "t", "c", "m", time, time, RationalTime(1, 1)).as_dict()["type"],
            "insertClip",
        )
        self.assertEqual(SetMediaProxy("m", "proxy.mp4", "a" * 64, 42).as_dict()["sourceBytes"], 42)
        self.assertIsNone(SetMediaProxy("m", None).as_dict()["proxyPath"])

    def test_emits_track_lock_operation(self) -> None:
        self.assertEqual(
            SetTrackLocked("s", "t", True).as_dict(),
            {"type": "setTrackLocked", "sequenceId": "s", "trackId": "t", "locked": True},
        )
        with self.assertRaises(TypeError):
            SetTrackLocked("s", "t", 1).as_dict()

    def test_emits_track_reorder_operation(self) -> None:
        self.assertEqual(
            ReorderTrack("s", "t", 2).as_dict(),
            {"type": "reorderTrack", "sequenceId": "s", "trackId": "t", "destinationIndex": 2},
        )

    def test_emits_track_visibility_and_mute_operations(self) -> None:
        self.assertEqual(SetTrackVisible("s", "t", False).as_dict()["type"], "setTrackVisible")
        self.assertEqual(SetTrackMuted("s", "t", True).as_dict()["type"], "setTrackMuted")

    def test_emits_marker_operations(self) -> None:
        self.assertEqual(
            AddMarker("s", "m", RationalTime(3, 2), "Beat").as_dict(),
            {"type": "addMarker", "sequenceId": "s", "id": "m", "time": {"value": 3, "timescale": 2}, "label": "Beat"},
        )
        self.assertEqual(DeleteMarker("s", "m").as_dict()["type"], "deleteMarker")

    def test_emits_title_operations(self) -> None:
        title = TitleValue("x", "Prism", "Inter", 64, RationalTime(1, 2), RationalTime(3, 1), font_weight="bold")
        self.assertEqual(AddTitle("s", title).as_dict()["title"]["alignment"], "center")
        self.assertEqual(UpdateTitle("s", title).as_dict()["type"], "updateTitle")
        self.assertEqual(DeleteTitle("s", "x").as_dict()["type"], "deleteTitle")
        with self.assertRaises(ValueError):
            AddTitle("s", TitleValue("x", "Prism", "Inter", 0, RationalTime(0, 1), RationalTime(1, 1))).as_dict()

    def test_emits_duplicate_clip_operation(self) -> None:
        self.assertEqual(DuplicateClip("s", "t", "c", "d", RationalTime(4, 1)).as_dict()["type"], "duplicateClip")

    def test_emits_ripple_delete_operation(self) -> None:
        self.assertEqual(RippleDelete("s", "t", "c").as_dict()["type"], "rippleDelete")

    def test_emits_validated_clip_transform_operation(self) -> None:
        operation = SetClipTransform("s", "t", "c", ClipTransform(position_x=80, opacity=0.5)).as_dict()
        self.assertEqual(operation["type"], "setClipTransform")
        self.assertEqual(operation["transform"]["positionX"], 80)
        with self.assertRaises(ValueError):
            ClipTransform(scale_x=0).as_dict()

    def test_emits_validated_title_style_operations(self) -> None:
        plain = SetTitleStyle("s", "x").as_dict()
        self.assertEqual(plain["style"], {"italic": False, "allCaps": False, "underline": False,
                                          "tracking": 0.0, "leading": 1.0, "offset": [0.0, 0.0]})
        shadow = TitleShadow(RgbaColor(0, 0, 0, 0.75), 6, 45)
        styled = SetTitleStyle("s", "x", TitleStyle(italic=True, tracking=0.1, shadow=shadow)).as_dict()
        self.assertEqual(styled["type"], "setTitleStyle")
        self.assertEqual(styled["style"]["shadow"]["softness"], 0.0)
        with self.assertRaises(ValueError):
            SetTitleStyle("s", "x", TitleStyle(leading=4)).as_dict()
        with self.assertRaises(ValueError):
            SetTitleStyle("s", "x", TitleStyle(shadow=TitleShadow(RgbaColor(0, 0, 0, 1), 500, 0))).as_dict()

    def test_emits_validated_title_shapes(self) -> None:
        bar = TitleShape("rectangle", (0.5, 0.8), (0.6, 0.1), fill=RgbaColor(1, 1, 1, 1))
        ring = TitleShape("ellipse", (0.2, 0.2), (0.1, 0.1), rotation=15,
                          stroke=TitleStroke(RgbaColor(1, 0, 0, 1), 3))
        style = SetTitleStyle("s", "x", TitleStyle(shapes=(bar, ring))).as_dict()["style"]
        self.assertEqual(style["shapes"][0], {"kind": "rectangle", "center": [0.5, 0.8], "size": [0.6, 0.1],
                                              "rotation": 0.0, "cornerRadius": 0.0, "opacity": 1.0,
                                              "fill": RgbaColor(1, 1, 1, 1).as_dict()})
        self.assertEqual(style["shapes"][1]["stroke"]["width"], 3)
        self.assertNotIn("shapes", SetTitleStyle("s", "x").as_dict()["style"])
        for broken in (TitleShape("star", (0.5, 0.5), (0.1, 0.1), fill=RgbaColor(1, 1, 1, 1)),
                       TitleShape("rectangle", (0.5, 0.5), (0, 0.1), fill=RgbaColor(1, 1, 1, 1)),
                       TitleShape("rectangle", (0.5, 0.5), (0.1, 0.1), corner_radius=0.8,
                                  fill=RgbaColor(1, 1, 1, 1)),
                       TitleShape("rectangle", (0.5, 0.5), (0.1, 0.1))):
            with self.assertRaises(ValueError):
                SetTitleStyle("s", "x", TitleStyle(shapes=(broken,))).as_dict()
        with self.assertRaises(ValueError):
            SetTitleStyle("s", "x", TitleStyle(shapes=(bar,) * 9)).as_dict()
        rule = TitleShape("line", (0.5, 0.9), (0.5, 0.01), stroke=TitleStroke(RgbaColor(1, 1, 1, 1), 4), opacity=0.5)
        self.assertEqual(SetTitleStyle("s", "x", TitleStyle(shapes=(rule,))).as_dict()["style"]["shapes"][0]["opacity"], 0.5)
        for broken in (TitleShape("line", (0.5, 0.9), (0.5, 0.01), fill=RgbaColor(1, 1, 1, 1)),
                       TitleShape("rectangle", (0.5, 0.5), (0.1, 0.1), fill=RgbaColor(1, 1, 1, 1), opacity=2)):
            with self.assertRaises(ValueError):
                SetTitleStyle("s", "x", TitleStyle(shapes=(broken,))).as_dict()

    def test_emits_validated_title_animations(self) -> None:
        half = RationalTime(1, 2)
        animation = TitleAnimation(TitleMove("slide", half, edge="left", ease="easeOut"),
                                   TitleMove("typewriter", half, unit="word"), "roll")
        self.assertEqual(SetTitleAnimation("s", "x", animation).as_dict(), {
            "type": "setTitleAnimation", "sequenceId": "s", "titleId": "x",
            "animation": {"motion": "roll",
                          "entrance": {"kind": "slide", "edge": "left", "duration": {"value": 1, "timescale": 2},
                                       "ease": "easeOut"},
                          "exit": {"kind": "typewriter", "unit": "word", "duration": {"value": 1, "timescale": 2},
                                   "ease": "linear"}}})
        self.assertEqual(SetTitleAnimation("s", "x").as_dict()["animation"], {"motion": "still"})
        style = SetTitleStyle("s", "x", TitleStyle(animation=TitleAnimation(motion="crawl"))).as_dict()["style"]
        self.assertEqual(style["animation"]["motion"], "crawl")
        for broken in (TitleAnimation(TitleMove("slide", half)),
                       TitleAnimation(TitleMove("fade", half, unit="word")),
                       TitleAnimation(exit=TitleMove("fade", RationalTime(61, 1))),
                       TitleAnimation(motion="spin")):
            with self.assertRaises(ValueError):
                SetTitleAnimation("s", "x", broken).as_dict()

    def test_emits_validated_keyframe_operations(self) -> None:
        time = RationalTime(1, 2)
        operation = SetClipKeyframe("s", "t", "c", "opacity", time, 0.5, "easeInOut").as_dict()
        self.assertEqual(operation["interpolation"], "easeInOut")
        self.assertEqual(DeleteClipKeyframe("s", "t", "c", "opacity", time).as_dict()["type"], "deleteClipKeyframe")
        with self.assertRaises(ValueError):
            SetClipKeyframe("s", "t", "c", "bad", time, 1).as_dict()
        eased = SetClipKeyframe("s", "t", "c", "opacity", time, 0.5, bezier_ease(0.6, 0.1, 0.3, 0.9)).as_dict()
        self.assertEqual(eased["interpolation"], {"bezier": {"outX": 0.6, "outY": 0.1, "inX": 0.3, "inY": 0.9}})
        with self.assertRaises(ValueError):
            bezier_ease(1.5, 0, 0, 1)
        with self.assertRaises(ValueError):
            SetClipKeyframe("s", "t", "c", "opacity", time, 1, {"bezier": {"outX": 2}}).as_dict()
        keyed = SetClipKeyframe("s", "t", "c", effect_property(1, 0), time, 0.5).as_dict()
        self.assertEqual(keyed["property"], {"effect": {"index": 1, "setting": 0}})
        for bad in ({"effect": {"index": -1, "setting": 0}}, {"effect": {"index": 0}}, {"other": 1}):
            with self.assertRaises(ValueError):
                SetClipKeyframe("s", "t", "c", bad, time, 1).as_dict()

    def test_emits_transition_operations(self) -> None:
        self.assertEqual(
            AddTransition("s", "x", "a", "b", RationalTime(1, 2)).as_dict()["alignment"],
            "centered",
        )
        self.assertEqual(
            AddTransition("s", "x", "a", "b", RationalTime(1, 2), "startAtCut").as_dict()["alignment"],
            "startAtCut",
        )
        with self.assertRaises(ValueError):
            AddTransition("s", "x", "a", "b", RationalTime(1, 2), "unknown").as_dict()
        for kind in ("dipToBlack", "dipToWhite"):
            self.assertEqual(
                AddTransition("s", "x", "a", "b", RationalTime(1, 2), kind=kind).as_dict()["kind"], kind)
        with self.assertRaises(ValueError):
            AddTransition("s", "x", "a", "b", RationalTime(1, 2), kind="dipToGrey").as_dict()
        self.assertEqual(DeleteTransition("s", "x").as_dict()["type"], "deleteTransition")

    def test_emits_validated_link_operations(self) -> None:
        self.assertEqual(
            LinkClips("s", "l", ("a", "b")).as_dict(),
            {"type": "linkClips", "sequenceId": "s", "linkId": "l", "clipIds": ["a", "b"]},
        )
        with self.assertRaises(ValueError):
            LinkClips("s", "l", ("a",)).as_dict()
        with self.assertRaises(ValueError):
            LinkClips("s", "l", ("a", "a")).as_dict()
        self.assertEqual(UnlinkClips("s", "l").as_dict(), {"type": "unlinkClips", "sequenceId": "s", "linkId": "l"})

    def test_emits_linked_split_and_duplicate_ids(self) -> None:
        split = SplitClip("s", "t", "c", "r", RationalTime(1, 1), (("a", "ar"),), "l2").as_dict()
        self.assertEqual(split["linkedIds"], [{"clipId": "a", "newClipId": "ar"}])
        self.assertEqual(split["newLinkId"], "l2")
        plain = DuplicateClip("s", "t", "c", "d", RationalTime(4, 1)).as_dict()
        self.assertNotIn("linkedIds", plain)
        self.assertNotIn("newLinkId", plain)
        with self.assertRaises(ValueError):
            DuplicateClip("s", "t", "c", "d", RationalTime(4, 1), (("a", "x"), ("a", "y")), "l2").as_dict()

    def test_emits_validated_insert_and_overwrite(self) -> None:
        video = EditPlacement("v", "p", "m", RationalTime(0, 1), RationalTime(1, 1))
        audio = EditPlacement("a", "q", "m", RationalTime(0, 1), RationalTime(2, 2))
        insert = InsertEdit("s", RationalTime(2, 1), (video, audio), (("x", "xr"),), (("l", "lr"),), "n").as_dict()
        self.assertEqual(insert["type"], "insertEdit")
        self.assertEqual(insert["placements"][1]["sourceDuration"], {"value": 2, "timescale": 2})
        self.assertEqual(insert["splitIds"], [{"clipId": "x", "newClipId": "xr"}])
        self.assertEqual(insert["splitLinkIds"], [{"linkId": "l", "newLinkId": "lr"}])
        self.assertEqual(insert["linkId"], "n")
        overwrite = OverwriteEdit("s", RationalTime(0, 1), (video,)).as_dict()
        self.assertEqual(overwrite["splitIds"], [])
        self.assertNotIn("linkId", overwrite)
        longer = EditPlacement("a", "q", "m", RationalTime(0, 1), RationalTime(3, 1))
        for placements in [(), (video, video), (video, longer)]:
            with self.assertRaises(ValueError):
                OverwriteEdit("s", RationalTime(0, 1), placements).as_dict()

    def test_emits_validated_lift_and_extract(self) -> None:
        lift = LiftRange("s", ("v", "a"), RationalTime(1, 2), RationalTime(3, 1), (("c", "ct"),)).as_dict()
        self.assertEqual(lift["type"], "liftRange")
        self.assertEqual(lift["trackIds"], ["v", "a"])
        self.assertEqual(lift["splitIds"], [{"clipId": "c", "newClipId": "ct"}])
        self.assertEqual(ExtractRange("s", ("v",), RationalTime(0, 1), RationalTime(1, 1)).as_dict()["type"], "extractRange")
        for tracks, start, end in [((), 0, 1), (("v", "v"), 0, 1), (("v",), 2, 1), (("v",), 1, 1)]:
            with self.assertRaises(ValueError):
                LiftRange("s", tracks, RationalTime(start, 1), RationalTime(end, 1)).as_dict()

    def test_emits_validated_paste_clips(self) -> None:
        payload = {"version": 1, "clips": [{"sourceId": "c"}, {"sourceId": "d"}],
                   "links": [{"sourceId": "l", "clipIds": ["c", "d"]}]}
        paste = PasteClips("s", payload, RationalTime(5, 1), "t", "insert",
                           (("c", "c2"), ("d", "d2")), (("l", "l2"),)).as_dict()
        self.assertEqual(paste["type"], "pasteClips")
        self.assertEqual(paste["linkIds"], [{"linkId": "l", "newLinkId": "l2"}])
        self.assertIs(paste["payload"], payload)
        for mode, clip_ids, link_ids, version in [
            ("replace", (("c", "c2"), ("d", "d2")), (("l", "l2"),), 1),
            ("insert", (("c", "c2"),), (("l", "l2"),), 1),
            ("insert", (("c", "c2"), ("d", "d2")), (), 1),
            ("insert", (("c", "c2"), ("d", "d2")), (("l", "l2"),), 2),
        ]:
            with self.assertRaises(ValueError):
                PasteClips("s", {**payload, "version": version}, RationalTime(5, 1), "t", mode, clip_ids, link_ids).as_dict()

    def test_emits_validated_ripple_trim(self) -> None:
        trim = RippleTrim("s", "t", "c", "end", RationalTime(-1, 30)).as_dict()
        self.assertEqual(trim["edge"], "end")
        self.assertEqual(trim["delta"], {"value": -1, "timescale": 30})
        with self.assertRaises(ValueError):
            RippleTrim("s", "t", "c", "middle", RationalTime(1, 30)).as_dict()
        with self.assertRaises(ValueError):
            RippleTrim("s", "t", "c", "start", RationalTime(0, 30)).as_dict()

    def test_emits_validated_group_operations(self) -> None:
        moved = MoveClips("s", (("t", "a"), ("u", "b")), RationalTime(-1, 2)).as_dict()
        self.assertEqual(moved["clips"], [{"trackId": "t", "clipId": "a"}, {"trackId": "u", "clipId": "b"}])
        self.assertEqual(moved["delta"], {"value": -1, "timescale": 2})
        self.assertEqual(DeleteClips("s", (("t", "a"),)).as_dict()["type"], "deleteClips")
        with self.assertRaises(ValueError):
            DeleteClips("s", ()).as_dict()
        with self.assertRaises(ValueError):
            MoveClips("s", (("t", "a"), ("t", "a")), RationalTime(1, 1)).as_dict()

    def test_emits_clip_effects(self) -> None:
        effects = (
            VideoEffect("basicColor", {"exposure": 0.5}),
            VideoEffect("gaussianBlur", {"radius": 12}, enabled=False),
            VideoEffect("blackAndWhite"),
        )
        self.assertEqual(
            SetClipEffects("s", "t", "c", effects).as_dict(),
            {"type": "setClipEffects", "sequenceId": "s", "trackId": "t", "clipId": "c", "effects": [
                {"type": "basicColor", "enabled": True, "exposure": 0.5},
                {"type": "gaussianBlur", "enabled": False, "radius": 12.0},
                {"type": "blackAndWhite", "enabled": True},
            ]},
        )
        self.assertEqual(SetClipEffects("s", "t", "c", ()).as_dict()["effects"], [])
        self.assertEqual(VideoEffect("tone", {"shadows": 0.5}).as_dict(), {"type": "tone", "enabled": True, "shadows": 0.5})
        self.assertEqual(
            VideoEffect("hueSaturation", {"reds": {"saturation": -1}}).as_dict(),
            {"type": "hueSaturation", "enabled": True, "reds": {"hue": 0.0, "saturation": -1.0, "luminance": 0.0}},
        )
        self.assertEqual(VideoEffect("antiFlicker", {"amount": 0.5}).as_dict(), {"type": "antiFlicker", "enabled": True, "amount": 0.5})
        self.assertEqual(VideoEffect("cornerPin", {"corners": [0, 0, 1, 0, 0, 1, 0.9, 0.9]}).as_dict()["corners"], [0, 0, 1, 0, 0, 1, 0.9, 0.9])
        self.assertEqual(VideoEffect("tint", {"white": [1, 0.8, 0.6]}).as_dict(), {"type": "tint", "enabled": True, "white": [1.0, 0.8, 0.6]})
        self.assertEqual(VideoEffect("crop", {"left": 0.25}).as_dict(), {"type": "crop", "enabled": True, "left": 0.25})
        self.assertEqual(VideoEffect("emboss").as_dict(), {"type": "emboss", "enabled": True})
        with self.assertRaisesRegex(ValueError, "8 numbers"):
            VideoEffect("cornerPin", {"corners": [0, 0]}).as_dict()
        with self.assertRaisesRegex(ValueError, "from 2 to 32"):
            VideoEffect("posterize", {"levels": 1}).as_dict()
        self.assertEqual(VideoEffect("colourMatch", {"gain": (2, 1, 1)}).as_dict(), {"type": "colourMatch", "enabled": True, "gain": [2.0, 1.0, 1.0]})
        for bad in (VideoEffect("colourMatch", {"gain": (9, 1, 1)}), VideoEffect("colourMatch", {"offset": (0, 0)})):
            with self.assertRaises(ValueError):
                bad.as_dict()
        self.assertEqual(VideoEffect("hslSecondary", {"keyHue": 240, "hue": 30}).as_dict(), {"type": "hslSecondary", "enabled": True, "keyHue": 240.0, "hue": 30.0})
        with self.assertRaises(ValueError):
            VideoEffect("hslSecondary", {"range": 0}).as_dict()
        for bad in (VideoEffect("hueSaturation", {"pinks": {}}), VideoEffect("hueSaturation", {"reds": {"hue": 200}})):
            with self.assertRaises(ValueError):
                bad.as_dict()
        self.assertEqual(VideoEffect("shapedVignette", {"feather": 0.2}).as_dict(), {"type": "shapedVignette", "enabled": True, "feather": 0.2})
        with self.assertRaises(ValueError):
            VideoEffect("shapedVignette", {"amount": 2}).as_dict()
        self.assertEqual(VideoEffect("mask", {"width": 1.5, "invert": 1}).as_dict(), {"type": "mask", "enabled": True, "width": 1.5, "invert": 1.0})
        with self.assertRaises(ValueError):
            VideoEffect("mask", {"width": 3}).as_dict()
        self.assertEqual(VideoEffect("mask", {"width": 0.5}, limits_next=True).as_dict(),
                         {"type": "mask", "enabled": True, "width": 0.5, "limitsNext": True})
        with self.assertRaises(ValueError):
            VideoEffect("blackAndWhite", limits_next=True).as_dict()
        triangle = [{"x": 0.1, "y": 0.1}, {"x": 0.9, "y": 0.1, "outY": 0.25}, {"x": 0.5, "y": 0.9}]
        self.assertEqual(
            VideoEffect("pathMask", {"points": triangle, "feather": 0.1}).as_dict(),
            {"type": "pathMask", "enabled": True, "points": triangle, "feather": 0.1},
        )
        soft = [{**triangle[0], "feather": 0.2}, *triangle[1:]]
        self.assertEqual(VideoEffect("pathMask", {"points": soft}).as_dict()["points"][0]["feather"], 0.2)
        for bad in ({"points": triangle[:2]}, {"points": [*triangle[:2], {"x": 3, "y": 0}]}, {"points": triangle, "feather": 0.6},
                    {"points": [{**triangle[0], "feather": 0.6}, *triangle[1:]]}):
            with self.assertRaises(ValueError):
                VideoEffect("pathMask", bad).as_dict()
        holed = [*triangle, {"x": 0.4, "y": 0.3}, {"x": 0.6, "y": 0.3}, {"x": 0.5, "y": 0.5}]
        shapes = [{"points": 3, "mode": "add"}, {"points": 3, "mode": "subtract"}]
        self.assertEqual(
            VideoEffect("pathMask", {"points": holed, "shapes": shapes}).as_dict(),
            {"type": "pathMask", "enabled": True, "points": holed, "shapes": shapes},
        )
        for bad_shapes in (
            [{"points": 3, "mode": "add"}, {"points": 2, "mode": "add"}],
            [{"points": 3, "mode": "add"}],
            [{"points": 3, "mode": "subtract"}, {"points": 3, "mode": "add"}],
            [{"points": 3, "mode": "add"}, {"points": 3, "mode": "xor"}],
        ):
            with self.assertRaises(ValueError):
                VideoEffect("pathMask", {"points": holed, "shapes": bad_shapes}).as_dict()
        with self.assertRaises(ValueError):
            VideoEffect("tone", {"whites": 2}).as_dict()
        self.assertEqual(
            SetClipAudioEffects("s", "t", "c", (AudioEffect("highPass", {"cutoffHz": 90}), AudioEffect("equalizer", {"lowDb": 3}, enabled=False))).as_dict()["effects"],
            [{"type": "highPass", "enabled": True, "cutoffHz": 90.0},
             {"type": "equalizer", "enabled": False, "lowDb": 3.0, "midDb": 0.0, "highDb": 0.0}],
        )
        self.assertEqual(
            AudioEffect("noiseReduction").as_dict(),
            {"type": "noiseReduction", "enabled": True, "reductionDb": 12.0, "sensitivityDb": 6.0},
        )
        self.assertEqual(
            AudioEffect("humRemoval", {"frequencyHz": 60}).as_dict(),
            {"type": "humRemoval", "enabled": True, "frequencyHz": 60.0, "harmonics": 4.0, "reductionDb": 30.0},
        )
        self.assertEqual(
            AudioEffect("deEsser", {"thresholdDb": -24}).as_dict(),
            {"type": "deEsser", "enabled": True, "frequencyHz": 6000.0, "thresholdDb": -24.0, "reductionDb": 8.0},
        )
        self.assertEqual(
            AudioEffect("reverb", {"size": 0.8}).as_dict(),
            {"type": "reverb", "enabled": True, "size": 0.8, "damping": 0.5, "mix": 20.0},
        )
        self.assertEqual(
            SetTrackAudioEffects("s", "t", (AudioEffect("reverb", {"mix": 30}),)).as_dict(),
            {"type": "setTrackAudioEffects", "sequenceId": "s", "trackId": "t",
             "effects": [{"type": "reverb", "enabled": True, "size": 0.5, "damping": 0.5, "mix": 30.0}]},
        )
        with self.assertRaises(ValueError):
            SetTrackAudioEffects("s", "t", (AudioEffect("reverb"),) * 6).as_dict()
        self.assertEqual(
            AudioEffect("enhanceSpeech").as_dict(),
            {"type": "enhanceSpeech", "enabled": True, "amount": 70.0},
        )
        self.assertEqual(
            AudioEffect("plugin", plugin="p").as_dict(),
            {"type": "plugin", "enabled": True, "plugin": "p"},
        )
        self.assertEqual(
            SetAudioPlugin("p", "/Gain.clap", "dev.gain", params={0: -6}).as_dict(),
            {"type": "setAudioPlugin", "id": "p", "path": "/Gain.clap", "pluginId": "dev.gain",
             "name": "", "params": [{"id": 0, "value": -6.0}]},
        )
        for bad_plugin in (
            SetAudioPlugin("p", " ", "dev.gain"),
            SetAudioPlugin("p", "/Gain.clap", ""),
            SetAudioPlugin("p", "/Gain.clap", "dev.gain", params={0: float("nan")}),
        ):
            with self.assertRaises(ValueError):
                bad_plugin.as_dict()
        for bad in (
            AudioEffect("plugin"),
            AudioEffect("reverb", plugin="p"),
            AudioEffect("chorus"),
            AudioEffect("highPass"),
            AudioEffect("compressor", {"thresholdDb": -10, "ratio": 50}),
            AudioEffect("noiseReduction", {"reductionDb": 50}),
            AudioEffect("humRemoval", {"harmonics": 9}),
            AudioEffect("deEsser", {"frequencyHz": 12000}),
            AudioEffect("reverb", {"mix": 120}),
        ):
            with self.assertRaises(ValueError):
                bad.as_dict()
        self.assertEqual(
            VideoEffect("colorWheels", {"shadows": {"hue": 240, "amount": 0.25}}).as_dict(),
            {"type": "colorWheels", "enabled": True, "shadows": {"hue": 240.0, "amount": 0.25}},
        )
        self.assertEqual(
            VideoEffect("curves", {"master": (0, 0.2, 0.5, 0.8, 1)}).as_dict(),
            {"type": "curves", "enabled": True, "master": [0.0, 0.2, 0.5, 0.8, 1.0]},
        )
        self.assertEqual(VideoEffect("lut", {"lutId": "l1"}).as_dict(), {"type": "lut", "enabled": True, "lutId": "l1"})
        self.assertEqual(VideoEffect("lut", {"lutId": "l1", "intensity": 0.5}).as_dict()["intensity"], 0.5)
        with self.assertRaises(ValueError):
            VideoEffect("lut", {"lutId": "l1", "intensity": 2}).as_dict()
        self.assertEqual(AddLut("l1", "/looks/film.cube").as_dict(), {"type": "addLut", "id": "l1", "sourcePath": "/looks/film.cube"})
        self.assertEqual(RelinkLut("l1", "/moved.cube").as_dict()["type"], "relinkLut")
        for bad in (VideoEffect("lut"), VideoEffect("lut", {"lutId": "l1", "amount": 1}), AddLut("l1", " ")):
            with self.assertRaises(ValueError):
                bad.as_dict()
        for bad in (VideoEffect("colorWheels", {"shadows": {"hue": 400}}), VideoEffect("curves", {"master": (0, 1)}),
                    VideoEffect("curves", {"luma": (0, 0.25, 0.5, 0.75, 1)})):
            with self.assertRaises(ValueError):
                bad.as_dict()
        self.assertEqual(VideoEffect("stabilise", {"smoothing": 0.8}).as_dict(),
                         {"type": "stabilise", "enabled": True, "smoothing": 0.8})
        for bad in (VideoEffect("glow"), VideoEffect("vignette", {"amount": 2}), VideoEffect("sharpen"),
                    VideoEffect("sharpen", {"amount": 1, "radius": 2}), VideoEffect("gaussianBlur", {"radius": float("nan")}),
                    VideoEffect("stabilise", {"crop": 2})):
            with self.assertRaises(ValueError):
                bad.as_dict()

        hello = CaptionValue("c1", RationalTime(1, 1), RationalTime(3, 2), "Hello")
        self.assertEqual(
            AddCaption("s", hello).as_dict(),
            {"type": "addCaption", "sequenceId": "s", "caption": {"id": "c1", "start": {"value": 1, "timescale": 1}, "duration": {"value": 3, "timescale": 2}, "text": "Hello"}},
        )
        self.assertEqual(UpdateCaption("s", hello).as_dict()["type"], "updateCaption")
        self.assertEqual(DeleteCaption("s", "c1").as_dict(), {"type": "deleteCaption", "sequenceId": "s", "captionId": "c1"})
        self.assertEqual(len(ReplaceCaptions("s", (hello, hello)).as_dict()["captions"]), 2)
        with self.assertRaises(ValueError):
            AddCaption("s", CaptionValue("c2", RationalTime(0, 1), RationalTime(1, 1), " ")).as_dict()

        self.assertEqual(AddCaptionTrack("s", "Español").as_dict(), {"type": "addCaptionTrack", "sequenceId": "s", "name": "Español"})
        self.assertEqual(SelectCaptionTrack("s", 1).as_dict(), {"type": "selectCaptionTrack", "sequenceId": "s", "index": 1})
        self.assertEqual(RenameCaptionTrack("s", 0, "English").as_dict()["name"], "English")
        self.assertEqual(DeleteCaptionTrack("s", 2).as_dict(), {"type": "deleteCaptionTrack", "sequenceId": "s", "index": 2})
        self.assertEqual(ShowCaptionTrackWith("s", None).as_dict(), {"type": "showCaptionTrackWith", "sequenceId": "s", "index": None})
        self.assertEqual(len(ReplaceTrackCaptions("s", 1, (hello,)).as_dict()["captions"]), 1)
        self.assertEqual(SetCaptionTrackLanguage("s", 1, "spa").as_dict(),
                         {"type": "setCaptionTrackLanguage", "sequenceId": "s", "index": 1, "language": "spa"})
        self.assertIsNone(SetCaptionTrackLanguage("s", 1, None).as_dict()["language"])
        for bad in ("es", "SPA", "spa1", "ñña"):
            with self.assertRaises(ValueError):
                SetCaptionTrackLanguage("s", 1, bad).as_dict()
        for bad in ("", " Spaced", "x" * 61):
            with self.assertRaises(ValueError):
                AddCaptionTrack("s", bad).as_dict()

    def test_emits_caption_styles(self) -> None:
        standard = CaptionStyle().as_dict()
        self.assertEqual((standard["size"], standard["bold"], standard["placement"]), (0.05, True, "bottom"))
        self.assertEqual(standard["background"]["alpha"], 0.6)
        social = SetCaptionStyle("s", CAPTION_STYLE_PRESETS["Social"]).as_dict()
        self.assertEqual(social["type"], "setCaptionStyle")
        self.assertEqual(social["style"]["outline"]["width"], 0.16)
        self.assertIsNone(SetCaptionStyle("s", None).as_dict()["style"])
        track = SetCaptionTrackStyle("s", 1, CaptionStyle(italic=True, placement="top")).as_dict()
        self.assertEqual((track["index"], track["style"]["italic"], track["style"]["placement"]), (1, True, "top"))
        self.assertEqual(standard["font"], "Inter")
        self.assertEqual(CaptionStyle(font="Oswald").as_dict()["font"], "Oswald")
        self.assertIn("JetBrains Mono", FONT_FAMILIES)
        for bad in (CaptionStyle(size=0.5), CaptionStyle(placement="side"), CaptionStyle(alignment="justify"),
                    CaptionStyle(font="Arial"),
                    CaptionStyle(outline=CaptionOutline(RgbaColor(0, 0, 0, 1), 1.0))):
            with self.assertRaises(ValueError):
                SetCaptionStyle("s", bad).as_dict()

    def test_emits_a_caption_with_its_own_style(self) -> None:
        plain = CaptionValue("c", RationalTime(0, 1), RationalTime(1, 1), "Hi")
        self.assertNotIn("style", plain.as_dict())
        styled = CaptionValue("c", RationalTime(0, 1), RationalTime(1, 1), "Hi", CAPTION_STYLE_PRESETS["Social"])
        self.assertEqual(UpdateCaption("s", styled).as_dict()["caption"]["style"]["placement"], "middle")
        with self.assertRaises(ValueError):
            CaptionValue("c", RationalTime(0, 1), RationalTime(1, 1), "Hi", CaptionStyle(size=0.5)).as_dict()

    def test_emits_clip_source(self) -> None:
        self.assertEqual(
            SetClipSource("s", "t", "c", "m", RationalTime(7, 1)).as_dict(),
            {"type": "setClipSource", "sequenceId": "s", "trackId": "t", "clipId": "c", "mediaId": "m", "sourceStart": {"value": 7, "timescale": 1}},
        )

    def test_emits_clip_hold(self) -> None:
        self.assertEqual(
            SetClipHold("s", "t", "c", RationalTime(3, 2)).as_dict(),
            {"type": "setClipHold", "sequenceId": "s", "trackId": "t", "clipId": "c", "hold": {"value": 3, "timescale": 2}},
        )
        self.assertIsNone(SetClipHold("s", "t", "c", None).as_dict()["hold"])

    def test_emits_multicam(self) -> None:
        angles = (MulticamAngle("a", RationalTime(0, 1)), MulticamAngle("b", RationalTime(3, 2)))
        self.assertEqual(
            CreateMulticamSource("m", "Interview", angles).as_dict(),
            {"type": "createMulticamSource", "id": "m", "name": "Interview", "angles": [
                {"mediaId": "a", "delay": {"value": 0, "timescale": 1}},
                {"mediaId": "b", "delay": {"value": 3, "timescale": 2}}]},
        )
        self.assertEqual(CreateMulticamSource("m", "I", angles, 1).as_dict()["soundAngle"], 1)
        with self.assertRaises(ValueError):
            CreateMulticamSource("m", "I", angles[:1])
        with self.assertRaises(ValueError):
            CreateMulticamSource("m", "I", angles, 2)
        with self.assertRaises(ValueError):
            MulticamAngle("a", RationalTime(-1, 1))
        self.assertEqual(RemoveMulticamSource("m").as_dict(), {"type": "removeMulticamSource", "id": "m"})
        self.assertEqual(SetMulticamSound("m", None).as_dict(), {"type": "setMulticamSound", "id": "m", "soundAngle": None})
        self.assertEqual(
            SetClipAngle("s", "t", "c", "m", 1).as_dict(),
            {"type": "setClipAngle", "sequenceId": "s", "trackId": "t", "clipId": "c", "multicamId": "m", "angle": 1},
        )
        with self.assertRaises(ValueError):
            SetClipAngle("s", "t", "c", "m", 9)

    def test_emits_clip_blend_mode(self) -> None:
        self.assertEqual(
            SetClipBlendMode("s", "t", "c", "screen").as_dict(),
            {"type": "setClipBlendMode", "sequenceId": "s", "trackId": "t", "clipId": "c", "mode": "screen"},
        )
        with self.assertRaises(ValueError):
            SetClipBlendMode("s", "t", "c", "dissolve")

    def test_emits_clip_frame_sampling(self) -> None:
        self.assertEqual(
            SetClipFrameSampling("s", "t", "c", "opticalFlow").as_dict(),
            {"type": "setClipFrameSampling", "sequenceId": "s", "trackId": "t", "clipId": "c", "sampling": "opticalFlow"},
        )
        with self.assertRaises(ValueError):
            SetClipFrameSampling("s", "t", "c", "optical_flow")

    def test_emits_clip_maintain_pitch(self) -> None:
        self.assertEqual(
            SetClipMaintainPitch("s", "t", "c", False).as_dict(),
            {"type": "setClipMaintainPitch", "sequenceId": "s", "trackId": "t", "clipId": "c", "maintain": False},
        )
        with self.assertRaises(ValueError):
            SetClipMaintainPitch("s", "t", "c", "no")  # type: ignore[arg-type]

    def test_emits_transition_style(self) -> None:
        self.assertEqual(
            SetTransitionStyle("s", "x", "wipe", "up", 20).as_dict(),
            {"type": "setTransitionStyle", "sequenceId": "s", "transitionId": "x", "kind": "wipe",
             "direction": "up", "softness": 20},
        )
        self.assertEqual(
            SetTransitionStyle("s", "x", "dipToBlack").as_dict(),
            {"type": "setTransitionStyle", "sequenceId": "s", "transitionId": "x", "kind": "dipToBlack"},
        )
        self.assertEqual(
            SetTransitionStyle("s", "x", "clockWipe", softness=10).as_dict(),
            {"type": "setTransitionStyle", "sequenceId": "s", "transitionId": "x", "kind": "clockWipe",
             "softness": 10},
        )
        self.assertEqual(
            SetTransitionStyle("s", "x", "dipToColor", color="#0A80C8").as_dict(),
            {"type": "setTransitionStyle", "sequenceId": "s", "transitionId": "x", "kind": "dipToColor",
             "color": "#0a80c8"},
        )
        for bad in (
            lambda: SetTransitionStyle("s", "x", "iris"),
            lambda: SetTransitionStyle("s", "x", "constantPower"),
            lambda: SetTransitionStyle("s", "x", "dipToWhite", "left"),
            lambda: SetTransitionStyle("s", "x", "push", softness=10),
            lambda: SetTransitionStyle("s", "x", "wipe", softness=51),
            lambda: SetTransitionStyle("s", "x", "slide", "sideways"),
            lambda: SetTransitionStyle("s", "x", "irisBox", "up"),
            lambda: SetTransitionStyle("s", "x", "dipToBlack", color="#ffffff"),
            lambda: SetTransitionStyle("s", "x", "dipToColor", color="teal"),
            lambda: SetTransitionStyle("s", "x", "dipToColor", softness=5),
        ):
            with self.assertRaises(ValueError):
                bad()

    def test_emits_clip_audio_type(self) -> None:
        self.assertEqual(
            SetClipAudioType("s", "t", "c", "dialogue").as_dict(),
            {"type": "setClipAudioType", "sequenceId": "s", "trackId": "t", "clipId": "c", "audioType": "dialogue"},
        )
        self.assertIsNone(SetClipAudioType("s", "t", "c").as_dict()["audioType"])
        with self.assertRaises(ValueError):
            SetClipAudioType("s", "t", "c", "speech")

    def test_emits_clip_markers(self) -> None:
        self.assertEqual(
            AddClipMarker("m1", "media", RationalTime(3, 2), "Laugh").as_dict(),
            {"type": "addClipMarker", "id": "m1", "mediaId": "media", "time": {"value": 3, "timescale": 2}, "label": "Laugh"},
        )
        self.assertEqual(RenameClipMarker("m1", "Big").as_dict(), {"type": "renameClipMarker", "markerId": "m1", "label": "Big"})
        self.assertEqual(DeleteClipMarker("m1").as_dict(), {"type": "deleteClipMarker", "markerId": "m1"})
        self.assertEqual(SetMarkerColor("m1", "green").as_dict(), {"type": "setMarkerColor", "markerId": "m1", "color": "green"})
        with self.assertRaises(ValueError):
            SetMarkerColor("m1", "orange").as_dict()
        self.assertEqual(SetMarkerDuration("m1", RationalTime(3, 2)).as_dict(), {
            "type": "setMarkerDuration", "markerId": "m1", "duration": {"value": 3, "timescale": 2},
        })
        with self.assertRaises(ValueError):
            SetMarkerDuration("m1", RationalTime(-1, 2)).as_dict()
        self.assertEqual(SetMarkerComment("m1", "Keep").as_dict(), {
            "type": "setMarkerComment", "markerId": "m1", "comment": "Keep",
        })
        with self.assertRaises(ValueError):
            SetMarkerComment("m1", "é" * 2049).as_dict()
        with self.assertRaises(ValueError):
            AddClipMarker("m1", "media", RationalTime(0, 1), " ").as_dict()
        with self.assertRaises(ValueError):
            RenameClipMarker("m1", "").as_dict()

    def test_emits_sync_lock_and_ripple_delete_clips(self) -> None:
        self.assertEqual(
            SetTrackSyncLock("s", "t", False).as_dict(),
            {"type": "setTrackSyncLock", "sequenceId": "s", "trackId": "t", "syncLocked": False},
        )
        with self.assertRaises(TypeError):
            SetTrackSyncLock("s", "t", 0).as_dict()  # type: ignore[arg-type]
        self.assertEqual(
            RippleDeleteGap("s", "t", RationalTime(1, 1), RationalTime(5, 2)).as_dict(),
            {"type": "rippleDeleteGap", "sequenceId": "s", "trackId": "t",
             "start": {"value": 1, "timescale": 1}, "end": {"value": 5, "timescale": 2}},
        )
        with self.assertRaises(ValueError):
            RippleDeleteGap("s", "t", RationalTime(2, 1), RationalTime(2, 1)).as_dict()
        rippled = RippleDeleteClips("s", (("t", "a"), ("u", "b"))).as_dict()
        self.assertEqual(rippled["type"], "rippleDeleteClips")
        self.assertEqual(rippled["clips"], [{"trackId": "t", "clipId": "a"}, {"trackId": "u", "clipId": "b"}])
        with self.assertRaises(ValueError):
            RippleDeleteClips("s", ()).as_dict()


    def test_emits_validated_audio_controls(self) -> None:
        self.assertEqual(SetTrackGain("s", "t", 0.5).as_dict(),
                         {"type": "setTrackGain", "sequenceId": "s", "trackId": "t", "gain": 0.5})
        self.assertEqual(SetTrackPan("s", "t", -1).as_dict()["pan"], -1.0)
        self.assertIsNone(SetTrackLimiter("s", "t", None).as_dict()["ceilingDb"])
        with self.assertRaises(ValueError):
            SetTrackLimiter("s", "t", float("nan")).as_dict()
        self.assertEqual(SetTrackDucking("s", "t", ducking=Ducking(depth_db=18)).as_dict()["ducking"],
                         {"depthDb": 18.0, "thresholdDb": -40.0, "fadeMs": 250.0})
        self.assertIsNone(SetTrackDucking("s", "t", voice=True).as_dict()["ducking"])
        with self.assertRaises(ValueError):
            SetTrackDucking("s", "t", voice=True, ducking=Ducking()).as_dict()
        with self.assertRaises(ValueError):
            SetTrackDucking("s", "t", ducking=Ducking(fade_ms=5)).as_dict()
        self.assertEqual(SetTrackEffects("s", "t", 1.5, True).as_dict()["stereoWidth"], 1.5)
        with self.assertRaises(ValueError):
            SetTrackEffects("s", "t", 3, False).as_dict()
        self.assertTrue(SetTrackSolo("s", "t", True).as_dict()["solo"])
        fades = SetClipFades("s", "t", "c", RationalTime(1, 2), RationalTime(0, 1)).as_dict()
        self.assertEqual(fades["fadeIn"], {"value": 1, "timescale": 2})
        self.assertEqual(SetMasterGain("s", 4).as_dict()["gain"], 4.0)
        for gain in (4.5, -0.1, float("nan"), True):
            with self.assertRaises(ValueError):
                SetTrackGain("s", "t", gain).as_dict()
        with self.assertRaises(ValueError):
            SetTrackPan("s", "t", 1.5).as_dict()
        with self.assertRaises(TypeError):
            SetTrackSolo("s", "t", 1).as_dict()  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            SetClipFades("s", "t", "c", RationalTime(-1, 2), RationalTime(0, 1)).as_dict()


    def test_emits_sequence_frame_rate(self) -> None:
        self.assertEqual(SetSequenceFrameRate("s", RationalTime(30000, 1001)).as_dict()["frameRate"],
                         {"value": 30000, "timescale": 1001})
        with self.assertRaises(ValueError):
            SetSequenceFrameRate("s", RationalTime(0, 1)).as_dict()
        self.assertEqual(SetSequenceTimecode("s", True).as_dict(),
                         {"type": "setSequenceTimecode", "sequenceId": "s", "dropFrame": True})
        with self.assertRaises(ValueError):
            SetSequenceTimecode("s", 1).as_dict()  # type: ignore[arg-type]

    def test_renames_and_deletes_sequences(self) -> None:
        self.assertEqual(RenameSequence("s", "Cut 2").as_dict(),
                         {"type": "renameSequence", "sequenceId": "s", "name": "Cut 2"})
        self.assertEqual(DeleteSequence("s").as_dict(), {"type": "deleteSequence", "sequenceId": "s"})
        with self.assertRaises(ValueError):
            RenameSequence("s", " ").as_dict()
        self.assertEqual(DuplicateSequence("s", "c", "B").as_dict(),
                         {"type": "duplicateSequence", "sequenceId": "s", "id": "c", "name": "B"})
        with self.assertRaises(ValueError):
            DuplicateSequence("s", "c", " ").as_dict()
        self.assertEqual(NestSequence("m", "s").as_dict(),
                         {"type": "nestSequence", "id": "m", "sequenceId": "s"})
        self.assertEqual(AddAdjustmentLayer("a").as_dict(), {"type": "addAdjustmentLayer", "id": "a"})

    def test_emits_a_time_remap(self) -> None:
        point = lambda t, s: TimeRemapPoint(RationalTime(t, 1), RationalTime(s, 1))
        operation = SetClipTimeRemap("s", "t", "c", (point(0, 0), point(2, 1), point(4, 4))).as_dict()
        self.assertEqual(operation["type"], "setClipTimeRemap")
        self.assertEqual(operation["points"][1], {"time": {"value": 2, "timescale": 1},
                                                  "source": {"value": 1, "timescale": 1}})
        self.assertIsNone(SetClipTimeRemap("s", "t", "c", None).as_dict()["points"])
        with self.assertRaises(ValueError):
            SetClipTimeRemap("s", "t", "c", (point(0, 0),)).as_dict()


if __name__ == "__main__":
    unittest.main()
