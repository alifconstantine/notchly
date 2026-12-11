//! Windows 11 Global System Media Transport Controls (GSMTC) background service.
//!
//! Runs all WinRT session polling, playback commands, and album artwork decoding
//! on a dedicated MTA worker thread so the UI thread never blocks.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use image::imageops::FilterType;
use notchly_core::state::{ArtworkImage, MediaSnapshot};
use tracing::{debug, warn};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

/// Target square dimension (pixels) for decoded album artwork thumbnails (sharp retina 2x+ cover).
const ARTWORK_SIZE: u32 = 192;
/// Maximum thumbnail stream size we will read into memory (16 MiB).
const MAX_THUMBNAIL_BYTES: usize = 16 * 1024 * 1024;
/// Polling cadence while media is actively playing.
const ACTIVE_POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Polling cadence while media is paused or no session is active.
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(1500);
/// Retries for fetching late-arriving album artwork on the same track.
const MAX_ARTWORK_ATTEMPTS: u8 = 3;
/// 100-nanosecond ticks per second (WinRT `TimeSpan` / `DateTime`).
const TICKS_PER_SEC: f64 = 10_000_000.0;
/// Difference in 100ns ticks between Windows FILETIME epoch (1601-01-01) and Unix epoch (1970-01-01).
const WINDOWS_TO_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// Non-blocking playback commands sent from the UI thread to the GSMTC worker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaCommand {
    TogglePlayPause,
    Next,
    Prev,
    /// Seek to a normalized fraction (`0.0..=1.0`) of the current track duration.
    SeekFraction(f32),
    /// Seek relative to the current playback position by `delta_secs` (e.g. `-10.0` or `+10.0`).
    SeekDeltaSecs(f64),
}

enum WorkerMessage {
    Command(MediaCommand),
    Shutdown,
}

/// Asynchronous Windows 11 media transport controls service.
pub struct MediaService {
    snapshot: Arc<Mutex<MediaSnapshot>>,
    generation: Arc<AtomicU64>,
    tx: mpsc::Sender<WorkerMessage>,
    worker: Option<JoinHandle<()>>,
}

impl MediaService {
    /// Starts the background GSMTC worker thread and returns immediately.
    pub fn start() -> Self {
        let snapshot = Arc::new(Mutex::new(MediaSnapshot::default()));
        let generation = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();

        let worker_snapshot = Arc::clone(&snapshot);
        let worker_generation = Arc::clone(&generation);

        let worker = thread::Builder::new()
            .name("notchly-media".into())
            .spawn(move || {
                media_worker_loop(worker_snapshot, worker_generation, rx);
            })
            .ok();

        if worker.is_none() {
            warn!("failed to spawn notchly-media worker thread");
        }

        Self {
            snapshot,
            generation,
            tx,
            worker,
        }
    }

    /// Returns the latest `(generation, MediaSnapshot)` published by the worker thread.
    pub fn snapshot(&self) -> (u64, MediaSnapshot) {
        let guard = self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let generation = self.generation.load(Ordering::Acquire);
        (generation, guard.clone())
    }

    /// Returns the current monotonic snapshot generation without cloning the snapshot.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Sends a non-blocking playback command to the background media worker.
    pub fn send(&self, cmd: MediaCommand) {
        let _ = self.tx.send(WorkerMessage::Command(cmd));
    }
}

impl Drop for MediaService {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerMessage::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

struct RoGuard {
    initialized: bool,
}

impl RoGuard {
    fn init_mta() -> Self {
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        Self { initialized }
    }
}

impl Drop for RoGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { RoUninitialize() };
        }
    }
}

#[derive(Default)]
struct ArtworkCache {
    track_key: (String, String, String, String),
    attempts: u8,
    artwork: Option<Arc<ArtworkImage>>,
    accent_rgb: Option<[u8; 3]>,
}

/// Monotonic playback clock that keeps Now Playing position advancing smoothly even for players
/// (e.g. Spotify Desktop / browser tabs) that rarely update GSMTC `Position` or `LastUpdatedTime`.
struct TrackClock {
    track_key: (String, String, String, String),
    last_raw_pos_ticks: i64,
    last_raw_updated_ticks: i64,
    anchor_pos_secs: f64,
    anchor_instant: Instant,
    was_playing: bool,
}

impl Default for TrackClock {
    fn default() -> Self {
        Self {
            track_key: Default::default(),
            last_raw_pos_ticks: -1,
            last_raw_updated_ticks: -1,
            anchor_pos_secs: 0.0,
            anchor_instant: Instant::now(),
            was_playing: false,
        }
    }
}

impl TrackClock {
    fn reset(&mut self) {
        self.track_key = Default::default();
        self.last_raw_pos_ticks = -1;
        self.last_raw_updated_ticks = -1;
        self.anchor_pos_secs = 0.0;
        self.anchor_instant = Instant::now();
        self.was_playing = false;
    }

    #[allow(clippy::too_many_arguments)]
    fn advance(
        &mut self,
        track_key: &(String, String, String, String),
        raw_pos_ticks: i64,
        raw_updated_ticks: i64,
        gsmtc_pos_secs: f64,
        duration_secs: f64,
        playing: bool,
        playback_rate: f64,
        now: Instant,
    ) -> f64 {
        let same_track = &self.track_key == track_key;
        if !same_track {
            self.track_key = track_key.clone();
            self.last_raw_pos_ticks = raw_pos_ticks;
            self.last_raw_updated_ticks = raw_updated_ticks;
            self.anchor_pos_secs = gsmtc_pos_secs;
            self.anchor_instant = now;
            self.was_playing = playing;
            return clamp_pos(self.anchor_pos_secs, duration_secs);
        }

        let raw_changed = raw_pos_ticks != self.last_raw_pos_ticks
            || raw_updated_ticks != self.last_raw_updated_ticks;
        let local_est = if self.was_playing {
            self.anchor_pos_secs
                + now
                    .saturating_duration_since(self.anchor_instant)
                    .as_secs_f64()
                    * playback_rate
        } else {
            self.anchor_pos_secs
        };

        let pos = if playing {
            if raw_changed
                && (gsmtc_pos_secs > 0.05
                    || raw_pos_ticks > 0
                    || (gsmtc_pos_secs - local_est).abs() > 2.0)
            {
                self.anchor_pos_secs = gsmtc_pos_secs;
                self.anchor_instant = now;
                gsmtc_pos_secs
            } else if !self.was_playing {
                self.anchor_pos_secs = if gsmtc_pos_secs > 0.05 {
                    gsmtc_pos_secs
                } else {
                    local_est
                };
                self.anchor_instant = now;
                self.anchor_pos_secs
            } else if gsmtc_pos_secs > 0.05 && (gsmtc_pos_secs - local_est).abs() > 2.0 {
                self.anchor_pos_secs = gsmtc_pos_secs;
                self.anchor_instant = now;
                gsmtc_pos_secs
            } else {
                local_est
            }
        } else {
            let frozen = if raw_changed && gsmtc_pos_secs > 0.05 {
                gsmtc_pos_secs
            } else {
                local_est
            };
            self.anchor_pos_secs = frozen;
            self.anchor_instant = now;
            frozen
        };

        self.last_raw_pos_ticks = raw_pos_ticks;
        self.last_raw_updated_ticks = raw_updated_ticks;
        self.was_playing = playing;
        clamp_pos(pos, duration_secs)
    }
}

fn clamp_pos(pos: f64, duration: f64) -> f64 {
    let p = pos.max(0.0);
    if duration > 0.5 { p.min(duration) } else { p }
}

fn media_worker_loop(
    shared_snapshot: Arc<Mutex<MediaSnapshot>>,
    generation: Arc<AtomicU64>,
    rx: mpsc::Receiver<WorkerMessage>,
) {
    let _ro = RoGuard::init_mta();

    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = request_manager();
    let mut artwork_cache = ArtworkCache::default();
    let mut track_clock = TrackClock::default();
    let mut last_published = MediaSnapshot::default();

    loop {
        if manager.is_none() {
            manager = request_manager();
        }

        let next_snapshot = match &manager {
            Some(mgr) => poll_session(mgr, &mut artwork_cache, &mut track_clock),
            None => {
                reset_artwork_cache(&mut artwork_cache);
                track_clock.reset();
                MediaSnapshot::default()
            }
        };

        let is_playing = next_snapshot.active && next_snapshot.playing;

        if next_snapshot != last_published {
            let mut guard = shared_snapshot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *guard = next_snapshot.clone();
            generation.fetch_add(1, Ordering::Release);
            drop(guard);
            last_published = next_snapshot;
        }

        let wait_time = if is_playing {
            ACTIVE_POLL_INTERVAL
        } else {
            IDLE_POLL_INTERVAL
        };

        match rx.recv_timeout(wait_time) {
            Ok(WorkerMessage::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(WorkerMessage::Command(cmd)) => {
                if manager.is_none() {
                    manager = request_manager();
                }
                if let Some(mgr) = &manager {
                    execute_command(mgr, cmd);
                    // Drain any rapid queued commands so we converge quickly.
                    while let Ok(msg) = rx.try_recv() {
                        match msg {
                            WorkerMessage::Shutdown => return,
                            WorkerMessage::Command(extra) => execute_command(mgr, extra),
                        }
                    }
                }
                // Small settle pause so GSMTC reflects the new playback state immediately.
                thread::sleep(Duration::from_millis(60));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn request_manager() -> Option<GlobalSystemMediaTransportControlsSessionManager> {
    match GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.get()) {
        Ok(mgr) => Some(mgr),
        Err(err) => {
            debug!(?err, "GSMTC RequestAsync failed");
            None
        }
    }
}

fn reset_artwork_cache(cache: &mut ArtworkCache) {
    cache.track_key = Default::default();
    cache.attempts = 0;
    cache.artwork = None;
    cache.accent_rgb = None;
}

fn pick_best_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    let current = manager.GetCurrentSession().ok();
    if let Some(ref sess) = current
        && let Ok(info) = sess.GetPlaybackInfo()
        && info.PlaybackStatus().ok()
            == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
    {
        return current;
    }

    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(sess) = sessions.GetAt(i)
                && let Ok(info) = sess.GetPlaybackInfo()
                && info.PlaybackStatus().ok()
                    == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            {
                return Some(sess);
            }
        }
    }

    current
}

fn poll_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    artwork_cache: &mut ArtworkCache,
    track_clock: &mut TrackClock,
) -> MediaSnapshot {
    let Some(session) = pick_best_session(manager) else {
        reset_artwork_cache(artwork_cache);
        track_clock.reset();
        return MediaSnapshot::default();
    };

    let raw_aumid = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let app_name = clean_app_name(&raw_aumid);

    let (playing, status_active, controls_seek, playback_rate) = match session.GetPlaybackInfo() {
        Ok(info) => {
            let status = info.PlaybackStatus().ok();
            let playing =
                status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            let status_active = matches!(
                status,
                Some(
                    GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                        | GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused
                        | GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing
                        | GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened
                )
            );
            let can_seek = info
                .Controls()
                .and_then(|c| c.IsPlaybackPositionEnabled())
                .unwrap_or(false);
            let rate = info
                .PlaybackRate()
                .and_then(|r| r.Value())
                .unwrap_or(1.0)
                .clamp(0.25, 4.0);
            (playing, status_active, can_seek, rate)
        }
        Err(_) => (false, false, false, 1.0),
    };

    let props = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.get())
        .ok();

    let (title, artist, album) = match &props {
        Some(p) => (
            p.Title()
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default(),
            p.Artist()
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default(),
            p.AlbumTitle()
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default(),
        ),
        None => (String::new(), String::new(), String::new()),
    };

    let active = status_active || !title.is_empty() || !artist.is_empty();
    if !active {
        reset_artwork_cache(artwork_cache);
        track_clock.reset();
        return MediaSnapshot::default();
    }

    let track_key = (
        raw_aumid.clone(),
        title.clone(),
        artist.clone(),
        album.clone(),
    );

    let timeline = read_timeline(&session, playing, playback_rate);
    let (pos_rounded, dur_rounded, has_timeline, can_seek) = resolve_snapshot_timeline(
        timeline,
        track_clock,
        &track_key,
        playing,
        playback_rate,
        controls_seek,
        Instant::now(),
    );

    if artwork_cache.track_key != track_key {
        artwork_cache.track_key = track_key;
        artwork_cache.attempts = 0;
        artwork_cache.artwork = None;
        artwork_cache.accent_rgb = None;
    }

    if artwork_cache.artwork.is_none() && artwork_cache.attempts < MAX_ARTWORK_ATTEMPTS {
        artwork_cache.attempts = artwork_cache.attempts.saturating_add(1);
        if let Some(p) = &props
            && let Some((art, accent)) = fetch_and_decode_artwork(p)
        {
            artwork_cache.artwork = Some(art);
            artwork_cache.accent_rgb = accent;
        }
    }

    MediaSnapshot {
        active,
        playing,
        title,
        artist,
        album,
        app_name,
        position_secs: pos_rounded,
        duration_secs: dur_rounded,
        has_timeline,
        can_seek,
        artwork: artwork_cache.artwork.clone(),
        accent_rgb: artwork_cache.accent_rgb,
        audio_level: 0.0,
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct TimelineSample {
    start_ticks: i64,
    end_ticks: i64,
    raw_pos_ticks: i64,
    raw_updated_ticks: i64,
    pos_secs: f64,
    duration_secs: f64,
    has_timeline: bool,
}

fn resolve_snapshot_timeline(
    sample: TimelineSample,
    track_clock: &mut TrackClock,
    track_key: &(String, String, String, String),
    playing: bool,
    playback_rate: f64,
    controls_seek: bool,
    now: Instant,
) -> (f64, f64, bool, bool) {
    if !sample.has_timeline {
        track_clock.reset();
        return (0.0, 0.0, false, false);
    }

    let pos_secs = track_clock.advance(
        track_key,
        sample.raw_pos_ticks,
        sample.raw_updated_ticks,
        sample.pos_secs,
        sample.duration_secs,
        playing,
        playback_rate,
        now,
    );
    let pos_rounded = (pos_secs * 2.0).round() / 2.0;
    let dur_rounded = (sample.duration_secs * 2.0).round() / 2.0;
    let can_seek = controls_seek && dur_rounded > 0.5;
    (pos_rounded, dur_rounded, true, can_seek)
}

fn read_timeline(
    session: &GlobalSystemMediaTransportControlsSession,
    playing: bool,
    playback_rate: f64,
) -> TimelineSample {
    let Ok(timeline) = session.GetTimelineProperties() else {
        return TimelineSample::default();
    };
    extrapolate_timeline(&timeline, playing, playback_rate)
}

fn extrapolate_timeline(
    timeline: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionTimelineProperties,
    playing: bool,
    playback_rate: f64,
) -> TimelineSample {
    let start_ticks = timeline.StartTime().map(|t| t.Duration).unwrap_or(0);
    let end_ticks = timeline.EndTime().map(|t| t.Duration).unwrap_or(0);
    let max_seek_ticks = timeline.MaxSeekTime().map(|t| t.Duration).unwrap_or(0);
    let pos_ticks = timeline.Position().map(|t| t.Duration).unwrap_or(0);
    let last_updated_ticks = timeline
        .LastUpdatedTime()
        .map(|t| t.UniversalTime)
        .unwrap_or(0);

    compute_timeline_sample(
        start_ticks,
        end_ticks,
        max_seek_ticks,
        pos_ticks,
        last_updated_ticks,
        playing,
        playback_rate,
        current_windows_utc_ticks(),
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_timeline_sample(
    start_ticks: i64,
    end_ticks: i64,
    max_seek_ticks: i64,
    pos_ticks: i64,
    last_updated_ticks: i64,
    playing: bool,
    playback_rate: f64,
    now_ticks: Option<i64>,
) -> TimelineSample {
    let effective_end = end_ticks.max(max_seek_ticks);
    let duration_ticks = (effective_end - start_ticks).max(0);
    let duration_secs = duration_ticks as f64 / TICKS_PER_SEC;
    let has_timeline = duration_secs > 0.5 || pos_ticks > 0;

    if !has_timeline {
        return TimelineSample {
            start_ticks,
            end_ticks: effective_end,
            raw_pos_ticks: pos_ticks,
            raw_updated_ticks: last_updated_ticks,
            pos_secs: 0.0,
            duration_secs: 0.0,
            has_timeline: false,
        };
    }

    let mut pos_secs = ((pos_ticks - start_ticks).max(0)) as f64 / TICKS_PER_SEC;

    // Extrapolate live playback position using GSMTC LastUpdatedTime so the scrubber advances smoothly.
    if playing
        && last_updated_ticks > 0
        && let Some(now_ticks) = now_ticks
    {
        let elapsed_secs = (now_ticks - last_updated_ticks) as f64 / TICKS_PER_SEC;
        if (0.0..=3600.0).contains(&elapsed_secs) {
            pos_secs += elapsed_secs * playback_rate;
        }
    }

    pos_secs = clamp_pos(pos_secs, duration_secs);

    TimelineSample {
        start_ticks,
        end_ticks: effective_end,
        raw_pos_ticks: pos_ticks,
        raw_updated_ticks: last_updated_ticks,
        pos_secs,
        duration_secs,
        has_timeline: true,
    }
}

fn compute_seek_delta_ticks(
    start_ticks: i64,
    end_ticks: i64,
    current_pos_secs: f64,
    delta_secs: f64,
) -> Option<i64> {
    if !delta_secs.is_finite() || !current_pos_secs.is_finite() {
        return None;
    }
    let duration_ticks = (end_ticks - start_ticks).max(0);
    if duration_ticks <= 0 {
        return None;
    }
    let duration_secs = duration_ticks as f64 / TICKS_PER_SEC;
    let target_secs = (current_pos_secs + delta_secs).clamp(0.0, duration_secs);
    let offset_ticks = (target_secs * TICKS_PER_SEC).round() as i64;
    Some(
        start_ticks
            .saturating_add(offset_ticks)
            .clamp(start_ticks, end_ticks),
    )
}

fn current_windows_utc_ticks() -> Option<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let unix_ticks = (elapsed.as_secs() as i64).saturating_mul(10_000_000)
        + (elapsed.subsec_nanos() / 100) as i64;
    Some(unix_ticks.saturating_add(WINDOWS_TO_UNIX_EPOCH_TICKS))
}

fn fetch_and_decode_artwork(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<(Arc<ArtworkImage>, Option<[u8; 3]>)> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let raw_size = stream.Size().ok()? as usize;
    if raw_size == 0 || raw_size > MAX_THUMBNAIL_BYTES {
        return None;
    }

    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(raw_size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 {
        return None;
    }

    let mut bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut bytes).ok()?;

    let decoded = image::load_from_memory(&bytes).ok()?;
    let resized = decoded
        .resize_to_fill(ARTWORK_SIZE, ARTWORK_SIZE, FilterType::Lanczos3)
        .to_rgba8();
    let rgba = resized.into_raw();
    let accent = extract_vivid_accent(&rgba);

    Some((
        Arc::new(ArtworkImage {
            width: ARTWORK_SIZE,
            height: ARTWORK_SIZE,
            rgba,
        }),
        accent,
    ))
}

fn execute_command(manager: &GlobalSystemMediaTransportControlsSessionManager, cmd: MediaCommand) {
    let Some(session) = pick_best_session(manager) else {
        return;
    };

    let result = match cmd {
        MediaCommand::TogglePlayPause => session.TryTogglePlayPauseAsync().and_then(|op| op.get()),
        MediaCommand::Next => session.TrySkipNextAsync().and_then(|op| op.get()),
        MediaCommand::Prev => session.TrySkipPreviousAsync().and_then(|op| op.get()),
        MediaCommand::SeekFraction(fraction) => {
            let clamped = fraction.clamp(0.0, 1.0) as f64;
            let Ok(timeline) = session.GetTimelineProperties() else {
                return;
            };
            let start_ticks = timeline.StartTime().map(|t| t.Duration).unwrap_or(0);
            let end_ticks = timeline.EndTime().map(|t| t.Duration).unwrap_or(0);
            let max_seek_ticks = timeline.MaxSeekTime().map(|t| t.Duration).unwrap_or(0);
            let effective_end = end_ticks.max(max_seek_ticks);
            let duration_ticks = (effective_end - start_ticks).max(0);
            if duration_ticks <= 0 {
                return;
            }
            let target_ticks = start_ticks + (duration_ticks as f64 * clamped).round() as i64;
            session
                .TryChangePlaybackPositionAsync(target_ticks)
                .and_then(|op| op.get())
        }
        MediaCommand::SeekDeltaSecs(delta_secs) => {
            let (playing, playback_rate) = match session.GetPlaybackInfo() {
                Ok(info) => {
                    let playing = info.PlaybackStatus().ok()
                        == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
                    let rate = info
                        .PlaybackRate()
                        .and_then(|r| r.Value())
                        .unwrap_or(1.0)
                        .clamp(0.25, 4.0);
                    (playing, rate)
                }
                Err(_) => (false, 1.0),
            };
            let Ok(timeline) = session.GetTimelineProperties() else {
                return;
            };
            let sample = extrapolate_timeline(&timeline, playing, playback_rate);
            if !sample.has_timeline {
                return;
            }
            let Some(target_ticks) = compute_seek_delta_ticks(
                sample.start_ticks,
                sample.end_ticks,
                sample.pos_secs,
                delta_secs,
            ) else {
                return;
            };
            session
                .TryChangePlaybackPositionAsync(target_ticks)
                .and_then(|op| op.get())
        }
    };

    if let Err(err) = result {
        debug!(?cmd, ?err, "GSMTC media command failed");
    }
}

/// Cleans a raw Windows AUMID or executable name into a short, human-readable app label.
pub(crate) fn clean_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_ascii_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("arc.exe", "Arc"),
        ("zunemusic", "Media Player"),
        ("zunevideo", "Movies & TV"),
        ("vlc", "VLC"),
        ("foobar2000", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("tidal", "TIDAL"),
        ("deezer", "Deezer"),
        ("youtubemusic", "YouTube Music"),
        ("soundcloud", "SoundCloud"),
        ("discord", "Discord"),
        ("telegram", "Telegram"),
        ("whatsapp", "WhatsApp"),
        ("potplayer", "PotPlayer"),
        ("mpv", "mpv"),
    ];

    for (needle, label) in known {
        if lower.contains(needle) {
            return label.to_string();
        }
    }

    // Handle package AUMIDs like `Publisher.AppName_hash!EntryPoint`.
    let candidate = if let Some((pkg, entry)) = trimmed.split_once('!') {
        let entry_clean = entry.trim();
        let entry_lower = entry_clean.to_ascii_lowercase();
        if !entry_clean.is_empty()
            && entry_lower != "app"
            && entry_lower != "application"
            && !entry_clean.contains('.')
        {
            entry_clean
        } else {
            let pkg_base = pkg.split('_').next().unwrap_or(pkg);
            pkg_base.rsplit('.').next().unwrap_or(pkg_base)
        }
    } else {
        // Strip directory path and `.exe` suffix.
        let file_name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
        file_name
            .strip_suffix(".exe")
            .or_else(|| file_name.strip_suffix(".EXE"))
            .unwrap_or(file_name)
    };

    let cleaned = candidate.replace(['_', '-'], " ").trim().to_string();
    let mut chars = cleaned.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// Extracts a vivid dominant RGB accent from an RGBA8 thumbnail using hue-bucket weighting.
pub(crate) fn extract_vivid_accent(rgba: &[u8]) -> Option<[u8; 3]> {
    const HUE_BUCKETS: usize = 24;
    let mut weights = [0.0f64; HUE_BUCKETS];
    let mut sum_r = [0.0f64; HUE_BUCKETS];
    let mut sum_g = [0.0f64; HUE_BUCKETS];
    let mut sum_b = [0.0f64; HUE_BUCKETS];

    for px in rgba.as_chunks::<4>().0 {
        let a = px[3];
        if a < 128 {
            continue;
        }
        let r = px[0] as f64 / 255.0;
        let g = px[1] as f64 / 255.0;
        let b = px[2] as f64 / 255.0;

        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        // Ignore very dark, very bright near-white, or desaturated pixels.
        if max < 0.14 || delta < 0.08 {
            continue;
        }
        let sat = delta / max;
        if sat < 0.22 {
            continue;
        }

        let hue = if (max - r).abs() < f64::EPSILON {
            ((g - b) / delta).rem_euclid(6.0) / 6.0
        } else if (max - g).abs() < f64::EPSILON {
            (((b - r) / delta) + 2.0) / 6.0
        } else {
            (((r - g) / delta) + 4.0) / 6.0
        };

        let bucket = ((hue * HUE_BUCKETS as f64) as usize).min(HUE_BUCKETS - 1);
        // Favor saturated, mid-to-bright colors suitable for subtle Apple-style glass tint.
        let value_weight = 1.0 - (max - 0.68).abs().min(0.68);
        let w = (sat * sat) * (0.35 + value_weight);

        weights[bucket] += w;
        sum_r[bucket] += r * w;
        sum_g[bucket] += g * w;
        sum_b[bucket] += b * w;
    }

    let (best_idx, &best_weight) = weights
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))?;

    if best_weight < 2.0 {
        return None;
    }

    let mut r = sum_r[best_idx] / best_weight;
    let mut g = sum_g[best_idx] / best_weight;
    let mut b = sum_b[best_idx] / best_weight;

    // Gently lift overly dark accents so they stay legible on dark translucent glass.
    let peak = r.max(g).max(b);
    if peak > 0.01 && peak < 0.58 {
        let lift = 0.58 / peak;
        r = (r * lift).min(1.0);
        g = (g * lift).min(1.0);
        b = (b * lift).min(1.0);
    }

    Some([
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_common_aumids() {
        assert_eq!(clean_app_name("Spotify.exe"), "Spotify");
        assert_eq!(
            clean_app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(clean_app_name("chrome.exe"), "Chrome");
        assert_eq!(clean_app_name("msedge.exe"), "Edge");
        assert_eq!(
            clean_app_name("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            "Apple Music"
        );
        assert_eq!(
            clean_app_name(r"C:\Apps\custom_player.exe"),
            "Custom player"
        );
        assert_eq!(clean_app_name(""), "");
    }

    #[test]
    fn extracts_vivid_accent_and_ignores_grayscale() {
        // Grayscale image should yield None.
        let gray: Vec<u8> = [128u8, 128, 128, 255].repeat(64);
        assert_eq!(extract_vivid_accent(&gray), None);

        // Saturated teal block should yield a vivid teal accent.
        let teal: Vec<u8> = [20u8, 200, 180, 255].repeat(64);
        let accent = extract_vivid_accent(&teal).expect("expected vivid accent");
        assert!(accent[1] > accent[0] + 100);
        assert!(accent[2] > accent[0] + 100);
    }

    #[test]
    fn seek_delta_ticks_clamps_to_track_bounds() {
        let start = 10_000_000i64; // 1.0s offset
        let end = start + (180.0 * TICKS_PER_SEC) as i64; // 180s track

        // +10s from 30s -> 40s past start
        let forward = compute_seek_delta_ticks(start, end, 30.0, 10.0).unwrap();
        assert_eq!(forward, start + (40.0 * TICKS_PER_SEC) as i64);

        // -10s from 4s -> clamps to start
        let backward = compute_seek_delta_ticks(start, end, 4.0, -10.0).unwrap();
        assert_eq!(backward, start);

        // +10s from 175s -> clamps to end
        let over = compute_seek_delta_ticks(start, end, 175.0, 10.0).unwrap();
        assert_eq!(over, end);

        // Zero-duration or NaN delta returns None
        assert_eq!(compute_seek_delta_ticks(start, start, 0.0, 10.0), None);
        assert_eq!(compute_seek_delta_ticks(start, end, 10.0, f64::NAN), None);
    }

    #[test]
    fn track_clock_advances_when_gsmtc_position_stagnates_and_reanchors_on_seek() {
        let mut tc = TrackClock::default();
        let key = (
            "Spotify".to_string(),
            "Night Drive".to_string(),
            "Lumen Park".to_string(),
            String::new(),
        );
        let t0 = Instant::now();
        let p0 = tc.advance(&key, 0, 0, 0.0, 240.0, true, 1.0, t0);
        assert!((p0 - 0.0).abs() < 1e-4);

        let p1 = tc.advance(
            &key,
            0,
            0,
            0.0,
            240.0,
            true,
            1.0,
            t0 + Duration::from_secs(5),
        );
        assert!((p1 - 5.0).abs() < 0.05);

        let p2 = tc.advance(
            &key,
            900_000_000,
            12345,
            90.0,
            240.0,
            true,
            1.0,
            t0 + Duration::from_secs(6),
        );
        assert!((p2 - 90.0).abs() < 0.05);

        let p3 = tc.advance(
            &key,
            900_000_000,
            12345,
            90.0,
            240.0,
            false,
            1.0,
            t0 + Duration::from_secs(10),
        );
        assert!((p3 - 94.0).abs() < 0.05);
        let p4 = tc.advance(
            &key,
            900_000_000,
            12345,
            90.0,
            240.0,
            false,
            1.0,
            t0 + Duration::from_secs(20),
        );
        assert!((p4 - p3).abs() < 0.05);
    }

    #[test]
    fn zero_timeline_player_reports_no_timeline_and_never_fakes_clock() {
        let mut tc = TrackClock::default();
        let key = (
            "Orpheus.exe".to_string(),
            "Midnight Rain".to_string(),
            "Synthwave".to_string(),
            String::new(),
        );
        let t0 = Instant::now();

        // Simulate Orpheus.exe publishing all zeros and epoch 1601-01-01 (0 ticks).
        let sample0 = compute_timeline_sample(0, 0, 0, 0, 0, true, 1.0, Some(100_000_000));
        assert!(!sample0.has_timeline);
        assert_eq!(sample0.pos_secs, 0.0);
        assert_eq!(sample0.duration_secs, 0.0);

        let (pos0, dur0, has0, seek0) =
            resolve_snapshot_timeline(sample0, &mut tc, &key, true, 1.0, true, t0);
        assert_eq!((pos0, dur0, has0, seek0), (0.0, 0.0, false, false));

        // Even 2 minutes later while playing, zero-timeline players must stay at 0.0 / false.
        let sample1 = compute_timeline_sample(0, 0, 0, 0, 0, true, 1.0, Some(1_300_000_000));
        let (pos1, dur1, has1, seek1) = resolve_snapshot_timeline(
            sample1,
            &mut tc,
            &key,
            true,
            1.0,
            true,
            t0 + Duration::from_secs(120),
        );
        assert_eq!((pos1, dur1, has1, seek1), (0.0, 0.0, false, false));
    }

    #[test]
    fn normal_and_max_seek_time_players_report_timeline_and_advance() {
        let mut tc = TrackClock::default();
        let key = (
            "Spotify.exe".to_string(),
            "Night Drive".to_string(),
            "Lumen Park".to_string(),
            String::new(),
        );
        let t0 = Instant::now();

        // Player populates MaxSeekTime (180s) while EndTime is 0.
        let max_seek = (180.0 * TICKS_PER_SEC) as i64;
        let sample0 = compute_timeline_sample(0, 0, max_seek, 0, 0, true, 1.0, None);
        assert!(sample0.has_timeline);
        assert!((sample0.duration_secs - 180.0).abs() < 1e-4);
        assert_eq!(sample0.end_ticks, max_seek);

        let (pos0, dur0, has0, seek0) =
            resolve_snapshot_timeline(sample0, &mut tc, &key, true, 1.0, true, t0);
        assert_eq!(pos0, 0.0);
        assert_eq!(dur0, 180.0);
        assert!(has0);
        assert!(seek0);

        // TrackClock advances smoothly even if GSMTC raw position stays static.
        let (pos1, dur1, has1, seek1) = resolve_snapshot_timeline(
            sample0,
            &mut tc,
            &key,
            true,
            1.0,
            true,
            t0 + Duration::from_secs(12),
        );
        assert_eq!(pos1, 12.0);
        assert_eq!(dur1, 180.0);
        assert!(has1);
        assert!(seek1);

        // Player with positive Position but 0 duration (e.g., live stream) still reports has_timeline.
        let live_pos = (45.0 * TICKS_PER_SEC) as i64;
        let live_sample = compute_timeline_sample(0, 0, 0, live_pos, 0, true, 1.0, None);
        assert!(live_sample.has_timeline);
        assert!((live_sample.pos_secs - 45.0).abs() < 1e-4);
    }
}
