//! Encoded media and pixel decoding stay on a bounded IO worker. The frame
//! thread only reads immutable raster thumbnails; no pixels cross Android JNI.
// Policy remains independent of Skia so arithmetic/playback can be host-tested:
// rustc --edition=2024 --test assets.rs -o /tmp/fumo-media-policy-tests
mod policy {
    pub const DECODE_BUDGET: usize = 32 * 1024 * 1024;
    pub const ENCODED_BUDGET: u64 = 64 * 1024 * 1024;
    #[derive(Clone, Debug, Hash, PartialEq, Eq)]
    pub struct CacheKey {
        pub path: String,
        pub side: u32,
    }
    impl CacheKey {
        pub fn new(path: &str, side: u32) -> Self {
            Self {
                path: path.into(),
                side: side.clamp(1, 512).div_ceil(32) * 32,
            }
        }
    }
    pub fn rgba_bytes(width: i32, height: i32) -> Option<usize> {
        if width <= 0 || height <= 0 {
            return None;
        }
        (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)
    }
    pub fn decode_budget(width: i32, height: i32, oriented: bool) -> Option<usize> {
        let bytes = rgba_bytes(width, height)?;
        // SkPixmapUtils::Orient allocates unbudgeted temporary pixels, and its
        // mutable bitmap may be copied by RasterFromBitmap. Reserve both before
        // giving the remaining budget to the codec's destination/dependencies.
        let outside = bytes.checked_mul(if oriented { 2 } else { 0 })?;
        let budget = DECODE_BUDGET.checked_sub(outside)?;
        (bytes <= budget).then_some(budget)
    }
    #[cfg(test)]
    pub fn fits_decode(width: i32, height: i32, oriented: bool) -> bool {
        decode_budget(width, height, oriented).is_some()
    }
    pub fn oriented_size(width: i32, height: i32, swap: bool) -> (i32, i32) {
        if swap {
            (height, width)
        } else {
            (width, height)
        }
    }
    pub fn fitted_size(width: i32, height: i32, side: u32) -> Option<(i32, i32)> {
        rgba_bytes(width, height)?;
        let scale = (side as f64 / width.max(height) as f64).min(1.);
        Some((
            (width as f64 * scale).round().max(1.) as i32,
            (height as f64 * scale).round().max(1.) as i32,
        ))
    }
    pub fn replace_charge(total: usize, old: usize, new: usize) -> usize {
        total.saturating_sub(old).saturating_add(new)
    }
    #[derive(Debug, PartialEq, Eq)]
    pub struct Playback {
        pub frame: usize,
        pub next: Option<usize>,
        pub animating: bool,
    }
    /// Skia repetitions exclude the first play; None means repeat forever.
    pub fn playback(durations: &[u32], repetitions: Option<usize>, elapsed: u64) -> Playback {
        let count = durations.len();
        if count <= 1 {
            return Playback {
                frame: 0,
                next: None,
                animating: false,
            };
        }
        let duration = durations
            .iter()
            .fold(0u64, |sum, d| sum.saturating_add((*d).max(20) as u64));
        let plays = repetitions.map(|r| (r as u64).saturating_add(1));
        if plays.is_some_and(|n| elapsed >= duration.saturating_mul(n)) {
            return Playback {
                frame: count - 1,
                next: None,
                animating: false,
            };
        }
        let mut time = elapsed % duration;
        let mut frame = count - 1;
        for (index, d) in durations.iter().enumerate() {
            let d = (*d).max(20) as u64;
            if time < d {
                frame = index;
                break;
            }
            time -= d;
        }
        let last_play = plays.is_some_and(|plays| elapsed / duration + 1 >= plays);
        let next = if frame + 1 < count {
            Some(frame + 1)
        } else if last_play {
            None
        } else {
            Some(0)
        };
        Playback {
            frame,
            next,
            animating: true,
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn finite_animation_stops_on_last_frame_after_initial_play_plus_repetitions() {
            let frames = [80, 120, 40];
            assert_eq!(
                playback(&frames, Some(0), 0),
                Playback {
                    frame: 0,
                    next: Some(1),
                    animating: true
                }
            );
            assert_eq!(
                playback(&frames, Some(0), 200),
                Playback {
                    frame: 2,
                    next: None,
                    animating: true
                }
            );
            assert_eq!(
                playback(&frames, Some(0), 240),
                Playback {
                    frame: 2,
                    next: None,
                    animating: false
                }
            );
            assert_eq!(playback(&frames, Some(2), 479).frame, 2);
            assert_eq!(playback(&frames, Some(2), 480).frame, 0);
            assert!(!playback(&frames, Some(2), 720).animating);
            assert_eq!(
                playback(&frames, None, 720),
                Playback {
                    frame: 0,
                    next: Some(1),
                    animating: true
                }
            );
        }
        #[test]
        fn empty_zero_duration_and_extreme_playback_metadata_are_safe() {
            assert!(!playback(&[], None, u64::MAX).animating);
            assert!(!playback(&[0], None, 0).animating);
            assert_eq!(playback(&[0, 0], None, 39).frame, 1);
            assert_eq!(
                playback(&[u32::MAX, u32::MAX], Some(usize::MAX), u64::MAX - 1).next,
                Some(1)
            );
        }
        #[test]
        fn cache_resolution_is_bounded_and_changes_with_required_thumbnail_size() {
            assert_ne!(
                CacheKey::new("same.gif", 128),
                CacheKey::new("same.gif", 256)
            );
            assert_eq!(
                CacheKey::new("same.gif", 129),
                CacheKey::new("same.gif", 160)
            );
            assert_eq!(CacheKey::new("same.gif", u32::MAX).side, 512);
            assert_eq!(CacheKey::new("same.gif", 0).side, 32);
        }
        #[test]
        fn oriented_decode_fits_budget_before_allocating_and_preserves_aspect() {
            assert!(!fits_decode(i32::MAX, i32::MAX, false));
            assert!(!fits_decode(0, 100, false));
            assert!(!fits_decode(10000, 10000, false));
            assert!(fits_decode(2048, 2048, false));
            assert!(!fits_decode(2048, 2048, true));
            assert!(fits_decode(1024, 1024, true));
            assert!(!fits_decode(3000, 2000, true));
            assert_eq!(oriented_size(320, 240, true), (240, 320));
            assert_eq!(fitted_size(240, 320, 128), Some((96, 128)));
            assert_eq!(fitted_size(7, 3, 128), Some((7, 3)));
        }
        #[test]
        fn replacing_same_frame_does_not_inflate_cache_accounting() {
            let size = rgba_bytes(128, 64).unwrap();
            assert_eq!(replace_charge(size, size, size), size);
            assert_eq!(replace_charge(size, size, 0), 0);
            assert_eq!(replace_charge(0, 0, size), size);
        }
    }
}

#[cfg(target_os = "android")]
mod decoder {
    use super::policy::*;
    use crate::android::{Command, Shared};
    use skia_safe::codec::Codec;
    use skia_safe::{
        AlphaType, Bitmap, ColorType, Data, EncodedOrigin, FilterMode, Image, ImageInfo,
        SamplingOptions, codec,
    };
    use std::{
        collections::{HashMap, HashSet, VecDeque},
        sync::{Arc, Weak, mpsc},
    };
    struct Request {
        key: CacheKey,
        frame: usize,
    }
    struct Decoded {
        key: CacheKey,
        frame: usize,
        image: Option<Image>,
        durations: Arc<Vec<u32>>,
        repetitions: Option<usize>,
    }
    struct Decoder {
        codec: Codec<'static>,
        durations: Arc<Vec<u32>>,
        repetitions: Option<usize>,
    }
    struct Asset {
        frames: HashMap<usize, Image>,
        durations: Arc<Vec<u32>>,
        repetitions: Option<usize>,
        started: u64,
        last: u64,
        current: usize,
        shown: usize,
        failed: bool,
    }
    pub(crate) struct Assets {
        send: mpsc::SyncSender<Request>,
        receive: mpsc::Receiver<Decoded>,
        pending: HashSet<(CacheKey, usize)>,
        cache: HashMap<CacheKey, Asset>,
        bytes: usize,
    }
    fn image_bytes(image: &Image) -> usize {
        rgba_bytes(image.width(), image.height()).unwrap_or(0)
    }
    impl Assets {
        pub(crate) fn new(shared: Weak<Shared>) -> Self {
            let (send, work) = mpsc::sync_channel::<Request>(16);
            let (done, receive) = mpsc::sync_channel(16);
            std::thread::Builder::new()
                .name("FumoMediaDecode".into())
                .spawn(move || {
                    let mut codecs: HashMap<String, Decoder> = HashMap::new();
                    let mut order: VecDeque<(String, u64)> = VecDeque::new();
                    let mut encoded_bytes = 0u64;
                    while let Ok(request) = work.recv() {
                        if !codecs.contains_key(&request.key.path) {
                            if let Ok(metadata) = std::fs::metadata(&request.key.path) {
                                let bytes = metadata.len();
                                if bytes <= ENCODED_BUDGET {
                                    while order.len() >= 8
                                        || encoded_bytes.saturating_add(bytes) > ENCODED_BUDGET
                                    {
                                        if let Some((path, size)) = order.pop_front() {
                                            codecs.remove(&path);
                                            encoded_bytes = encoded_bytes.saturating_sub(size);
                                        } else {
                                            break;
                                        }
                                    }
                                    // SkData maps the encoded file; do not duplicate large
                                    // encoded data into a Rust Vec plus a second SkData copy.
                                    if let Some(mut codec) = Data::from_filename(&request.key.path)
                                        .and_then(Codec::from_data)
                                    {
                                        let count = codec.get_frame_count().max(1);
                                        let repetitions = codec.get_repetition_count();
                                        let durations: Arc<Vec<u32>> = Arc::new(
                                            (0..count)
                                                .map(|i| {
                                                    codec
                                                        .get_frame_info(i)
                                                        .map_or(100, |f| f.duration.max(20) as u32)
                                                })
                                                .collect(),
                                        );
                                        encoded_bytes = encoded_bytes.saturating_add(bytes);
                                        order.push_back((request.key.path.clone(), bytes));
                                        codecs.insert(
                                            request.key.path.clone(),
                                            Decoder {
                                                codec,
                                                durations,
                                                repetitions,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                        let mut durations = Arc::new(Vec::new());
                        let mut image = None;
                        let mut repetitions = Some(0);
                        if let Some(decoder) = codecs.get_mut(&request.key.path) {
                            durations = decoder.durations.clone();
                            repetitions = decoder.repetitions;
                            let count = durations.len().max(1);
                            let codec = &mut decoder.codec;
                            let info = codec.info();
                            let scale = (request.key.side as f32
                                / info.width().max(info.height()).max(1) as f32)
                                .min(1.);
                            let dimensions = codec.get_scaled_dimensions(scale);
                            let origin = codec.origin();
                            // get_image applies EXIF itself. Its explicit destination is
                            // the oriented output, so quarter-turn origins swap axes.
                            let (width, height) = oriented_size(
                                dimensions.width,
                                dimensions.height,
                                origin.swaps_width_height(),
                            );
                            if let Some(budget) =
                                decode_budget(width, height, origin != EncodedOrigin::TopLeft)
                            {
                                let target = ImageInfo::new(
                                    (width, height),
                                    ColorType::RGBA8888,
                                    AlphaType::Premul,
                                    None,
                                );
                                let options = codec::Options {
                                    frame_index: request.frame.min(count - 1),
                                    max_decode_memory: Some(budget),
                                    ..Default::default()
                                };
                                if let Ok(decoded) = codec.get_image(Some(target), Some(&options)) {
                                    // Some codecs (notably PNG) cannot decode at a lower
                                    // resolution. The checked budget above bounds that
                                    // temporary; retain only the oriented thumbnail.
                                    if decoded.width().max(decoded.height())
                                        > request.key.side as i32
                                    {
                                        if let Some((w, h)) = fitted_size(
                                            decoded.width(),
                                            decoded.height(),
                                            request.key.side,
                                        ) {
                                            let mut bitmap = Bitmap::new();
                                            if bitmap.try_alloc_pixels_info(
                                                &ImageInfo::new(
                                                    (w, h),
                                                    ColorType::RGBA8888,
                                                    AlphaType::Premul,
                                                    None,
                                                ),
                                                None,
                                            ) {
                                                let scaled =
                                                    bitmap.peek_pixels().is_some_and(|pixmap| {
                                                        decoded.scale_pixels(
                                                            &pixmap,
                                                            SamplingOptions::from(
                                                                FilterMode::Linear,
                                                            ),
                                                            None,
                                                        )
                                                    });
                                                if scaled {
                                                    bitmap.set_immutable();
                                                    image = skia_safe::images::raster_from_bitmap(
                                                        &bitmap,
                                                    );
                                                }
                                            }
                                        }
                                    } else {
                                        image = Some(decoded);
                                    }
                                }
                            }
                        }
                        if done
                            .send(Decoded {
                                key: request.key,
                                frame: request.frame,
                                image,
                                durations,
                                repetitions,
                            })
                            .is_err()
                        {
                            break;
                        }
                        if let Some(shared) = shared.upgrade() {
                            shared.command(Command::Redraw);
                        } else {
                            break;
                        }
                    }
                })
                .expect("Media decoder thread");
            Self {
                send,
                receive,
                pending: HashSet::new(),
                cache: HashMap::new(),
                bytes: 0,
            }
        }
        pub(crate) fn poll(&mut self, now: u64) {
            while let Ok(result) = self.receive.try_recv() {
                self.pending.remove(&(result.key.clone(), result.frame));
                let asset = self.cache.entry(result.key).or_insert_with(|| Asset {
                    frames: HashMap::new(),
                    durations: Arc::new(Vec::new()),
                    repetitions: Some(0),
                    started: now,
                    last: now,
                    current: 0,
                    shown: 0,
                    failed: false,
                });
                asset.durations = result.durations;
                asset.repetitions = result.repetitions;
                if let Some(image) = result.image {
                    let size = image_bytes(&image);
                    let old = asset
                        .frames
                        .insert(result.frame, image)
                        .map_or(0, |old| image_bytes(&old));
                    self.bytes = replace_charge(self.bytes, old, size);
                    while asset.frames.len() > 3 {
                        let count = asset.durations.len().max(1);
                        let discard = asset
                            .frames
                            .keys()
                            .copied()
                            .filter(|frame| {
                                *frame != asset.current
                                    && *frame != asset.shown
                                    && *frame != result.frame
                            })
                            .max_by_key(|frame| (frame + count - asset.current % count) % count);
                        let Some(frame) = discard else {
                            break;
                        };
                        if let Some(image) = asset.frames.remove(&frame) {
                            self.bytes = self.bytes.saturating_sub(image_bytes(&image));
                        }
                    }
                } else {
                    asset.failed = true;
                }
            }
            while self.bytes > 48 * 1024 * 1024 || self.cache.len() > 40 {
                let oldest = self
                    .cache
                    .iter()
                    .min_by_key(|(_, asset)| asset.last)
                    .map(|(key, _)| key.clone());
                let Some(key) = oldest else {
                    break;
                };
                if let Some(asset) = self.cache.remove(&key) {
                    for image in asset.frames.values() {
                        self.bytes = self.bytes.saturating_sub(image_bytes(image));
                    }
                }
            }
        }
        fn request(&mut self, key: &CacheKey, frame: usize) {
            let pending = (key.clone(), frame);
            if !self.pending.contains(&pending)
                && self
                    .send
                    .try_send(Request {
                        key: key.clone(),
                        frame,
                    })
                    .is_ok()
            {
                self.pending.insert(pending);
            }
        }
        pub(crate) fn image(&mut self, path: &str, side: u32, now: u64) -> (Option<Image>, bool) {
            let key = CacheKey::new(path, side);
            let mut choice = Playback {
                frame: 0,
                next: None,
                animating: false,
            };
            let mut image = None;
            let mut failed = false;
            if let Some(asset) = self.cache.get_mut(&key) {
                asset.last = now;
                failed = asset.failed;
                choice = playback(
                    &asset.durations,
                    asset.repetitions,
                    now.saturating_sub(asset.started),
                );
                asset.current = choice.frame;
                if asset.frames.contains_key(&choice.frame) {
                    asset.shown = choice.frame;
                }
                image = asset
                    .frames
                    .get(&asset.shown)
                    .or_else(|| asset.frames.get(&0))
                    .cloned();
            }
            if !failed {
                if !self
                    .cache
                    .get(&key)
                    .is_some_and(|a| a.frames.contains_key(&choice.frame))
                {
                    self.request(&key, choice.frame);
                }
                if let Some(next) = choice.next {
                    if !self
                        .cache
                        .get(&key)
                        .is_some_and(|a| a.frames.contains_key(&next))
                    {
                        self.request(&key, next);
                    }
                }
            }
            (image, choice.animating && !failed)
        }
    }
}
#[cfg(target_os = "android")]
pub(super) use decoder::Assets;
