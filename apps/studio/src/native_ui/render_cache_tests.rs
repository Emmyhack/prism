use super::*;
use prism_timeline::RationalTime;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn folder(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let folder =
        std::env::temp_dir().join(format!("prism-render-cache-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

fn request(path: PathBuf, time: RationalTime) -> PreviewRequest {
    PreviewRequest {
        generation: 1,
        path,
        time,
        timeline_time: time,
        cache_root: None,
        playback: true,
        frame_rate: RationalTime::from_integer(30),
        transform: None,
        effects: String::new(),
        motion: None,
        sampling: None,
        titles: Vec::new(),
        canvas: Some(prism_project::SequenceCanvas {
            width: 1920,
            height: 1080,
        }),
        resolution: super::super::playback_resolution::PlaybackResolution::Half,
        blend: None,
        layers: Vec::new(),
        matte: false,
        gpu: None,
        cancelled: Arc::new(AtomicBool::new(false)),
    }
}

#[test]
fn a_frame_is_named_by_what_it_shows() -> TestResult {
    let folder = folder("identity")?;
    let media = folder.join("shot.mov");
    std::fs::write(&media, b"first take")?;
    let second = RationalTime::from_integer(1);
    let base = request(media.clone(), second);
    let key = frame_identity_by(&base, "build").ok_or("the media is readable")?;

    // Delivering it differently is the same frame.
    let mut same = request(media.clone(), second);
    same.generation = 9;
    same.playback = false;
    same.cancelled = Arc::new(AtomicBool::new(true));
    same.cache_root = Some(folder.clone());
    assert_eq!(frame_identity_by(&same, "build"), Some(key));

    // Anything in the picture is a different frame.
    let mut changes: Vec<PreviewRequest> = Vec::new();
    changes.push(request(media.clone(), RationalTime::from_integer(2)));
    let mut effects = request(media.clone(), second);
    effects.effects = ",hue=s=0".to_owned();
    changes.push(effects);
    let mut moved = request(media.clone(), second);
    moved.transform = Some(prism_project::ClipTransform {
        scale_x: 0.5,
        ..prism_project::ClipTransform::default()
    });
    changes.push(moved);
    let mut smaller = request(media.clone(), second);
    smaller.resolution = super::super::playback_resolution::PlaybackResolution::Quarter;
    changes.push(smaller);
    for changed in &changes {
        assert_ne!(
            frame_identity_by(changed, "build"),
            Some(key),
            "{changed:?}"
        );
    }
    // So is a new build, and a replaced media file.
    assert_ne!(frame_identity_by(&base, "newer build"), Some(key));
    std::fs::write(&media, b"second take, longer")?;
    assert_ne!(frame_identity_by(&base, "build"), Some(key));
    // Offline media is never cached.
    std::fs::remove_file(&media)?;
    assert_eq!(frame_identity_by(&base, "build"), None);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn frames_come_back_exactly_and_the_cache_keeps_its_limit() -> TestResult {
    let folder = folder("store")?;
    let media = folder.join("shot.mov");
    std::fs::write(&media, b"take")?;
    let frame = DecodedVideoFrame {
        width: 64,
        height: 36,
        rgba: (0..64 * 36 * 4_usize)
            .map(|index| u8::try_from(index % 251).unwrap_or(0))
            .collect(),
    };
    let cache = RenderCache::new(&folder, DEFAULT_LIMIT_BYTES);
    assert_eq!(cache.folder(), folder.join(FOLDER));
    assert_eq!(cache.size(), (0, 0));
    let key = frame_identity_by(&request(media.clone(), RationalTime::ZERO), "build")
        .ok_or("the media is readable")?;
    assert!(cache.get(key).is_none());
    cache.put(key, &frame)?;
    // Keeping it again leaves it alone.
    cache.put(key, &frame)?;
    assert_eq!(cache.get(key), Some(frame.clone()));
    let (count, bytes) = cache.size();
    assert_eq!(count, 1);
    assert!(bytes > 0);

    // A cache held to one frame's size drops the older frames.
    let small = RenderCache::new(&folder, bytes);
    for second in 1..4 {
        let key = frame_identity_by(
            &request(media.clone(), RationalTime::from_integer(second)),
            "build",
        )
        .ok_or("the media is readable")?;
        small.put(key, &frame)?;
    }
    assert!(small.trim() > 0);
    assert!(small.size().1 <= bytes);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
#[ignore = "decodes the media fixture with FFmpeg"]
fn a_kept_frame_plays_from_the_cache_without_decoding() -> TestResult {
    use super::super::preview::PreviewWorker;
    let folder = folder("worker")?;
    let media = folder.join("take.mp4");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4"),
        &media,
    )?;
    let canvas = prism_project::SequenceCanvas {
        width: 320,
        height: 180,
    };
    let play = |worker: &PreviewWorker| -> Result<DecodedVideoFrame, Box<dyn std::error::Error>> {
        worker.request_playback(
            media.clone(),
            RationalTime::new(1, 2)?,
            RationalTime::new(30_000, 1001)?,
            prism_project::ClipTransform::default(),
            RationalTime::new(1, 2)?,
            Vec::new(),
            canvas,
        );
        let started = std::time::Instant::now();
        loop {
            if let Some(reply) = worker.poll_decoded() {
                return Ok(reply?.0);
            }
            if started.elapsed() > std::time::Duration::from_secs(10) {
                return Err("no frame within ten seconds".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let cache = RenderCache::new(&folder, DEFAULT_LIMIT_BYTES);
    let drawing = PreviewWorker::new();
    drawing.set_render_cache(Some(cache.clone()));
    drawing.set_keep_frames(true);
    let drawn = play(&drawing)?;
    assert_eq!(cache.size().0, 1, "the frame is kept");

    // The media no longer decodes, though it looks the same on disk: the
    // frame can only come from the cache.
    let modified = std::fs::metadata(&media)?.modified()?;
    let length = std::fs::metadata(&media)?.len();
    std::fs::write(&media, vec![0_u8; usize::try_from(length)?])?;
    std::fs::File::options()
        .write(true)
        .open(&media)?
        .set_modified(modified)?;
    let playing = PreviewWorker::new();
    playing.set_render_cache(Some(cache));
    assert_eq!(play(&playing)?, drawn);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
