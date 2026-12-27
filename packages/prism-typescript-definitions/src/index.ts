export const API_VERSION = "1" as const;

export interface RecipeManifest {
  readonly id: string;
  readonly version: string;
  readonly apiVersion: number;
  readonly language: "python" | "javascript" | "typescript";
  readonly entry: string;
  readonly permissions: readonly string[];
  readonly parameters: Readonly<Record<string, unknown>>;
}
export interface RecipeRequest {
  readonly manifest: RecipeManifest;
  readonly inputs: Readonly<Record<string, unknown>>;
}

export interface RationalTime { readonly value: number; readonly timescale: number; }
export type Operation =
  | ImportMediaOperation | SetMediaProxyOperation | CreateSequenceOperation | RenameSequenceOperation | DuplicateSequenceOperation | NestSequenceOperation | AddAdjustmentLayerOperation | DeleteSequenceOperation | SetSequenceCanvasOperation | CreateTrackOperation | DeleteTrackOperation | MoveClipToTrackOperation | SetClipSpeedOperation | SetClipHoldOperation | CreateMulticamSourceOperation | RemoveMulticamSourceOperation | SetMulticamSoundOperation | SetClipAngleOperation | SetClipTimeRemapOperation | SetClipBlendModeOperation | SetClipFrameSamplingOperation | SetClipMaintainPitchOperation | SetTransitionStyleOperation | SetClipAudioTypeOperation | SetClipEffectsOperation | SetClipAudioEffectsOperation | SetClipSourceOperation | CaptionOperation | SetTrackLockedOperation | SetTrackSyncLockOperation | SetTrackVisibleOperation | SetTrackMutedOperation | ReorderTrackOperation | InsertClipOperation
  | MoveClipOperation | SlipClipOperation | RollEditOperation | SlideEditOperation | TrimClipOperation | SetClipTransformOperation | SetClipKeyframeOperation | DeleteClipKeyframeOperation | SplitClipOperation | DeleteClipOperation | AddMarkerOperation | DeleteMarkerOperation | AddClipMarkerOperation | RenameClipMarkerOperation | DeleteClipMarkerOperation | SetMarkerColorOperation | SetMarkerDurationOperation | SetMarkerCommentOperation | AddLutOperation | SetAudioPluginOperation | RelinkLutOperation | AddTitleOperation | UpdateTitleOperation | SetTitleStyleOperation | SetTitleAnimationOperation | DeleteTitleOperation | DuplicateClipOperation | RippleDeleteOperation | AddTransitionOperation | DeleteTransitionOperation | LinkClipsOperation | UnlinkClipsOperation | MoveClipsOperation | DeleteClipsOperation | RippleDeleteClipsOperation | RippleDeleteGapOperation | RippleTrimOperation | InsertEditOperation | OverwriteEditOperation | RangeOperation | PasteClipsOperation
  | SetTrackGainOperation | SetTrackPanOperation | SetTrackSoloOperation | SetTrackEffectsOperation | SetTrackAudioEffectsOperation | SetTrackLimiterOperation | SetTrackDuckingOperation | SetClipFadesOperation | SetMasterGainOperation
  | SetSequenceFrameRateOperation
  | SetSequenceTimecodeOperation;
export interface AddMarkerOperation { readonly type: "addMarker"; readonly sequenceId: string; readonly id: string; readonly time: RationalTime; readonly label: string; }
export interface DeleteMarkerOperation { readonly type: "deleteMarker"; readonly sequenceId: string; readonly markerId: string; }
/** A marker on source media at a source time; it shows on every clip using that footage. */
export interface AddClipMarkerOperation { readonly type: "addClipMarker"; readonly id: string; readonly mediaId: string; readonly time: RationalTime; readonly label: string; }
export interface RenameClipMarkerOperation { readonly type: "renameClipMarker"; readonly markerId: string; readonly label: string; }
export interface DeleteClipMarkerOperation { readonly type: "deleteClipMarker"; readonly markerId: string; }
/** A marker colour; amber is the default. */
export type MarkerColor = "amber" | "red" | "rose" | "violet" | "blue" | "cyan" | "green" | "yellow";
/** Lists a LUT file for `lut` effects; add it with the setClipEffects that uses it. */
export interface AddLutOperation { readonly type: "addLut"; readonly id: string; readonly sourcePath: string; }
/** One CLAP plugin parameter value, by the plugin's own id and units. */
export interface PluginParam { readonly id: number; readonly value: number; }
/** A CLAP plugin effect's plugin and settings, which a `plugin` audio effect names (docs/QUESTIONS.md, "CLAP audio plugins"). */
export interface AudioPlugin { readonly id: string; readonly path: string; readonly pluginId: string; readonly name?: string; readonly params?: readonly PluginParam[]; }
/** Lists or changes a plugin entry; set it in the same transaction as the effect stack that uses it. */
export interface SetAudioPluginOperation extends AudioPlugin { readonly type: "setAudioPlugin"; }
/** Points a listed LUT at another file. */
export interface RelinkLutOperation { readonly type: "relinkLut"; readonly id: string; readonly sourcePath: string; }
export interface SetMarkerCommentOperation { readonly type: "setMarkerComment"; readonly markerId: string; readonly comment: string; }
export interface SetMarkerDurationOperation { readonly type: "setMarkerDuration"; readonly markerId: string; readonly duration: RationalTime; }
export interface SetMarkerColorOperation { readonly type: "setMarkerColor"; readonly markerId: string; readonly color: MarkerColor; }
export interface RgbaColor { readonly red: number; readonly green: number; readonly blue: number; readonly alpha: number; }
export interface TitleStroke { readonly color: RgbaColor; readonly width: number; }
/** How captions look (docs/QUESTIONS.md, "Caption style scripting"). Settings left out take the Standard preset's value; `null` turns an outline, box (background) or shadow off. `size` is the text height as a fraction of the picture (0.02 to 0.12); an outline's width is a fraction of the text size (0.01 to 0.3). */
export interface CaptionStyle {
  readonly size?: number; readonly bold?: boolean; readonly italic?: boolean; readonly allCaps?: boolean;
  readonly fill?: RgbaColor; readonly outline?: { readonly color: RgbaColor; readonly width: number } | null;
  readonly background?: RgbaColor | null; readonly shadow?: RgbaColor | null;
  readonly alignment?: "left" | "center" | "right"; readonly placement?: "bottom" | "middle" | "top";
  readonly font?: FontFamily;
}
/** The font families Prism packages for captions and titles (docs/QUESTIONS.md, "Caption and title fonts"). A title's `fontFamily` draws in Inter when it names another. */
export type FontFamily = "Inter" | "Montserrat" | "Oswald" | "Merriweather" | "JetBrains Mono";
export interface TitleValue { readonly id: string; readonly text: string; readonly fontFamily: string; readonly fontSize: number; readonly fontWeight: "regular" | "bold"; readonly alignment: "left" | "center" | "right"; readonly fill: RgbaColor; readonly stroke: TitleStroke | null; readonly background: RgbaColor | null; readonly start: RationalTime; readonly duration: RationalTime; }
export interface AddTitleOperation { readonly type: "addTitle"; readonly sequenceId: string; readonly title: TitleValue; }
export interface UpdateTitleOperation { readonly type: "updateTitle"; readonly sequenceId: string; readonly title: TitleValue; }
export interface DeleteTitleOperation { readonly type: "deleteTitle"; readonly sequenceId: string; readonly titleId: string; }
/** A title's drop shadow: distance 0 to 200 px, angle 0 to 360 degrees, softness 0 to 50 px. */
export interface TitleShadow { readonly color: RgbaColor; readonly distance: number; readonly angle: number; readonly softness?: number; }
/** A rectangle or ellipse under a title's text, placed and sized in fractions of the frame; it needs a fill, a stroke or both. */
export interface TitleShape { readonly kind: "rectangle" | "ellipse" | "line"; readonly center: readonly [number, number]; readonly size: readonly [number, number]; readonly rotation?: number; readonly cornerRadius?: number; readonly fill?: RgbaColor; readonly stroke?: TitleStroke; readonly opacity?: number; }
/** A title's text style; settings left out are the defaults. */
export interface TitleStyle { readonly italic?: boolean; readonly allCaps?: boolean; readonly underline?: boolean; readonly tracking?: number; readonly leading?: number; readonly offset?: readonly [number, number]; readonly shadow?: TitleShadow; readonly shapes?: readonly TitleShape[]; readonly animation?: TitleAnimation; }
/** A title's move in or out (docs/QUESTIONS.md, "Animated titles and credit rolls"): a slide takes an edge, a typewriter a unit; the duration is above 0 and at most 60 seconds. */
export type TitleMove =
  | { readonly kind: "fade" | "scale"; readonly duration: RationalTime; readonly ease?: TitleEase; }
  | { readonly kind: "slide"; readonly edge: "left" | "right" | "top" | "bottom"; readonly duration: RationalTime; readonly ease?: TitleEase; }
  | { readonly kind: "typewriter"; readonly unit: "character" | "word"; readonly duration: RationalTime; readonly ease?: TitleEase; };
export type TitleEase = "linear" | "easeIn" | "easeOut" | "easeInOut";
/** A title's animation: a roll moves it bottom to top over the whole title, a crawl right to left. */
export interface TitleAnimation { readonly entrance?: TitleMove; readonly exit?: TitleMove; readonly motion?: "still" | "roll" | "crawl"; }
export interface SetTitleAnimationOperation { readonly type: "setTitleAnimation"; readonly sequenceId: string; readonly titleId: string; readonly animation: TitleAnimation; }
export interface SetTitleStyleOperation { readonly type: "setTitleStyle"; readonly sequenceId: string; readonly titleId: string; readonly style: TitleStyle; }
export interface DuplicateClipOperation { readonly type: "duplicateClip"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly newClipId: string; readonly timelineStart: RationalTime; readonly linkedIds?: readonly LinkedClipId[]; readonly newLinkId?: string; }
export interface RippleDeleteOperation { readonly type: "rippleDelete"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; }
/** Groups two or more clips on distinct tracks so they edit together. */
export interface LinkClipsOperation { readonly type: "linkClips"; readonly sequenceId: string; readonly linkId: string; readonly clipIds: readonly string[]; }
/** One clip addressed by its track, for multi-clip operations. */
export interface ClipRef { readonly trackId: string; readonly clipId: string; }
/** Moves a multiselection (and linked partners) by one exact delta. */
export interface MoveClipsOperation { readonly type: "moveClips"; readonly sequenceId: string; readonly clips: readonly ClipRef[]; readonly delta: RationalTime; }
/** Deletes a multiselection (and linked partners), leaving gaps. */
export interface DeleteClipsOperation { readonly type: "deleteClips"; readonly sequenceId: string; readonly clips: readonly ClipRef[]; }
/** Closes the empty range [start, end) on a track; other sync-locked tracks close the same range. */
export interface RippleDeleteGapOperation { readonly type: "rippleDeleteGap"; readonly sequenceId: string; readonly trackId: string; readonly start: RationalTime; readonly end: RationalTime; }
/** Ripple-deletes a selection plus linked partners in one step; other sync-locked tracks close the same range. */
export interface RippleDeleteClipsOperation { readonly type: "rippleDeleteClips"; readonly sequenceId: string; readonly clips: readonly ClipRef[]; }
/** Moves one clip edge and ripples later material on unlocked tracks. */
/** One source range placed on one target track by an insert or overwrite. */
export interface EditPlacement { readonly trackId: string; readonly clipId: string; readonly mediaId: string; readonly sourceStart: RationalTime; readonly sourceDuration: RationalTime; }
/** New link ID for the right-hand side of a group an insert splits. */
export interface SplitLinkId { readonly linkId: string; readonly newLinkId: string; }
export interface InsertEditOperation { readonly type: "insertEdit"; readonly sequenceId: string; readonly time: RationalTime; readonly placements: readonly EditPlacement[]; readonly splitIds: readonly LinkedClipId[]; readonly splitLinkIds: readonly SplitLinkId[]; readonly linkId?: string; }
export interface OverwriteEditOperation { readonly type: "overwriteEdit"; readonly sequenceId: string; readonly time: RationalTime; readonly placements: readonly EditPlacement[]; readonly splitIds: readonly LinkedClipId[]; readonly linkId?: string; }
/** `liftRange` leaves a gap; `extractRange` closes it under the ripple rule. */
export interface RangeOperation { readonly type: "liftRange" | "extractRange"; readonly sequenceId: string; readonly trackIds: readonly string[]; readonly start: RationalTime; readonly end: RationalTime; readonly splitIds: readonly LinkedClipId[]; }
export const CLIPBOARD_VERSION = 1;
export interface ClipboardKeyframe { readonly property: string; readonly time: RationalTime; readonly value: number; readonly interpolation: string; }
/** One copied clip; positions are relative to the copied selection. */
export interface ClipboardClip { readonly sourceId: string; readonly trackOffset: number; readonly trackKind: "video" | "audio"; readonly offset: RationalTime; readonly mediaId: string; readonly sourceStart: RationalTime; readonly sourceDuration: RationalTime; readonly transform: Record<string, number>; readonly speed?: RationalTime; readonly keyframes?: readonly ClipboardKeyframe[]; readonly fadeIn?: RationalTime; readonly fadeOut?: RationalTime; readonly hold?: RationalTime; readonly blendMode?: BlendMode; readonly frameSampling?: FrameSampling; readonly maintainPitch?: boolean; readonly audioType?: AudioType; readonly effects?: readonly VideoEffect[]; }
export interface ClipboardLink { readonly sourceId: string; readonly clipIds: readonly string[]; }
/** A versioned clipboard payload produced by a host copy. */
export interface ClipboardPayload { readonly version: number; readonly clips: readonly ClipboardClip[]; readonly links?: readonly ClipboardLink[]; readonly luts?: readonly { readonly id: string; readonly sourcePath: string }[]; readonly audioPlugins?: readonly AudioPlugin[]; }
export interface PasteClipsOperation { readonly type: "pasteClips"; readonly sequenceId: string; readonly payload: ClipboardPayload; readonly time: RationalTime; readonly baseTrackId: string; readonly mode: "insert" | "overwrite"; readonly clipIds: readonly LinkedClipId[]; readonly linkIds: readonly SplitLinkId[]; readonly splitIds: readonly LinkedClipId[]; readonly splitLinkIds: readonly SplitLinkId[]; }
export interface RippleTrimOperation { readonly type: "rippleTrim"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly edge: "start" | "end"; readonly delta: RationalTime; }
/** Dissolves a link group; its clips stay on the timeline. */
export interface UnlinkClipsOperation { readonly type: "unlinkClips"; readonly sequenceId: string; readonly linkId: string; }
export type TransitionAlignment = "startAtCut" | "centered" | "endAtCut";
/** `dissolve` joins video clips; the other three crossfade audio clips. */
export type TransitionKind =
  | "dissolve" | "dipToBlack" | "dipToWhite" | "dipToColor" | "wipe" | "push" | "slide" | "irisRound" | "irisBox" | "clockWipe" | "constantPower" | "constantGain" | "exponentialFade";
export interface AddTransitionOperation { readonly type: "addTransition"; readonly sequenceId: string; readonly id: string; readonly outgoingClip: string; readonly incomingClip: string; readonly duration: RationalTime; readonly alignment: TransitionAlignment; readonly kind: TransitionKind; }
export interface DeleteTransitionOperation { readonly type: "deleteTransition"; readonly sequenceId: string; readonly transitionId: string; }
export interface ImportMediaOperation { readonly type: "importMedia"; readonly id: string; readonly sourcePath: string; }
export interface SetMediaProxyOperation { readonly type: "setMediaProxy"; readonly mediaId: string; readonly proxyPath: string | null; readonly sourceSha256: string | null; readonly sourceBytes: number | null; }
export interface CreateSequenceOperation { readonly type: "createSequence"; readonly id: string; readonly name: string; }
export interface RenameSequenceOperation { readonly type: "renameSequence"; readonly sequenceId: string; readonly name: string; }
export interface NestSequenceOperation { readonly type: "nestSequence"; readonly id: string; readonly sequenceId: string; }
/** Adds an adjustment layer: media with no picture whose clips apply their effects and opacity to the video tracks beneath them. */
export interface AddAdjustmentLayerOperation { readonly type: "addAdjustmentLayer"; readonly id: string; }
export interface DuplicateSequenceOperation { readonly type: "duplicateSequence"; readonly sequenceId: string; readonly id: string; readonly name: string; }
export interface DeleteSequenceOperation { readonly type: "deleteSequence"; readonly sequenceId: string; }
export interface SetSequenceCanvasOperation { readonly type: "setSequenceCanvas"; readonly sequenceId: string; readonly width: number; readonly height: number; }
export interface CreateTrackOperation { readonly type: "createTrack"; readonly sequenceId: string; readonly id: string; readonly kind: "video" | "audio"; }
export interface DeleteTrackOperation { readonly type: "deleteTrack"; readonly sequenceId: string; readonly trackId: string; }
export interface MoveClipToTrackOperation { readonly type: "moveClipToTrack"; readonly sequenceId: string; readonly clipId: string; readonly fromTrackId: string; readonly toTrackId: string; readonly timelineStart: RationalTime; }
export interface SetClipSpeedOperation { readonly type: "setClipSpeed"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly speed: RationalTime; }
/** One caption: `text` shown from `start` for `duration` (lines split by \n). */
/** One caption. `style` gives it a look of its own; null or left out uses its track's (docs/QUESTIONS.md, "Caption styles for one caption"). */
export interface CaptionValue { readonly id: string; readonly start: RationalTime; readonly duration: RationalTime; readonly text: string; readonly style?: CaptionStyle | null; }
export type CaptionOperation =
  | { readonly type: "addCaption" | "updateCaption"; readonly sequenceId: string; readonly caption: CaptionValue }
  | { readonly type: "deleteCaption"; readonly sequenceId: string; readonly captionId: string }
  | { readonly type: "replaceCaptions"; readonly sequenceId: string; readonly captions: readonly CaptionValue[] }
  | { readonly type: "addCaptionTrack"; readonly sequenceId: string; readonly name: string }
  | { readonly type: "selectCaptionTrack" | "deleteCaptionTrack"; readonly sequenceId: string; readonly index: number }
  | { readonly type: "renameCaptionTrack"; readonly sequenceId: string; readonly index: number; readonly name: string }
  | { readonly type: "showCaptionTrackWith"; readonly sequenceId: string; readonly index: number | null }
  | { readonly type: "setCaptionTrackLanguage"; readonly sequenceId: string; readonly index: number; readonly language: string | null }
  | { readonly type: "setCaptionStyle"; readonly sequenceId: string; readonly style: CaptionStyle | null }
  | { readonly type: "setCaptionTrackStyle"; readonly sequenceId: string; readonly index: number; readonly style: CaptionStyle | null }
  | { readonly type: "replaceTrackCaptions"; readonly sequenceId: string; readonly index: number; readonly captions: readonly CaptionValue[] };
/** Points a clip at other media and a new source start, keeping everything else. */
export interface SetClipSourceOperation { readonly type: "setClipSource"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly mediaId: string; readonly sourceStart: RationalTime; }
/** One point of a path mask: `x` and `y` from -1 to 2 (picture fractions), and bezier handles as offsets from the point, -2 to 2 (default 0, a corner). */
/** A path mask point; `feather` (0 to 0.5) adds to the mask's own at the point. */
export interface MaskPoint { readonly x: number; readonly y: number; readonly inX?: number; readonly inY?: number; readonly outX?: number; readonly outY?: number; readonly feather?: number; }
/** One shape of a path mask: how many of the points, in order, it takes (at least 3) and how it combines with the shapes before it (the first adds). */
export interface MaskShape { readonly points: number; readonly mode: "add" | "subtract" | "intersect"; }
/** One video effect and its settings (docs/QUESTIONS.md, "Video effects"). `enabled: false` bypasses it. */
/** `limitsNext` (mask and pathMask only): limit the next effect below to the mask's inside instead of cutting the clip. */
export type VideoEffect = { readonly enabled?: boolean; readonly limitsNext?: boolean } & (
  | { readonly type: "basicColor"; readonly exposure?: number; readonly contrast?: number; readonly saturation?: number; readonly temperature?: number; readonly tint?: number }
  | { readonly type: "gaussianBlur"; readonly radius: number }
  | { readonly type: "sharpen"; readonly amount: number }
  | { readonly type: "blackAndWhite" }
  | { readonly type: "vignette"; readonly amount: number }
  | { readonly type: "antiFlicker"; readonly amount: number }
  | { readonly type: "pathMask"; readonly points: readonly MaskPoint[]; readonly shapes?: readonly MaskShape[]; readonly feather?: number; readonly expansion?: number; readonly invert?: number }
  | { readonly type: "mask"; readonly centerX?: number; readonly centerY?: number; readonly width?: number; readonly height?: number; readonly roundness?: number; readonly feather?: number; readonly invert?: number }
  | { readonly type: "colourMatch"; readonly gain?: readonly [number, number, number]; readonly offset?: readonly [number, number, number] }
  | { readonly type: "hslSecondary"; readonly keyHue?: number; readonly keySaturation?: number; readonly keyLightness?: number; readonly range?: number; readonly softness?: number; readonly hue?: number; readonly saturation?: number; readonly brightness?: number }
  | { readonly type: "hueSaturation"; readonly reds?: HueRange; readonly yellows?: HueRange; readonly greens?: HueRange; readonly cyans?: HueRange; readonly blues?: HueRange; readonly magentas?: HueRange }
  | { readonly type: "shapedVignette"; readonly amount?: number; readonly midpoint?: number; readonly roundness?: number; readonly feather?: number }
  | { readonly type: "tone"; readonly highlights?: number; readonly shadows?: number; readonly whites?: number; readonly blacks?: number }
  | { readonly type: "colorWheels"; readonly shadows?: ColorWheel; readonly midtones?: ColorWheel; readonly highlights?: ColorWheel }
  | { readonly type: "curves"; readonly master?: ToneCurve; readonly red?: ToneCurve; readonly green?: ToneCurve; readonly blue?: ToneCurve }
  | { readonly type: "lut"; readonly lutId: string; readonly intensity?: number }
  | { readonly type: "invert"; readonly amount?: number }
  | { readonly type: "posterize"; readonly levels?: number }
  | { readonly type: "mosaic"; readonly size?: number }
  | { readonly type: "directionalBlur"; readonly angle?: number; readonly length?: number }
  | { readonly type: "tint"; readonly black?: readonly [number, number, number]; readonly white?: readonly [number, number, number]; readonly amount?: number }
  | { readonly type: "flip"; readonly horizontal?: number; readonly vertical?: number }
  | { readonly type: "crop"; readonly left?: number; readonly top?: number; readonly right?: number; readonly bottom?: number }
  | { readonly type: "findEdges" }
  | { readonly type: "emboss" }
  | { readonly type: "lensDistortion"; readonly curvature?: number }
  | { readonly type: "gamma"; readonly gamma?: number }
  | { readonly type: "cornerPin"; readonly corners?: readonly [number, number, number, number, number, number, number, number] }
  | { readonly type: "vibrance"; readonly amount?: number }
  | { readonly type: "chromaticAberration"; readonly amount?: number }
  | { readonly type: "refineEdge"; readonly choke?: number; readonly soften?: number; readonly contrast?: number }
  | { readonly type: "lumaMask"; readonly low?: number; readonly high?: number; readonly softness?: number; readonly invert?: number }
  | { readonly type: "colourMask"; readonly keyHue?: number; readonly keySaturation?: number; readonly keyLightness?: number; readonly range?: number; readonly softness?: number; readonly invert?: number }
  | { readonly type: "chromaKey"; readonly keyHue?: number; readonly keySaturation?: number; readonly keyLightness?: number; readonly range?: number; readonly softness?: number; readonly spill?: number }
  /** Steadies a shaky clip from an analysis of its source; export analyses a source that has none. */
  | { readonly type: "stabilise"; readonly smoothing?: number; readonly crop?: number }
);
/** One colour range's change in hueSaturation: hue -180 to 180, saturation and luminance -1 to 1. */
export interface HueRange { readonly hue?: number; readonly saturation?: number; readonly luminance?: number; }
/** A colour wheel: `hue` in degrees (red 0, green 120, blue 240) and `amount` 0 to 1. */
export interface ColorWheel { readonly hue?: number; readonly amount?: number; readonly lightness?: number; }
/** Five outputs, 0 to 1, at inputs 0, 0.25, 0.5, 0.75 and 1. */
export type ToneCurve = readonly [number, number, number, number, number];
/** Replaces a video clip's effects, in the order they apply; `[]` removes them. */
/** One audio clip effect (docs/QUESTIONS.md, "Audio clip effects"). `enabled: false` bypasses it. */
export type AudioEffect = { readonly enabled?: boolean } & (
  | { readonly type: "highPass"; readonly cutoffHz: number }
  | { readonly type: "equalizer"; readonly lowDb?: number; readonly midDb?: number; readonly highDb?: number }
  | { readonly type: "compressor"; readonly thresholdDb: number; readonly ratio: number; readonly makeupDb?: number }
  | { readonly type: "noiseReduction"; readonly reductionDb?: number; readonly sensitivityDb?: number }
  | { readonly type: "humRemoval"; readonly frequencyHz?: number; readonly harmonics?: number; readonly reductionDb?: number }
  | { readonly type: "deEsser"; readonly frequencyHz?: number; readonly thresholdDb?: number; readonly reductionDb?: number }
  | { readonly type: "reverb"; readonly size?: number; readonly damping?: number; readonly mix?: number }
  | { readonly type: "enhanceSpeech"; readonly amount?: number }
  | { readonly type: "plugin"; readonly plugin: string }
);
/** Replaces an audio clip's effects, in the order they apply; `[]` removes them. */
export interface SetClipAudioEffectsOperation { readonly type: "setClipAudioEffects"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly effects: readonly AudioEffect[]; }
export function setClipAudioEffects(sequenceId: string, trackId: string, clipId: string, effects: readonly AudioEffect[]): SetClipAudioEffectsOperation {
  return { type: "setClipAudioEffects", sequenceId, trackId, clipId, effects };
}
export interface SetClipEffectsOperation { readonly type: "setClipEffects"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly effects: readonly VideoEffect[]; }
/** Holds a video clip on one source frame, or releases it with `hold: null`. */
/** What an audio clip holds. */
export type AudioType = "dialogue" | "music" | "sfx" | "ambience";
/** Sets or clears (null) an audio clip's type. */
export interface SetClipAudioTypeOperation { readonly type: "setClipAudioType"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly audioType: AudioType | null; }
export function setClipAudioType(sequenceId: string, trackId: string, clipId: string, audioType: AudioType | null): SetClipAudioTypeOperation {
  return { type: "setClipAudioType", sequenceId, trackId, clipId, audioType };
}
/** How a video clip combines with the tracks beneath it. */
export type BlendMode = "normal" | "multiply" | "screen" | "add" | "overlay";
/** Sets whether a re-timed audio clip keeps its pitch (true) or lets it follow its speed like tape (false). */
export interface SetClipMaintainPitchOperation { readonly type: "setClipMaintainPitch"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly maintain: boolean; }
export function setClipMaintainPitch(sequenceId: string, trackId: string, clipId: string, maintain: boolean): SetClipMaintainPitchOperation {
  return { type: "setClipMaintainPitch", sequenceId, trackId, clipId, maintain };
}
/** How a retimed video clip makes the frames between its source frames. */
export type FrameSampling = "nearest" | "blend" | "opticalFlow";
/** Sets a video clip's blend mode. */
/** A video transition kind. */
export type VideoTransitionKind = "dissolve" | "dipToBlack" | "dipToWhite" | "dipToColor" | "wipe" | "push" | "slide" | "irisRound" | "irisBox" | "clockWipe";
/** The way a wipe's edge or a pushed or sliding picture moves. */
export type TransitionDirection = "left" | "right" | "up" | "down";
/** `direction` applies to wipe, push and slide; `softness` (0-50 percent) to wipe, irisRound, irisBox and clockWipe; `color` (`#rrggbb`) to dipToColor. */
export interface SetTransitionStyleOperation { readonly type: "setTransitionStyle"; readonly sequenceId: string; readonly transitionId: string; readonly kind: VideoTransitionKind; readonly direction?: TransitionDirection; readonly softness?: number; readonly color?: string; }
export interface SetClipBlendModeOperation { readonly type: "setClipBlendMode"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly mode: BlendMode; }
export interface SetClipFrameSamplingOperation { readonly type: "setClipFrameSampling"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly sampling: FrameSampling; }
export interface TimeRemapPoint { readonly time: RationalTime; readonly source: RationalTime; }
export interface SetClipTimeRemapOperation { readonly type: "setClipTimeRemap"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly points: readonly TimeRemapPoint[] | null; }
export interface MulticamAngle { readonly mediaId: string; readonly delay: RationalTime; }
export interface CreateMulticamSourceOperation { readonly type: "createMulticamSource"; readonly id: string; readonly name: string; readonly angles: readonly MulticamAngle[]; readonly soundAngle?: number; }
export interface RemoveMulticamSourceOperation { readonly type: "removeMulticamSource"; readonly id: string; }
export interface SetMulticamSoundOperation { readonly type: "setMulticamSound"; readonly id: string; readonly soundAngle: number | null; }
export interface SetClipAngleOperation { readonly type: "setClipAngle"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly multicamId: string; readonly angle: number; }
export interface SetClipHoldOperation { readonly type: "setClipHold"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly hold: RationalTime | null; }
export interface SetTrackLockedOperation { readonly type: "setTrackLocked"; readonly sequenceId: string; readonly trackId: string; readonly locked: boolean; }
/** Whether a track stays in sync when another track's edit shifts later material. */
export interface SetTrackSyncLockOperation { readonly type: "setTrackSyncLock"; readonly sequenceId: string; readonly trackId: string; readonly syncLocked: boolean; }
export interface SetTrackVisibleOperation { readonly type: "setTrackVisible"; readonly sequenceId: string; readonly trackId: string; readonly visible: boolean; }
export interface SetTrackMutedOperation { readonly type: "setTrackMuted"; readonly sequenceId: string; readonly trackId: string; readonly muted: boolean; }
export interface ReorderTrackOperation { readonly type: "reorderTrack"; readonly sequenceId: string; readonly trackId: string; readonly destinationIndex: number; }
export interface InsertClipOperation { readonly type: "insertClip"; readonly sequenceId: string; readonly trackId: string; readonly id: string; readonly mediaId: string; readonly timelineStart: RationalTime; readonly sourceStart: RationalTime; readonly sourceDuration: RationalTime; }
export interface MoveClipOperation { readonly type: "moveClip"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly timelineStart: RationalTime; }
export interface SlipClipOperation { readonly type: "slipClip"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly sourceDelta: RationalTime; }
export interface RollEditOperation { readonly type: "rollEdit"; readonly sequenceId: string; readonly trackId: string; readonly leftClipId: string; readonly rightClipId: string; readonly delta: RationalTime; }
export interface SlideEditOperation { readonly type: "slideEdit"; readonly sequenceId: string; readonly trackId: string; readonly previousClipId: string; readonly clipId: string; readonly nextClipId: string; readonly delta: RationalTime; }
export interface TrimClipOperation { readonly type: "trimClip"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly timelineStart: RationalTime; readonly sourceStart: RationalTime; readonly sourceDuration: RationalTime; }
export interface ClipTransform { readonly positionX: number; readonly positionY: number; readonly scaleX: number; readonly scaleY: number; readonly rotationDegrees: number; readonly anchorX: number; readonly anchorY: number; readonly opacity: number; readonly cropLeft: number; readonly cropTop: number; readonly cropRight: number; readonly cropBottom: number; }
export interface SetClipTransformOperation { readonly type: "setClipTransform"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly transform: ClipTransform; }
export type AnimatedProperty = "positionX" | "positionY" | "scaleX" | "scaleY" | "rotation" | "opacity" | "audioGain" | EffectProperty;
/** Setting `setting` of the clip's effect at stack position `index`. */
export interface EffectProperty { readonly effect: { readonly index: number; readonly setting: number } }
/** The keyframe property for an effect setting. */
export function effectProperty(index: number, setting: number): EffectProperty { return { effect: { index, setting } }; }
/** A custom ease: the curve leaves through (outX, outY) and arrives through (inX, inY), each 0 to 1. */
export interface BezierEase { readonly bezier: { readonly outX: number; readonly outY: number; readonly inX: number; readonly inY: number } }
export type KeyframeInterpolation = "hold" | "linear" | "easeIn" | "easeOut" | "easeInOut" | BezierEase;
export interface SetClipKeyframeOperation { readonly type: "setClipKeyframe"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly property: AnimatedProperty; readonly time: RationalTime; readonly value: number; readonly interpolation: KeyframeInterpolation; }
export interface DeleteClipKeyframeOperation { readonly type: "deleteClipKeyframe"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly property: AnimatedProperty; readonly time: RationalTime; }
export interface SplitClipOperation { readonly type: "splitClip"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly rightClipId: string; readonly timelinePosition: RationalTime; readonly linkedIds?: readonly LinkedClipId[]; readonly newLinkId?: string; }
/** New clip ID assigned for one other member of a linked clip's group. */
export interface LinkedClipId { readonly clipId: string; readonly newClipId: string; }
export interface DeleteClipOperation { readonly type: "deleteClip"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; }
export interface TransactionRequest { readonly requestId: string; readonly apiVersion: typeof API_VERSION; readonly expectedRevision: number; readonly label: string; readonly dryRun: boolean; readonly operations: readonly Operation[]; }

export function recipeRequest(options: { manifest: RecipeManifest; inputs?: Readonly<Record<string, unknown>> }): RecipeRequest {
  if (!options?.manifest || typeof options.manifest !== "object" || Array.isArray(options.manifest)) throw new TypeError("manifest must be an object");
  if (options.inputs === null || (options.inputs !== undefined && (typeof options.inputs !== "object" || Array.isArray(options.inputs)))) throw new TypeError("inputs must be an object");
  return { manifest: options.manifest, inputs: options.inputs ?? {} };
}

export function rationalTime(value: number, timescale: number): RationalTime {
  if (!Number.isInteger(value) || !Number.isInteger(timescale) || timescale <= 0) throw new TypeError("invalid rational time");
  return { value, timescale };
}
export function importMedia(id: string, sourcePath: string): ImportMediaOperation { return { type: "importMedia", id, sourcePath }; }
export function setMediaProxy(mediaId: string, proxyPath: string | null, sourceSha256: string | null = null, sourceBytes: number | null = null): SetMediaProxyOperation {
  if (proxyPath !== null && !proxyPath.trim()) throw new TypeError("proxyPath must not be empty");
  if (proxyPath === null && (sourceSha256 !== null || sourceBytes !== null)) throw new TypeError("cleared proxies cannot retain a source fingerprint");
  if ((sourceSha256 === null) !== (sourceBytes === null)) throw new TypeError("sourceSha256 and sourceBytes must be supplied together");
  if (sourceSha256 !== null && (!sourceSha256.match(/^[0-9a-f]{64}$/) || !Number.isSafeInteger(sourceBytes) || (sourceBytes ?? 0) <= 0)) throw new TypeError("proxy assignments require a lowercase SHA-256 and positive source byte length");
  return { type: "setMediaProxy", mediaId, proxyPath, sourceSha256, sourceBytes };
}
export function createSequence(id: string, name: string): CreateSequenceOperation { return { type: "createSequence", id, name }; }
export function renameSequence(sequenceId: string, name: string): RenameSequenceOperation { return { type: "renameSequence", sequenceId, name }; }
export function nestSequence(id: string, sequenceId: string): NestSequenceOperation { return { type: "nestSequence", id, sequenceId }; }
export function addAdjustmentLayer(id: string): AddAdjustmentLayerOperation { return { type: "addAdjustmentLayer", id }; }
export function duplicateSequence(sequenceId: string, id: string, name: string): DuplicateSequenceOperation { return { type: "duplicateSequence", sequenceId, id, name }; }
export function deleteSequence(sequenceId: string): DeleteSequenceOperation { return { type: "deleteSequence", sequenceId }; }
export function setSequenceCanvas(sequenceId: string, width: number, height: number): SetSequenceCanvasOperation {
  if (!Number.isSafeInteger(width) || !Number.isSafeInteger(height) || width <= 0 || height <= 0) throw new TypeError("canvas dimensions must be positive integers");
  return { type: "setSequenceCanvas", sequenceId, width, height };
}
export function createTrack(sequenceId: string, id: string, kind: "video" | "audio"): CreateTrackOperation {
  if (kind !== "video" && kind !== "audio") throw new TypeError("kind must be video or audio");
  return { type: "createTrack", sequenceId, id, kind };
}
export function deleteTrack(sequenceId: string, trackId: string): DeleteTrackOperation { return { type: "deleteTrack", sequenceId, trackId }; }
export function moveClipToTrack(sequenceId: string, clipId: string, fromTrackId: string, toTrackId: string, timelineStart: RationalTime): MoveClipToTrackOperation { return { type: "moveClipToTrack", sequenceId, clipId, fromTrackId, toTrackId, timelineStart }; }
export function setClipSpeed(sequenceId: string, trackId: string, clipId: string, speed: RationalTime): SetClipSpeedOperation { return { type: "setClipSpeed", sequenceId, trackId, clipId, speed }; }
export function addCaption(sequenceId: string, caption: CaptionValue): CaptionOperation {
  if (!caption.text.trim()) throw new TypeError("caption text must not be empty");
  return { type: "addCaption", sequenceId, caption };
}
export function updateCaption(sequenceId: string, caption: CaptionValue): CaptionOperation {
  if (!caption.text.trim()) throw new TypeError("caption text must not be empty");
  return { type: "updateCaption", sequenceId, caption };
}
export function deleteCaption(sequenceId: string, captionId: string): CaptionOperation {
  return { type: "deleteCaption", sequenceId, captionId };
}
export function replaceCaptions(sequenceId: string, captions: readonly CaptionValue[]): CaptionOperation {
  return { type: "replaceCaptions", sequenceId, captions };
}
function trackName(name: string): string {
  if (!name.trim() || name !== name.trim() || name.length > 60) throw new TypeError("a caption track name needs 1 to 60 characters, without spaces at either end");
  return name;
}
/** Adds an empty caption track after the others and makes it active. */
export function addCaptionTrack(sequenceId: string, name: string): CaptionOperation { return { type: "addCaptionTrack", sequenceId, name: trackName(name) }; }
/** Makes the caption track at `index` (from 0) active. */
export function selectCaptionTrack(sequenceId: string, index: number): CaptionOperation { return { type: "selectCaptionTrack", sequenceId, index }; }
export function renameCaptionTrack(sequenceId: string, index: number, name: string): CaptionOperation { return { type: "renameCaptionTrack", sequenceId, index, name: trackName(name) }; }
/** Removes a caption track and its captions; a sequence keeps one. */
export function deleteCaptionTrack(sequenceId: string, index: number): CaptionOperation { return { type: "deleteCaptionTrack", sequenceId, index }; }
/** Shows a second caption track with the active one in Program and burn-in; null for none. */
export function showCaptionTrackWith(sequenceId: string, index: number | null): CaptionOperation { return { type: "showCaptionTrackWith", sequenceId, index }; }
/** Sets a caption track's ISO 639-2 language (three lowercase letters, such as "eng"); null clears it.
 * Only the shape is checked here; Prism refuses codes not on the ISO 639-2 list. */
export function setCaptionTrackLanguage(sequenceId: string, index: number, language: string | null): CaptionOperation {
  if (language !== null && !/^[a-z]{3}$/.test(language)) throw new TypeError("a caption track language is three lowercase letters, such as \"eng\"");
  return { type: "setCaptionTrackLanguage", sequenceId, index, language };
}
/** Sets a sequence's caption style; null gives it the standard look. */
export function setCaptionStyle(sequenceId: string, style: CaptionStyle | null): CaptionOperation { return { type: "setCaptionStyle", sequenceId, style }; }
/** Gives a caption track its own style; null makes it use the sequence's. */
export function setCaptionTrackStyle(sequenceId: string, index: number, style: CaptionStyle | null): CaptionOperation { return { type: "setCaptionTrackStyle", sequenceId, index, style }; }
/** Replaces every caption of one caption track, active or not. */
export function replaceTrackCaptions(sequenceId: string, index: number, captions: readonly CaptionValue[]): CaptionOperation { return { type: "replaceTrackCaptions", sequenceId, index, captions }; }
export function setClipSource(sequenceId: string, trackId: string, clipId: string, mediaId: string, sourceStart: RationalTime): SetClipSourceOperation {
  return { type: "setClipSource", sequenceId, trackId, clipId, mediaId, sourceStart };
}
export function setClipEffects(sequenceId: string, trackId: string, clipId: string, effects: readonly VideoEffect[]): SetClipEffectsOperation {
  return { type: "setClipEffects", sequenceId, trackId, clipId, effects };
}
export function setClipTimeRemap(sequenceId: string, trackId: string, clipId: string, points: readonly TimeRemapPoint[] | null): SetClipTimeRemapOperation {
  return { type: "setClipTimeRemap", sequenceId, trackId, clipId, points };
}
/** Adds a multicam source of 2 to 9 angles; soundAngle (from 0) keeps the sound on one angle. */
export function createMulticamSource(id: string, name: string, angles: readonly MulticamAngle[], soundAngle?: number): CreateMulticamSourceOperation {
  return soundAngle === undefined ? { type: "createMulticamSource", id, name, angles } : { type: "createMulticamSource", id, name, angles, soundAngle };
}

/** Removes a multicam source no clip uses. */
export function removeMulticamSource(id: string): RemoveMulticamSourceOperation {
  return { type: "removeMulticamSource", id };
}

/** Keeps a multicam source's sound on one angle (from 0), or with null lets it follow the picture. */
export function setMulticamSound(id: string, soundAngle: number | null): SetMulticamSoundOperation {
  return { type: "setMulticamSound", id, soundAngle };
}

/** Plays an angle (from 0) of a multicam source in a clip, at the same moment. */
export function setClipAngle(sequenceId: string, trackId: string, clipId: string, multicamId: string, angle: number): SetClipAngleOperation {
  return { type: "setClipAngle", sequenceId, trackId, clipId, multicamId, angle };
}

export function setClipHold(sequenceId: string, trackId: string, clipId: string, hold: RationalTime | null): SetClipHoldOperation {
  return { type: "setClipHold", sequenceId, trackId, clipId, hold };
}
export function setClipBlendMode(sequenceId: string, trackId: string, clipId: string, mode: BlendMode): SetClipBlendModeOperation {
  return { type: "setClipBlendMode", sequenceId, trackId, clipId, mode };
}
export function setClipFrameSampling(sequenceId: string, trackId: string, clipId: string, sampling: FrameSampling): SetClipFrameSamplingOperation {
  return { type: "setClipFrameSampling", sequenceId, trackId, clipId, sampling };
}
/** Changes a video transition to another video kind, keeping its duration. Throws for a direction, softness or colour the kind does not take. */
export function setTransitionStyle(sequenceId: string, transitionId: string, kind: VideoTransitionKind, options: { readonly direction?: TransitionDirection; readonly softness?: number; readonly color?: string } = {}): SetTransitionStyleOperation {
  const { direction, softness, color } = options;
  if (direction !== undefined && kind !== "wipe" && kind !== "push" && kind !== "slide") throw new TypeError("direction applies to wipe, push and slide");
  const softEdged = kind === "wipe" || kind === "irisRound" || kind === "irisBox" || kind === "clockWipe";
  if (softness !== undefined && (!softEdged || !Number.isInteger(softness) || softness < 0 || softness > 50)) throw new TypeError("softness applies to wipe, irisRound, irisBox and clockWipe and must be a whole number from 0 to 50");
  if (color !== undefined && (kind !== "dipToColor" || !/^#[0-9A-Fa-f]{6}$/.test(color))) throw new TypeError("color applies to dipToColor and must be #rrggbb");
  return { type: "setTransitionStyle", sequenceId, transitionId, kind, ...(direction === undefined ? {} : { direction }), ...(softness === undefined ? {} : { softness }), ...(color === undefined ? {} : { color: color.toLowerCase() }) };
}
export function setTrackLocked(sequenceId: string, trackId: string, locked: boolean): SetTrackLockedOperation {
  if (typeof locked !== "boolean") throw new TypeError("locked must be a boolean");
  return { type: "setTrackLocked", sequenceId, trackId, locked };
}
export function setTrackSyncLock(sequenceId: string, trackId: string, syncLocked: boolean): SetTrackSyncLockOperation {
  if (typeof syncLocked !== "boolean") throw new TypeError("syncLocked must be a boolean");
  return { type: "setTrackSyncLock", sequenceId, trackId, syncLocked };
}
export function setTrackVisible(sequenceId: string, trackId: string, visible: boolean): SetTrackVisibleOperation {
  if (typeof visible !== "boolean") throw new TypeError("visible must be a boolean");
  return { type: "setTrackVisible", sequenceId, trackId, visible };
}
export function setTrackMuted(sequenceId: string, trackId: string, muted: boolean): SetTrackMutedOperation {
  if (typeof muted !== "boolean") throw new TypeError("muted must be a boolean");
  return { type: "setTrackMuted", sequenceId, trackId, muted };
}
export function reorderTrack(sequenceId: string, trackId: string, destinationIndex: number): ReorderTrackOperation {
  if (!Number.isInteger(destinationIndex) || destinationIndex < 0) throw new TypeError("destinationIndex must be a nonnegative integer");
  return { type: "reorderTrack", sequenceId, trackId, destinationIndex };
}
export function addMarker(sequenceId: string, id: string, time: RationalTime, label: string): AddMarkerOperation {
  if (!label.trim()) throw new TypeError("label must not be empty");
  return { type: "addMarker", sequenceId, id, time, label };
}
export function deleteMarker(sequenceId: string, markerId: string): DeleteMarkerOperation { return { type: "deleteMarker", sequenceId, markerId }; }
export function addClipMarker(id: string, mediaId: string, time: RationalTime, label: string): AddClipMarkerOperation {
  if (!label.trim()) throw new TypeError("label must not be empty");
  return { type: "addClipMarker", id, mediaId, time, label };
}
export function renameClipMarker(markerId: string, label: string): RenameClipMarkerOperation {
  if (!label.trim()) throw new TypeError("label must not be empty");
  return { type: "renameClipMarker", markerId, label };
}
export function deleteClipMarker(markerId: string): DeleteClipMarkerOperation { return { type: "deleteClipMarker", markerId }; }
/** Colours a sequence or clip marker. */
export function addLut(id: string, sourcePath: string): AddLutOperation { return { type: "addLut", id, sourcePath }; }
export function setAudioPlugin(plugin: AudioPlugin): SetAudioPluginOperation { return { type: "setAudioPlugin", ...plugin }; }
export function relinkLut(id: string, sourcePath: string): RelinkLutOperation { return { type: "relinkLut", id, sourcePath }; }
export function setMarkerComment(markerId: string, comment: string): SetMarkerCommentOperation {
  if (comment.includes("\0") || new TextEncoder().encode(comment).length > 4096) {
    throw new RangeError("comment must be at most 4096 UTF-8 bytes and contain no NUL");
  }
  return { type: "setMarkerComment", markerId, comment };
}
export function setMarkerDuration(markerId: string, duration: RationalTime): SetMarkerDurationOperation {
  if (duration.value < 0) throw new RangeError("duration must be non-negative");
  return { type: "setMarkerDuration", markerId, duration };
}
export function setMarkerColor(markerId: string, color: MarkerColor): SetMarkerColorOperation { return { type: "setMarkerColor", markerId, color }; }
export function titleValue(value: Omit<TitleValue, "fill" | "stroke" | "background"> & Partial<Pick<TitleValue, "fill" | "stroke" | "background">>): TitleValue {
  const result: TitleValue = { fill: { red: 1, green: 1, blue: 1, alpha: 1 }, stroke: null, background: null, ...value };
  if (!result.text.trim() || !result.fontFamily.trim() || !Number.isFinite(result.fontSize) || result.fontSize <= 0) throw new TypeError("invalid title text or typography");
  return result;
}
export function addTitle(sequenceId: string, title: Parameters<typeof titleValue>[0]): AddTitleOperation { return { type: "addTitle", sequenceId, title: titleValue(title) }; }
export function updateTitle(sequenceId: string, title: Parameters<typeof titleValue>[0]): UpdateTitleOperation { return { type: "updateTitle", sequenceId, title: titleValue(title) }; }
export function deleteTitle(sequenceId: string, titleId: string): DeleteTitleOperation { return { type: "deleteTitle", sequenceId, titleId }; }
export function setTitleStyle(sequenceId: string, titleId: string, style: TitleStyle): SetTitleStyleOperation { return { type: "setTitleStyle", sequenceId, titleId, style }; }
/** Animates a title, keeping the rest of its style. */
export function setTitleAnimation(sequenceId: string, titleId: string, animation: TitleAnimation): SetTitleAnimationOperation { return { type: "setTitleAnimation", sequenceId, titleId, animation }; }
export function bezierEase(outX: number, outY: number, inX: number, inY: number): BezierEase { return { bezier: { outX, outY, inX, inY } }; }
function linkedFields(linkedIds: readonly LinkedClipId[], newLinkId: string | undefined): { linkedIds?: readonly LinkedClipId[]; newLinkId?: string } {
  const members = linkedIds.map((entry) => entry.clipId);
  if (new Set(members).size !== members.length) throw new RangeError("each linked clip may be named once");
  return {
    ...(linkedIds.length > 0 ? { linkedIds: linkedIds.map(({ clipId, newClipId }) => ({ clipId, newClipId })) } : {}),
    ...(newLinkId === undefined ? {} : { newLinkId }),
  };
}

export function duplicateClip(sequenceId: string, trackId: string, clipId: string, newClipId: string, timelineStart: RationalTime, linkedIds: readonly LinkedClipId[] = [], newLinkId?: string): DuplicateClipOperation {
  return { type: "duplicateClip", sequenceId, trackId, clipId, newClipId, timelineStart, ...linkedFields(linkedIds, newLinkId) };
}
export function rippleDelete(sequenceId: string, trackId: string, clipId: string): RippleDeleteOperation { return { type: "rippleDelete", sequenceId, trackId, clipId }; }
export function linkClips(sequenceId: string, linkId: string, clipIds: readonly string[]): LinkClipsOperation {
  if (clipIds.length < 2) throw new TypeError("a link needs at least two clips");
  if (new Set(clipIds).size !== clipIds.length) throw new TypeError("linked clips must be distinct");
  return { type: "linkClips", sequenceId, linkId, clipIds: [...clipIds] };
}
export function unlinkClips(sequenceId: string, linkId: string): UnlinkClipsOperation { return { type: "unlinkClips", sequenceId, linkId }; }
export function rippleTrim(sequenceId: string, trackId: string, clipId: string, edge: "start" | "end", delta: RationalTime): RippleTrimOperation {
  if (edge !== "start" && edge !== "end") throw new TypeError("edge must be start or end");
  if (delta.value === 0) throw new TypeError("delta must be non-zero");
  return { type: "rippleTrim", sequenceId, trackId, clipId, edge, delta };
}
function editPlacements(placements: readonly EditPlacement[]): EditPlacement[] {
  if (placements.length === 0) throw new RangeError("an edit needs at least one placement");
  if (new Set(placements.map((p) => p.trackId)).size !== placements.length) throw new RangeError("each target track may be used once");
  const first = placements[0].sourceDuration;
  if (placements.some((p) => p.sourceDuration.value * first.timescale !== first.value * p.sourceDuration.timescale)) {
    throw new RangeError("placements must share one duration");
  }
  return placements.map(({ trackId, clipId, mediaId, sourceStart, sourceDuration }) => ({ trackId, clipId, mediaId, sourceStart, sourceDuration }));
}
function uniqueBy<T>(entries: readonly T[], key: (entry: T) => string, label: string): T[] {
  if (new Set(entries.map(key)).size !== entries.length) throw new RangeError(`each ${label} may be named once`);
  return [...entries];
}
/** Splits clips straddling `time` on unlocked tracks, ripples later material and places new clips. */
export function insertEdit(sequenceId: string, time: RationalTime, placements: readonly EditPlacement[], splitIds: readonly LinkedClipId[] = [], splitLinkIds: readonly SplitLinkId[] = [], linkId?: string): InsertEditOperation {
  return {
    type: "insertEdit", sequenceId, time, placements: editPlacements(placements),
    splitIds: uniqueBy(splitIds, (entry) => entry.clipId, "clipId"),
    splitLinkIds: uniqueBy(splitLinkIds, (entry) => entry.linkId, "linkId"),
    ...(linkId === undefined ? {} : { linkId }),
  };
}
/** Replaces material under [time, time + duration) on the target tracks, without ripple. */
export function overwriteEdit(sequenceId: string, time: RationalTime, placements: readonly EditPlacement[], splitIds: readonly LinkedClipId[] = [], linkId?: string): OverwriteEditOperation {
  return {
    type: "overwriteEdit", sequenceId, time, placements: editPlacements(placements),
    splitIds: uniqueBy(splitIds, (entry) => entry.clipId, "clipId"),
    ...(linkId === undefined ? {} : { linkId }),
  };
}
function range(type: RangeOperation["type"], sequenceId: string, trackIds: readonly string[], start: RationalTime, end: RationalTime, splitIds: readonly LinkedClipId[]): RangeOperation {
  if (trackIds.length === 0) throw new RangeError("a range edit needs at least one target track");
  if (new Set(trackIds).size !== trackIds.length) throw new RangeError("target tracks must be distinct");
  if (start.value * end.timescale >= end.value * start.timescale) throw new RangeError("range start must be before its end");
  return { type, sequenceId, trackIds: [...trackIds], start, end, splitIds: uniqueBy(splitIds, (entry) => entry.clipId, "clipId") };
}
/** Removes material in [start, end) on the target tracks, leaving a gap. */
export function liftRange(sequenceId: string, trackIds: readonly string[], start: RationalTime, end: RationalTime, splitIds: readonly LinkedClipId[] = []): RangeOperation {
  return range("liftRange", sequenceId, trackIds, start, end, splitIds);
}
/** Lifts [start, end) on the target tracks, then closes the gap under the ripple rule. */
export function extractRange(sequenceId: string, trackIds: readonly string[], start: RationalTime, end: RationalTime, splitIds: readonly LinkedClipId[] = []): RangeOperation {
  return range("extractRange", sequenceId, trackIds, start, end, splitIds);
}
function coversExactly(named: readonly string[], expected: ReadonlySet<string>, label: string): void {
  const set = new Set(named);
  if (set.size !== named.length || set.size !== expected.size || [...expected].some((id) => !set.has(id))) {
    throw new RangeError(`${label} must give every payload item exactly one new ID`);
  }
}
/** Pastes a clipboard payload at `time` from `baseTrackId` down. */
export function pasteClips(sequenceId: string, payload: ClipboardPayload, time: RationalTime, baseTrackId: string, mode: "insert" | "overwrite", clipIds: readonly LinkedClipId[], linkIds: readonly SplitLinkId[] = [], splitIds: readonly LinkedClipId[] = [], splitLinkIds: readonly SplitLinkId[] = []): PasteClipsOperation {
  if (mode !== "insert" && mode !== "overwrite") throw new TypeError("mode must be insert or overwrite");
  if (payload.version !== CLIPBOARD_VERSION || payload.clips.length === 0) throw new RangeError("payload must be a non-empty version 1 clipboard");
  coversExactly(clipIds.map((entry) => entry.clipId), new Set(payload.clips.map((clip) => clip.sourceId)), "clipIds");
  coversExactly(linkIds.map((entry) => entry.linkId), new Set((payload.links ?? []).map((link) => link.sourceId)), "linkIds");
  return {
    type: "pasteClips", sequenceId, payload, time, baseTrackId, mode,
    clipIds: [...clipIds], linkIds: [...linkIds],
    splitIds: uniqueBy(splitIds, (entry) => entry.clipId, "clipId"),
    splitLinkIds: uniqueBy(splitLinkIds, (entry) => entry.linkId, "linkId"),
  };
}
function clipRefs(clips: readonly ClipRef[]): ClipRef[] {
  if (clips.length === 0) throw new TypeError("a selection needs at least one clip");
  if (new Set(clips.map((clip) => clip.clipId)).size !== clips.length) throw new TypeError("selected clips must be distinct");
  return clips.map(({ trackId, clipId }) => ({ trackId, clipId }));
}
export function moveClips(sequenceId: string, clips: readonly ClipRef[], delta: RationalTime): MoveClipsOperation {
  return { type: "moveClips", sequenceId, clips: clipRefs(clips), delta };
}
export function deleteClips(sequenceId: string, clips: readonly ClipRef[]): DeleteClipsOperation {
  return { type: "deleteClips", sequenceId, clips: clipRefs(clips) };
}
export function rippleDeleteGap(sequenceId: string, trackId: string, start: RationalTime, end: RationalTime): RippleDeleteGapOperation {
  if (start.value * end.timescale >= end.value * start.timescale) throw new RangeError("gap start must be before its end");
  return { type: "rippleDeleteGap", sequenceId, trackId, start, end };
}
export function rippleDeleteClips(sequenceId: string, clips: readonly ClipRef[]): RippleDeleteClipsOperation {
  return { type: "rippleDeleteClips", sequenceId, clips: clipRefs(clips) };
}
export function addTransition(sequenceId: string, id: string, outgoingClip: string, incomingClip: string, duration: RationalTime, alignment: TransitionAlignment = "centered", kind: TransitionKind = "dissolve"): AddTransitionOperation {
  if (!["dissolve", "dipToBlack", "dipToWhite", "wipe", "push", "slide", "constantPower", "constantGain", "exponentialFade"].includes(kind)) throw new TypeError("kind must be dissolve, dipToBlack, dipToWhite, wipe, push, slide, constantPower, constantGain or exponentialFade");
  return { type: "addTransition", sequenceId, id, outgoingClip, incomingClip, duration, alignment, kind };
}
export function deleteTransition(sequenceId: string, transitionId: string): DeleteTransitionOperation { return { type: "deleteTransition", sequenceId, transitionId }; }
export function insertClip(sequenceId: string, trackId: string, id: string, mediaId: string, timelineStart: RationalTime, sourceStart: RationalTime, sourceDuration: RationalTime): InsertClipOperation {
  return { type: "insertClip", sequenceId, trackId, id, mediaId, timelineStart, sourceStart, sourceDuration };
}
export function moveClip(sequenceId: string, trackId: string, clipId: string, timelineStart: RationalTime): MoveClipOperation { return { type: "moveClip", sequenceId, trackId, clipId, timelineStart }; }
export function slipClip(sequenceId: string, trackId: string, clipId: string, sourceDelta: RationalTime): SlipClipOperation { return { type: "slipClip", sequenceId, trackId, clipId, sourceDelta }; }
export function rollEdit(sequenceId: string, trackId: string, leftClipId: string, rightClipId: string, delta: RationalTime): RollEditOperation { return { type: "rollEdit", sequenceId, trackId, leftClipId, rightClipId, delta }; }
export function slideEdit(sequenceId: string, trackId: string, previousClipId: string, clipId: string, nextClipId: string, delta: RationalTime): SlideEditOperation { return { type: "slideEdit", sequenceId, trackId, previousClipId, clipId, nextClipId, delta }; }
export function trimClip(sequenceId: string, trackId: string, clipId: string, timelineStart: RationalTime, sourceStart: RationalTime, sourceDuration: RationalTime): TrimClipOperation {
  return { type: "trimClip", sequenceId, trackId, clipId, timelineStart, sourceStart, sourceDuration };
}
export function clipTransform(value: Partial<ClipTransform> = {}): ClipTransform {
  const transform: ClipTransform = { positionX: 0, positionY: 0, scaleX: 1, scaleY: 1, rotationDegrees: 0, anchorX: 0.5, anchorY: 0.5, opacity: 1, cropLeft: 0, cropTop: 0, cropRight: 0, cropBottom: 0, ...value };
  const values = Object.values(transform);
  if (!values.every(Number.isFinite)) throw new TypeError("transform values must be finite numbers");
  if (transform.scaleX <= 0 || transform.scaleY <= 0) throw new TypeError("transform scale must be positive");
  if (![transform.anchorX, transform.anchorY, transform.opacity, transform.cropLeft, transform.cropTop, transform.cropRight, transform.cropBottom].every((item) => item >= 0 && item <= 1)) throw new TypeError("anchor, opacity, and crop values must be normalized");
  if (transform.cropLeft + transform.cropRight >= 1 || transform.cropTop + transform.cropBottom >= 1) throw new TypeError("crop must retain a positive source area");
  return transform;
}
export function setClipTransform(sequenceId: string, trackId: string, clipId: string, transform: Partial<ClipTransform>): SetClipTransformOperation {
  return { type: "setClipTransform", sequenceId, trackId, clipId, transform: clipTransform(transform) };
}
export function setClipKeyframe(sequenceId: string, trackId: string, clipId: string, property: AnimatedProperty, time: RationalTime, value: number, interpolation: KeyframeInterpolation = "linear"): SetClipKeyframeOperation {
  if (!Number.isFinite(value)) throw new TypeError("keyframe value must be finite");
  return { type: "setClipKeyframe", sequenceId, trackId, clipId, property, time, value, interpolation };
}
export function deleteClipKeyframe(sequenceId: string, trackId: string, clipId: string, property: AnimatedProperty, time: RationalTime): DeleteClipKeyframeOperation {
  return { type: "deleteClipKeyframe", sequenceId, trackId, clipId, property, time };
}
export function splitClip(sequenceId: string, trackId: string, clipId: string, rightClipId: string, timelinePosition: RationalTime, linkedIds: readonly LinkedClipId[] = [], newLinkId?: string): SplitClipOperation {
  return { type: "splitClip", sequenceId, trackId, clipId, rightClipId, timelinePosition, ...linkedFields(linkedIds, newLinkId) };
}
export function deleteClip(sequenceId: string, trackId: string, clipId: string): DeleteClipOperation { return { type: "deleteClip", sequenceId, trackId, clipId }; }
export function transaction(requestId: string, expectedRevision: number, label: string, operations: readonly Operation[], dryRun = true): TransactionRequest {
  if (!label.trim()) throw new TypeError("label must not be empty");
  if (!Number.isInteger(expectedRevision) || expectedRevision < 0) throw new TypeError("expectedRevision must be a nonnegative integer");
  if (!Array.isArray(operations)) throw new TypeError("operations must be an array");
  if (typeof dryRun !== "boolean") throw new TypeError("dryRun must be a boolean");
  return { requestId, apiVersion: API_VERSION, expectedRevision, label, dryRun, operations };
}

/** Task 8 audio mix controls. Gains are linear (0 to 4); pan runs from -1 (left) to 1 (right). */
export interface SetTrackGainOperation { readonly type: "setTrackGain"; readonly sequenceId: string; readonly trackId: string; readonly gain: number; }
export interface SetTrackPanOperation { readonly type: "setTrackPan"; readonly sequenceId: string; readonly trackId: string; readonly pan: number; }
export interface SetTrackLimiterOperation { readonly type: "setTrackLimiter"; readonly sequenceId: string; readonly trackId: string; readonly ceilingDb: number | null; }
export interface Ducking { readonly depthDb: number; readonly thresholdDb: number; readonly fadeMs: number; }
/** Marks a voice track, or sets how a track ducks under voice tracks. A voice track cannot duck. */
export interface SetTrackDuckingOperation { readonly type: "setTrackDucking"; readonly sequenceId: string; readonly trackId: string; readonly voice: boolean; readonly ducking: Ducking | null; }
export interface SetTrackEffectsOperation { readonly type: "setTrackEffects"; readonly sequenceId: string; readonly trackId: string; readonly stereoWidth: number; readonly invertPolarity: boolean; }
export interface SetTrackSoloOperation { readonly type: "setTrackSolo"; readonly sequenceId: string; readonly trackId: string; readonly solo: boolean; }
export interface SetClipFadesOperation { readonly type: "setClipFades"; readonly sequenceId: string; readonly trackId: string; readonly clipId: string; readonly fadeIn: RationalTime; readonly fadeOut: RationalTime; }
export interface SetMasterGainOperation { readonly type: "setMasterGain"; readonly sequenceId: string; readonly gain: number; }
function audioGain(gain: number): number {
  if (!Number.isFinite(gain) || gain < 0 || gain > 4) throw new RangeError("gain must be from 0 to 4");
  return gain;
}
export function setTrackGain(sequenceId: string, trackId: string, gain: number): SetTrackGainOperation {
  return { type: "setTrackGain", sequenceId, trackId, gain: audioGain(gain) };
}
export function setTrackPan(sequenceId: string, trackId: string, pan: number): SetTrackPanOperation {
  if (!Number.isFinite(pan) || pan < -1 || pan > 1) throw new RangeError("pan must be from -1 to 1");
  return { type: "setTrackPan", sequenceId, trackId, pan };
}
export function setTrackLimiter(sequenceId: string, trackId: string, ceilingDb: number | null): SetTrackLimiterOperation {
  return { type: "setTrackLimiter", sequenceId, trackId, ceilingDb };
}

export function setTrackDucking(sequenceId: string, trackId: string, voice: boolean, ducking: Ducking | null): SetTrackDuckingOperation {
  if (voice && ducking !== null) throw new RangeError("a voice track cannot duck");
  return { type: "setTrackDucking", sequenceId, trackId, voice, ducking };
}

export function setTrackEffects(sequenceId: string, trackId: string, stereoWidth: number, invertPolarity: boolean): SetTrackEffectsOperation {
  return { type: "setTrackEffects", sequenceId, trackId, stereoWidth, invertPolarity };
}
/** Replaces an audio track's insert effects (at most 5), in the order they apply before its fader; `[]` removes them. */
export interface SetTrackAudioEffectsOperation { readonly type: "setTrackAudioEffects"; readonly sequenceId: string; readonly trackId: string; readonly effects: readonly AudioEffect[]; }
export function setTrackAudioEffects(sequenceId: string, trackId: string, effects: readonly AudioEffect[]): SetTrackAudioEffectsOperation {
  return { type: "setTrackAudioEffects", sequenceId, trackId, effects };
}

export function setTrackSolo(sequenceId: string, trackId: string, solo: boolean): SetTrackSoloOperation {
  return { type: "setTrackSolo", sequenceId, trackId, solo };
}
export function setClipFades(sequenceId: string, trackId: string, clipId: string, fadeIn: RationalTime, fadeOut: RationalTime): SetClipFadesOperation {
  if (fadeIn.value < 0 || fadeOut.value < 0) throw new RangeError("fades must not be negative");
  return { type: "setClipFades", sequenceId, trackId, clipId, fadeIn, fadeOut };
}
export function setMasterGain(sequenceId: string, gain: number): SetMasterGainOperation {
  return { type: "setMasterGain", sequenceId, gain: audioGain(gain) };
}
/** Drop-frame (HH:MM:SS;FF) or non-drop-frame timecode for a 29.97 or 59.94 fps sequence. */
export interface SetSequenceTimecodeOperation { readonly type: "setSequenceTimecode"; readonly sequenceId: string; readonly dropFrame: boolean; }
export function setSequenceTimecode(sequenceId: string, dropFrame: boolean): SetSequenceTimecodeOperation {
  return { type: "setSequenceTimecode", sequenceId, dropFrame };
}
export interface SetSequenceFrameRateOperation { readonly type: "setSequenceFrameRate"; readonly sequenceId: string; readonly frameRate: RationalTime; }
export function setSequenceFrameRate(sequenceId: string, frameRate: RationalTime): SetSequenceFrameRateOperation {
  if (!(frameRate.value > 0 && frameRate.timescale > 0)) throw new RangeError("frameRate must be positive");
  return { type: "setSequenceFrameRate", sequenceId, frameRate };
}
