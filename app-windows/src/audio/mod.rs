use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use navi_core::cache::ProgressiveFileReader;
use navi_core::dsp::{EqualizerEngine, SharedEqualizerHandle};
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use tokio::sync::mpsc;

pub enum AudioSourceSpec {
    LocalFile { path: PathBuf, hint_ext: Option<String> },
    Progressive { reader: ProgressiveFileReader, hint_ext: Option<String> },
}

struct ProgressiveMediaSource {
    inner: ProgressiveFileReader,
}

impl Read for ProgressiveMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Seek for ProgressiveMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

impl MediaSource for ProgressiveMediaSource {
    fn is_seekable(&self) -> bool {
        self.inner.is_completed()
    }
    fn byte_len(&self) -> Option<u64> {
        self.inner.byte_len()
    }
}

#[derive(Clone, Debug)]
pub enum PlayerEngineEvent {
    /// Current track naturally finished (or crossfaded into the preloaded next track).
    TrackFinished { transitioned_to_preloaded: bool },
    DecodeError(String),
}

enum DecoderCommand {
    LoadPrimary {
        source: AudioSourceSpec,
        autoplay: bool,
    },
    PreloadNext {
        source: Option<AudioSourceSpec>,
    },
    SeekSeconds(f64),
    Stop,
}

struct SharedPcmQueues {
    primary: VecDeque<f32>,
    primary_eof: bool,
    primary_total_frames: u64,
    primary_played_frames: u64,
    next: VecDeque<f32>,
    next_ready: bool,
    next_eof: bool,
    next_total_frames: u64,
    gapless_swapped: bool,
}

impl Default for SharedPcmQueues {
    fn default() -> Self {
        Self {
            primary: VecDeque::with_capacity(96_000 * 2),
            primary_eof: false,
            primary_total_frames: 0,
            primary_played_frames: 0,
            next: VecDeque::with_capacity(96_000 * 2),
            next_ready: false,
            next_eof: false,
            next_total_frames: 0,
            gapless_swapped: false,
        }
    }
}

/// Converts a linear UI slider position `[0.0, 1.0]` into a perceptual (logarithmic-like)
/// amplitude gain using a cubic-ish dB taper (`v^2.6`), matching studio/streaming players.
#[inline]
pub fn perceptual_volume_gain(linear_0_to_1: f32) -> f32 {
    let v = linear_0_to_1.clamp(0.0, 1.0);
    if v <= 0.001 {
        0.0
    } else {
        v.powf(2.6)
    }
}

/// Low-CPU, event-driven Windows native audio engine built on `symphonia` + `cpal` + `navi-core` 10-band EQ.
/// Supports gapless transitions, configurable crossfade (0..12s), and real-time biquad EQ.
pub struct WindowsAudioEngine {
    cmd_tx: Mutex<std::sync::mpsc::Sender<DecoderCommand>>,
    cmd_wake: Arc<(Mutex<bool>, Condvar)>,
    playing: Arc<AtomicBool>,
    volume_milli: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    crossfade_secs: Arc<AtomicU32>,
    pos_ms: Arc<AtomicU64>,
    dur_ms: Arc<AtomicU64>,
}

impl WindowsAudioEngine {
    pub fn new(
        eq_handle: SharedEqualizerHandle,
        event_tx: mpsc::UnboundedSender<PlayerEngineEvent>,
    ) -> Self {
        let playing = Arc::new(AtomicBool::new(false));
        let volume_milli = Arc::new(AtomicU32::new(650)); // 65% perceptual default volume
        let muted = Arc::new(AtomicBool::new(false));
        let crossfade_secs = Arc::new(AtomicU32::new(0));
        let pos_ms = Arc::new(AtomicU64::new(0));
        let dur_ms = Arc::new(AtomicU64::new(0));

        let queues = Arc::new(Mutex::new(SharedPcmQueues::default()));
        let buffer_space_cvar = Arc::new(Condvar::new());
        let cmd_wake = Arc::new((Mutex::new(false), Condvar::new()));
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<DecoderCommand>();

        // Spawn dedicated audio + decoder owner thread (`cpal::Stream` lives safely inside this thread!)
        let q_dec = queues.clone();
        let space_dec = buffer_space_cvar.clone();
        let wake_dec = cmd_wake.clone();
        let play_dec = playing.clone();
        let vol_dec = volume_milli.clone();
        let mute_dec = muted.clone();
        let xfade_dec = crossfade_secs.clone();
        let pos_dec = pos_ms.clone();
        let dur_dec = dur_ms.clone();
        let ev_dec = event_tx;

        std::thread::Builder::new()
            .name("musicflow-decoder".into())
            .spawn(move || {
                let host = cpal::default_host();
                let device_opt = host.default_output_device();
                let mut out_sample_rate = 48_000u32;
                let mut out_channels = 2usize;
                let mut _cpal_stream = None;

                if let Some(device) = device_opt {
                    if let Ok(supported) = device.default_output_config() {
                        out_sample_rate = supported.sample_rate().0;
                        out_channels = (supported.channels() as usize).max(1);
                        let config: cpal::StreamConfig = supported.clone().into();

                        let q_cb = q_dec.clone();
                        let space_cb = space_dec.clone();
                        let play_cb = play_dec.clone();
                        let vol_cb = vol_dec.clone();
                        let mute_cb = mute_dec.clone();
                        let xfade_cb = xfade_dec.clone();
                        let pos_cb = pos_dec.clone();
                        let dur_cb = dur_dec.clone();
                        let ev_cb = ev_dec.clone();
                        let mut eq_engine = EqualizerEngine::new(eq_handle, out_sample_rate);

                        let stream_res = match supported.sample_format() {
                            cpal::SampleFormat::F32 => device.build_output_stream(
                                &config,
                                move |data: &mut [f32], _| {
                                    render_audio_f32(
                                        data,
                                        out_channels,
                                        out_sample_rate,
                                        &q_cb,
                                        &space_cb,
                                        &play_cb,
                                        &vol_cb,
                                        &mute_cb,
                                        &xfade_cb,
                                        &pos_cb,
                                        &dur_cb,
                                        &ev_cb,
                                        &mut eq_engine,
                                    );
                                },
                                |err| log::warn!("CPAL stream error: {err}"),
                                None,
                            ),
                            cpal::SampleFormat::I16 => {
                                let mut scratch = Vec::<f32>::new();
                                device.build_output_stream(
                                    &config,
                                    move |data: &mut [i16], _| {
                                        if scratch.len() != data.len() {
                                            scratch.resize(data.len(), 0.0);
                                        }
                                        render_audio_f32(
                                            &mut scratch,
                                            out_channels,
                                            out_sample_rate,
                                            &q_cb,
                                            &space_cb,
                                            &play_cb,
                                            &vol_cb,
                                            &mute_cb,
                                            &xfade_cb,
                                            &pos_cb,
                                            &dur_cb,
                                            &ev_cb,
                                            &mut eq_engine,
                                        );
                                        for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                                            *dst = (src.clamp(-1.0, 1.0) * 32767.0) as i16;
                                        }
                                    },
                                    |err| log::warn!("CPAL stream error: {err}"),
                                    None,
                                )
                            }
                            _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
                        };

                        if let Ok(s) = stream_res {
                            let _ = s.play();
                            _cpal_stream = Some(s);
                        }
                    }
                }

                decoder_worker_loop(
                    cmd_rx,
                    wake_dec,
                    q_dec,
                    space_dec,
                    play_dec,
                    pos_dec,
                    dur_dec,
                    ev_dec,
                    out_sample_rate,
                    out_channels,
                );
            })
            .ok();

        Self {
            cmd_tx: Mutex::new(cmd_tx),
            cmd_wake,
            playing,
            volume_milli,
            muted,
            crossfade_secs,
            pos_ms,
            dur_ms,
        }
    }

    #[cfg(test)]
    pub fn new_headless() -> Self {
        let (cmd_tx, _cmd_rx) = std::sync::mpsc::channel::<DecoderCommand>();
        Self {
            cmd_tx: Mutex::new(cmd_tx),
            cmd_wake: Arc::new((Mutex::new(false), Condvar::new())),
            playing: Arc::new(AtomicBool::new(false)),
            volume_milli: Arc::new(AtomicU32::new(800)),
            muted: Arc::new(AtomicBool::new(false)),
            crossfade_secs: Arc::new(AtomicU32::new(0)),
            pos_ms: Arc::new(AtomicU64::new(0)),
            dur_ms: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn load_and_play(&self, source: AudioSourceSpec) {
        let _ = self.cmd_tx.lock().send(DecoderCommand::LoadPrimary {
            source,
            autoplay: true,
        });
        self.signal_decoder();
    }

    pub fn preload_next_gapless(&self, source: Option<AudioSourceSpec>) {
        let _ = self.cmd_tx.lock().send(DecoderCommand::PreloadNext { source });
        self.signal_decoder();
    }

    pub fn set_playing(&self, play: bool) {
        self.playing.store(play, Ordering::SeqCst);
        self.signal_decoder();
    }

    pub fn toggle_play_pause(&self) -> bool {
        let next = !self.playing.load(Ordering::SeqCst);
        self.set_playing(next);
        next
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    pub fn seek_seconds(&self, secs: f64) {
        let _ = self.cmd_tx.lock().send(DecoderCommand::SeekSeconds(secs.max(0.0)));
        self.signal_decoder();
    }

    pub fn stop(&self) {
        self.playing.store(false, Ordering::SeqCst);
        let _ = self.cmd_tx.lock().send(DecoderCommand::Stop);
        self.signal_decoder();
    }

    pub fn set_volume(&self, volume_0_to_1: f32) {
        let v = (volume_0_to_1.clamp(0.0, 1.0) * 1000.0).round() as u32;
        self.volume_milli.store(v, Ordering::Relaxed);
    }

    pub fn set_muted(&self, mute: bool) {
        self.muted.store(mute, Ordering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn set_crossfade_secs(&self, secs: u32) {
        self.crossfade_secs.store(secs.min(12), Ordering::Relaxed);
    }

    pub fn position_ms(&self) -> u64 {
        self.pos_ms.load(Ordering::Relaxed)
    }

    pub fn duration_ms(&self) -> u64 {
        self.dur_ms.load(Ordering::Relaxed)
    }

    fn signal_decoder(&self) {
        let (lock, cvar) = &*self.cmd_wake;
        *lock.lock() = true;
        cvar.notify_all();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_audio_f32(
    out: &mut [f32],
    channels: usize,
    sample_rate: u32,
    queues: &Mutex<SharedPcmQueues>,
    space_cvar: &Condvar,
    playing: &AtomicBool,
    volume_milli: &AtomicU32,
    muted: &AtomicBool,
    crossfade_secs: &AtomicU32,
    pos_ms: &AtomicU64,
    dur_ms: &AtomicU64,
    event_tx: &mpsc::UnboundedSender<PlayerEngineEvent>,
    eq_engine: &mut EqualizerEngine,
) {
    if !playing.load(Ordering::Relaxed) {
        out.fill(0.0);
        return;
    }

    let mut finished_event: Option<bool> = None;
    let xfade_s = crossfade_secs.load(Ordering::Relaxed);
    let xfade_samples = (xfade_s as usize) * (sample_rate as usize) * channels;

    {
        let mut q = queues.lock();
        for sample in out.iter_mut() {
            if let Some(p_val) = q.primary.pop_front() {
                // Optional crossfade mix when primary queue is in its tail and `next` is preloaded
                let mixed = if xfade_samples > 0
                    && q.primary_eof
                    && q.next_ready
                    && q.primary.len() < xfade_samples
                {
                    let ratio_remaining = (q.primary.len() as f32) / (xfade_samples as f32);
                    let next_val = q.next.pop_front().unwrap_or(0.0);
                    p_val * ratio_remaining + next_val * (1.0 - ratio_remaining)
                } else {
                    p_val
                };
                *sample = mixed;
            } else if q.primary_eof {
                // Gapless / post-crossfade instant handoff to preloaded `next` deck!
                if q.next_ready && (!q.next.is_empty() || !q.next_eof) {
                    let q_mut: &mut SharedPcmQueues = &mut *q;
                    std::mem::swap(&mut q_mut.primary, &mut q_mut.next);
                    q.primary_eof = q.next_eof;
                    q.primary_total_frames = q.next_total_frames;
                    q.primary_played_frames = 0;
                    q.next.clear();
                    q.next_ready = false;
                    q.next_eof = false;
                    q.next_total_frames = 0;
                    q.gapless_swapped = true;
                    dur_ms.store(
                        (q.primary_total_frames * 1000) / (sample_rate.max(1) as u64),
                        Ordering::Relaxed,
                    );
                    finished_event = Some(true);
                    *sample = q.primary.pop_front().unwrap_or(0.0);
                } else {
                    playing.store(false, Ordering::Relaxed);
                    finished_event = Some(false);
                    *sample = 0.0;
                }
            } else {
                // Underrun while waiting for network stream
                *sample = 0.0;
            }
        }

        let frames_rendered = (out.len() / channels.max(1)) as u64;
        q.primary_played_frames = q.primary_played_frames.saturating_add(frames_rendered);
        let cur_ms = (q.primary_played_frames * 1000) / (sample_rate.max(1) as u64);
        pos_ms.store(cur_ms, Ordering::Relaxed);
    }

    space_cvar.notify_one();

    // Apply 10-band biquad Equalizer from `navi-core` in real time
    eq_engine.process_interleaved_f32(out, channels);

    // Apply perceptual volume taper / mute
    let gain = if muted.load(Ordering::Relaxed) {
        0.0
    } else {
        perceptual_volume_gain((volume_milli.load(Ordering::Relaxed) as f32) / 1000.0)
    };
    if (gain - 1.0).abs() > 1e-4 {
        for s in out.iter_mut() {
            *s *= gain;
        }
    }

    if let Some(transitioned) = finished_event {
        let _ = event_tx.send(PlayerEngineEvent::TrackFinished {
            transitioned_to_preloaded: transitioned,
        });
    }
}

struct ActiveDecoder {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    src_rate: u32,
    src_channels: usize,
    total_out_frames: u64,
}

impl ActiveDecoder {
    fn open(spec: AudioSourceSpec, out_rate: u32) -> Result<Self, String> {
        let mut hint = Hint::new();
        let mss = match spec {
            AudioSourceSpec::LocalFile { path, hint_ext } => {
                if let Some(ext) = hint_ext.as_deref().or_else(|| path.extension().and_then(|s| s.to_str())) {
                    hint.with_extension(ext);
                }
                let file = File::open(&path).map_err(|e| e.to_string())?;
                MediaSourceStream::new(Box::new(file), Default::default())
            }
            AudioSourceSpec::Progressive { reader, hint_ext } => {
                if let Some(ext) = hint_ext.as_deref() {
                    hint.with_extension(ext);
                }
                MediaSourceStream::new(
                    Box::new(ProgressiveMediaSource { inner: reader }),
                    Default::default(),
                )
            }
        };

        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions {
                    enable_gapless: true,
                    ..Default::default()
                },
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("Unsupported audio format: {e}"))?;

        let format = probed.format;
        let track = format
            .default_track()
            .ok_or_else(|| "No audio track found".to_string())?;
        let track_id = track.id;
        let src_rate = track.codec_params.sample_rate.unwrap_or(out_rate).max(8_000);
        let src_channels = track
            .codec_params
            .channels
            .map(|c| c.count())
            .unwrap_or(2)
            .max(1);
        let total_src_frames = track.codec_params.n_frames.unwrap_or(0);
        let total_out_frames =
            ((total_src_frames as u128 * out_rate as u128) / (src_rate as u128)) as u64;

        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| format!("Audio codec error: {e}"))?;

        Ok(Self {
            format,
            decoder,
            track_id,
            src_rate,
            src_channels,
            total_out_frames,
        })
    }

    /// Decodes one packet and adapts channel count & sample rate into `dst` interleaved buffer.
    /// Returns `Ok(false)` on EOF.
    fn decode_next_packet(
        &mut self,
        out_rate: u32,
        out_channels: usize,
        dst: &mut VecDeque<f32>,
    ) -> Result<bool, String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(ref io_err))
                    if io_err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(false);
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(e) => return Err(e.to_string()),
            };

            if packet.track_id() != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
                Ok(audio_buf) => {
                    let spec = *audio_buf.spec();
                    let frames = audio_buf.frames();
                    if frames == 0 {
                        continue;
                    }
                    self.src_rate = spec.rate.max(8_000);
                    self.src_channels = spec.channels.count().max(1);

                    let mut sample_buf = SampleBuffer::<f32>::new(frames as u64, spec);
                    sample_buf.copy_interleaved_ref(audio_buf);
                    let interleaved = sample_buf.samples();

                    convert_and_push_pcm(
                        interleaved,
                        self.src_channels,
                        self.src_rate,
                        out_channels,
                        out_rate,
                        dst,
                    );
                    return Ok(true);
                }
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

fn convert_and_push_pcm(
    src: &[f32],
    src_ch: usize,
    src_rate: u32,
    out_ch: usize,
    out_rate: u32,
    dst: &mut VecDeque<f32>,
) {
    let src_frames = src.len() / src_ch;
    if src_frames == 0 {
        return;
    }

    if src_rate == out_rate && src_ch == out_ch {
        dst.extend(src.iter().copied());
        return;
    }

    // Linear interpolation resampler + channel mapper (e.g. mono->stereo, 44.1k/96k -> 48k)
    let ratio = (src_rate as f64) / (out_rate as f64);
    let out_frames = ((src_frames as f64) / ratio).ceil() as usize;
    dst.reserve(out_frames * out_ch);

    for out_f in 0..out_frames {
        let src_pos = (out_f as f64) * ratio;
        let idx0 = (src_pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (src_pos - (idx0 as f64)) as f32;

        for ch in 0..out_ch {
            let s_ch = if src_ch == 1 { 0 } else { ch.min(src_ch - 1) };
            let s0 = src[idx0 * src_ch + s_ch];
            let s1 = src[idx1 * src_ch + s_ch];
            dst.push_back(s0 + (s1 - s0) * frac);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn decoder_worker_loop(
    cmd_rx: std::sync::mpsc::Receiver<DecoderCommand>,
    cmd_wake: Arc<(Mutex<bool>, Condvar)>,
    queues: Arc<Mutex<SharedPcmQueues>>,
    space_cvar: Arc<Condvar>,
    playing: Arc<AtomicBool>,
    pos_ms: Arc<AtomicU64>,
    dur_ms: Arc<AtomicU64>,
    event_tx: mpsc::UnboundedSender<PlayerEngineEvent>,
    out_rate: u32,
    out_channels: usize,
) {
    let max_buffered_samples = (out_rate as usize) * out_channels * 2; // 2 seconds max PCM buffer -> tiny RAM footprint!
    let mut primary_dec: Option<ActiveDecoder> = None;
    let mut next_dec: Option<ActiveDecoder> = None;

    loop {
        // CRITICAL: Always promote `next_dec -> primary_dec` BEFORE draining `cmd_rx`!
        // Otherwise, `DecoderCommand::PreloadNext` (sent by the UI right after receiving
        // `TrackFinished { transitioned_to_preloaded: true }`) would overwrite `next_dec = None`
        // before it is promoted to `primary_dec`, causing playback to cut out after the ~2s pre-decoded buffer!
        let promote_if_swapped = |primary_dec: &mut Option<ActiveDecoder>,
                                  next_dec: &mut Option<ActiveDecoder>,
                                  queues: &Mutex<SharedPcmQueues>| {
            let swapped = {
                let mut q = queues.lock();
                if q.gapless_swapped {
                    q.gapless_swapped = false;
                    true
                } else {
                    false
                }
            };
            if swapped {
                if let Some(promoted_dec) = next_dec.take() {
                    *primary_dec = Some(promoted_dec);
                }
            }
        };

        promote_if_swapped(&mut primary_dec, &mut next_dec, &queues);

        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                DecoderCommand::LoadPrimary { source, autoplay } => {
                    playing.store(false, Ordering::SeqCst);
                    match ActiveDecoder::open(source, out_rate) {
                        Ok(dec) => {
                            let total_frames = dec.total_out_frames;
                            {
                                let mut q = queues.lock();
                                q.primary.clear();
                                q.primary_eof = false;
                                q.primary_total_frames = total_frames;
                                q.primary_played_frames = 0;
                                q.gapless_swapped = false;
                            }
                            pos_ms.store(0, Ordering::Relaxed);
                            dur_ms.store(
                                (total_frames * 1000) / (out_rate.max(1) as u64),
                                Ordering::Relaxed,
                            );
                            primary_dec = Some(dec);
                            if autoplay {
                                playing.store(true, Ordering::SeqCst);
                            }
                        }
                        Err(e) => {
                            primary_dec = None;
                            let _ = event_tx.send(PlayerEngineEvent::DecodeError(e));
                        }
                    }
                }
                DecoderCommand::PreloadNext { source } => {
                    // Ensure any gapless swap that happened just before this command is promoted FIRST!
                    promote_if_swapped(&mut primary_dec, &mut next_dec, &queues);
                    next_dec = None;
                    {
                        let mut q = queues.lock();
                        q.next.clear();
                        q.next_ready = false;
                        q.next_eof = false;
                        q.next_total_frames = 0;
                    }
                    if let Some(src) = source {
                        if let Ok(dec) = ActiveDecoder::open(src, out_rate) {
                            let mut q = queues.lock();
                            q.next_total_frames = dec.total_out_frames;
                            q.next_ready = true;
                            next_dec = Some(dec);
                        }
                    }
                }
                DecoderCommand::SeekSeconds(secs) => {
                    if let Some(ref mut dec) = primary_dec {
                        let whole = secs.floor() as u64;
                        let frac = secs - (whole as f64);
                        let _ = dec.format.seek(
                            SeekMode::Coarse,
                            SeekTo::Time {
                                time: Time::new(whole, frac),
                                track_id: Some(dec.track_id),
                            },
                        );
                        dec.decoder.reset();
                        let new_frames = (secs * (out_rate as f64)).round() as u64;
                        let mut q = queues.lock();
                        q.primary.clear();
                        q.primary_eof = false;
                        q.primary_played_frames = new_frames;
                        pos_ms.store((secs * 1000.0).round() as u64, Ordering::Relaxed);
                    }
                }
                DecoderCommand::Stop => {
                    primary_dec = None;
                    next_dec = None;
                    let mut q = queues.lock();
                    *q = SharedPcmQueues::default();
                    pos_ms.store(0, Ordering::Relaxed);
                    dur_ms.store(0, Ordering::Relaxed);
                }
            }
        }

        // Also re-check gapless promotion after commands in case a swap happened concurrently
        promote_if_swapped(&mut primary_dec, &mut next_dec, &queues);

        let mut did_work = false;

        // 1. Decode primary stream up to 2s ring buffer
        if let Some(mut dec) = primary_dec.take() {
            let need_more = {
                let q = queues.lock();
                !q.primary_eof && q.primary.len() < max_buffered_samples
            };
            if need_more {
                let mut local_chunk = VecDeque::new();
                match dec.decode_next_packet(out_rate, out_channels, &mut local_chunk) {
                    Ok(true) => {
                        let mut q = queues.lock();
                        q.primary.append(&mut local_chunk);
                        primary_dec = Some(dec);
                        did_work = true;
                    }
                    Ok(false) => {
                        let mut q = queues.lock();
                        q.primary_eof = true;
                        // Check if callback already swapped `next`
                        if next_dec.is_some() {
                            primary_dec = None;
                        }
                    }
                    Err(e) => {
                        let mut q = queues.lock();
                        q.primary_eof = true;
                        let _ = event_tx.send(PlayerEngineEvent::DecodeError(e));
                    }
                }
            } else {
                primary_dec = Some(dec);
            }
        }

        // 2. When primary is near EOF, pre-decode up to 2s of `next_dec` for zero-latency gapless/crossfade!
        if let Some(mut ndec) = next_dec.take() {
            let should_predecode = {
                let q = queues.lock();
                q.next_ready && !q.next_eof && q.next.len() < max_buffered_samples
            };
            if should_predecode {
                let mut local_chunk = VecDeque::new();
                match ndec.decode_next_packet(out_rate, out_channels, &mut local_chunk) {
                    Ok(true) => {
                        let mut q = queues.lock();
                        q.next.append(&mut local_chunk);
                        next_dec = Some(ndec);
                        did_work = true;
                    }
                    Ok(false) => {
                        let mut q = queues.lock();
                        q.next_eof = true;
                    }
                    Err(_) => {
                        let mut q = queues.lock();
                        q.next_eof = true;
                    }
                }
            } else {
                next_dec = Some(ndec);
            }
        }

        if !did_work {
            // Sleep completely on Condvar with ZERO CPU wakeups until command, gapless swap, or buffer space opens!
            if (primary_dec.is_some() || next_dec.is_some()) && playing.load(Ordering::Relaxed) {
                let mut q = queues.lock();
                let waiting_for_swap_or_space =
                    !q.gapless_swapped && (primary_dec.is_none() || q.primary.len() >= max_buffered_samples);
                if waiting_for_swap_or_space && cmd_rx.try_recv().is_err() {
                    let _ = space_cvar.wait_for(&mut q, std::time::Duration::from_millis(120));
                }
            } else {
                let (lock, cvar) = &*cmd_wake;
                let mut signaled = lock.lock();
                if !*signaled {
                    cvar.wait(&mut signaled);
                }
                *signaled = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_perceptual_volume_taper_curve() {
        assert_eq!(perceptual_volume_gain(0.0), 0.0);
        assert_eq!(perceptual_volume_gain(1.0), 1.0);
        // Perceptual taper: 50% slider must be significantly quieter than 0.5 linear (~ -15.6 dB)
        let mid = perceptual_volume_gain(0.5);
        assert!(mid > 0.14 && mid < 0.20, "expected ~0.165 at 50%, got {mid}");
        // Low slider (20%) must be gentle (~ -36 dB, ~0.015), not blasting loud (0.20)
        let low = perceptual_volume_gain(0.2);
        assert!(low > 0.008 && low < 0.025, "expected gentle low gain, got {low}");
        // Monotonic
        assert!(perceptual_volume_gain(0.25) < perceptual_volume_gain(0.5));
        assert!(perceptual_volume_gain(0.5) < perceptual_volume_gain(0.75));
    }

    #[test]
    fn test_gapless_swap_sets_flag_so_next_decoder_is_promoted_before_preload_next() {
        let queues = Arc::new(Mutex::new(SharedPcmQueues::default()));
        {
            let mut q = queues.lock();
            q.primary_eof = true;
            q.next.extend([0.25f32; 64]);
            q.next_ready = true;
            q.next_eof = false;
            q.next_total_frames = 48_000 * 180;
        }
        let space_cvar = Condvar::new();
        let playing = AtomicBool::new(true);
        let vol = AtomicU32::new(1000);
        let muted = AtomicBool::new(false);
        let xfade = AtomicU32::new(0);
        let pos_ms = AtomicU64::new(0);
        let dur_ms = AtomicU64::new(0);
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let mut eq = EqualizerEngine::new(SharedEqualizerHandle::new(), 48_000);

        let mut out = vec![0.0f32; 32];
        render_audio_f32(
            &mut out,
            2,
            48_000,
            &queues,
            &space_cvar,
            &playing,
            &vol,
            &muted,
            &xfade,
            &pos_ms,
            &dur_ms,
            &ev_tx,
            &mut eq,
        );

        assert!(queues.lock().gapless_swapped, "gapless_swapped must be set on handoff");
        assert!(matches!(
            ev_rx.try_recv(),
            Ok(PlayerEngineEvent::TrackFinished {
                transitioned_to_preloaded: true
            })
        ));
        assert!(out.iter().all(|&s| (s - 0.25).abs() < 1e-4));
    }
}
