use crate::models::{EqPreset, EqSettings};
use parking_lot::Mutex;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub const EQ_BAND_COUNT: usize = 10;
pub const MAX_CHANNELS: usize = 8;

/// Standard 10-band ISO octave center frequencies (31 Hz – 16 kHz).
pub const EQ_FREQUENCIES_HZ: [f64; EQ_BAND_COUNT] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub const EQ_LABELS: [&str; EQ_BAND_COUNT] = [
    "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];

#[derive(Clone, Copy, Debug)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

impl BiquadCoeffs {
    /// Robert Bristow-Johnson Audio EQ Cookbook peaking EQ filter design.
    /// `q = 1.4142` gives ~1 octave bandwidth spacing across the 10 ISO bands.
    pub fn peaking_eq(freq_hz: f64, sample_rate: f64, gain_db: f64, q: f64) -> Self {
        let clamped_db = gain_db.clamp(-12.0, 12.0);
        if clamped_db.abs() < 1e-4 || sample_rate <= 0.0 || freq_hz >= sample_rate * 0.495 {
            return Self::default();
        }

        let a = 10.0_f64.powf(clamped_db / 40.0);
        let w0 = 2.0 * PI * freq_hz / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        let inv_a0 = 1.0 / a0;
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
        }
    }

    /// Analytic magnitude response |H(e^{jw})| in dB at `probe_freq_hz`.
    pub fn magnitude_db(&self, probe_freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * probe_freq_hz / sample_rate;
        let cos_w = w.cos();
        let cos_2w = (2.0 * w).cos();
        let sin_w = w.sin();
        let sin_2w = (2.0 * w).sin();

        let num_re = self.b0 + self.b1 * cos_w + self.b2 * cos_2w;
        let num_im = -(self.b1 * sin_w + self.b2 * sin_2w);
        let den_re = 1.0 + self.a1 * cos_w + self.a2 * cos_2w;
        let den_im = -(self.a1 * sin_w + self.a2 * sin_2w);

        let num_mag_sq = num_re * num_re + num_im * num_im;
        let den_mag_sq = (den_re * den_re + den_im * den_im).max(1e-24);
        10.0 * (num_mag_sq / den_mag_sq).log10()
    }
}

#[derive(Clone, Copy, Debug)]
struct CoeffSnapshot {
    enabled: bool,
    preamp_linear: f64,
    bands: [BiquadCoeffs; EQ_BAND_COUNT],
}

impl Default for CoeffSnapshot {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_linear: 1.0,
            bands: [BiquadCoeffs::default(); EQ_BAND_COUNT],
        }
    }
}

struct ParameterStore {
    /// Two immutable-while-active slots swapped atomically so the audio thread never locks.
    slots: [Mutex<CoeffSnapshot>; 2],
    active_idx: AtomicUsize,
    writer_lock: Mutex<EqConfigState>,
}

#[derive(Clone, Debug)]
struct EqConfigState {
    enabled: bool,
    preamp_db: f32,
    gains_db: [f32; EQ_BAND_COUNT],
    sample_rate: u32,
    active_preset_id: String,
}

impl Default for EqConfigState {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            gains_db: [0.0; EQ_BAND_COUNT],
            sample_rate: 48_000,
            active_preset_id: "flat".into(),
        }
    }
}

/// Thread-safe handle shared between UI/JNI control threads and real-time audio processors.
#[derive(Clone)]
pub struct SharedEqualizerHandle {
    store: Arc<ParameterStore>,
}

impl Default for SharedEqualizerHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedEqualizerHandle {
    pub fn new() -> Self {
        Self {
            store: Arc::new(ParameterStore {
                slots: [
                    Mutex::new(CoeffSnapshot::default()),
                    Mutex::new(CoeffSnapshot::default()),
                ],
                active_idx: AtomicUsize::new(0),
                writer_lock: Mutex::new(EqConfigState::default()),
            }),
        }
    }

    pub fn update_settings(&self, settings: &EqSettings) {
        let mut cfg = self.store.writer_lock.lock();
        cfg.enabled = settings.enabled;
        cfg.preamp_db = settings.preamp_db.clamp(-12.0, 12.0);
        cfg.active_preset_id = settings.active_preset_id.clone();
        for (i, slot) in cfg.gains_db.iter_mut().enumerate() {
            *slot = settings
                .gains_db
                .get(i)
                .copied()
                .unwrap_or(0.0)
                .clamp(-12.0, 12.0);
        }
        self.publish_locked(&cfg);
    }

    pub fn set_sample_rate(&self, sample_rate: u32) {
        let sr = sample_rate.max(8_000);
        let mut cfg = self.store.writer_lock.lock();
        if cfg.sample_rate != sr {
            cfg.sample_rate = sr;
            self.publish_locked(&cfg);
        }
    }

    pub fn current_settings(&self) -> EqSettings {
        let cfg = self.store.writer_lock.lock();
        EqSettings {
            enabled: cfg.enabled,
            preamp_db: cfg.preamp_db,
            gains_db: cfg.gains_db.to_vec(),
            active_preset_id: cfg.active_preset_id.clone(),
        }
    }

    fn publish_locked(&self, cfg: &EqConfigState) {
        let sr_f64 = cfg.sample_rate as f64;
        let mut bands = [BiquadCoeffs::default(); EQ_BAND_COUNT];
        for i in 0..EQ_BAND_COUNT {
            bands[i] = BiquadCoeffs::peaking_eq(
                EQ_FREQUENCIES_HZ[i],
                sr_f64,
                cfg.gains_db[i] as f64,
                1.41421356,
            );
        }
        let preamp_linear = 10.0_f64.powf((cfg.preamp_db as f64) / 20.0);
        let snap = CoeffSnapshot {
            enabled: cfg.enabled,
            preamp_linear,
            bands,
        };

        let cur = self.store.active_idx.load(Ordering::Acquire);
        let next = cur ^ 1;
        *self.store.slots[next].lock() = snap;
        self.store.active_idx.store(next, Ordering::Release);
    }

    #[inline]
    fn read_snapshot(&self) -> CoeffSnapshot {
        let idx = self.store.active_idx.load(Ordering::Acquire);
        // Uncontended try_lock in steady state; falls back to the other slot if writer is mid-update
        if let Some(guard) = self.store.slots[idx].try_lock() {
            *guard
        } else {
            *self.store.slots[idx ^ 1].lock()
        }
    }
}

#[derive(Clone, Copy, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

/// Per-stream DSP state owned exclusively by the real-time audio callback (zero allocations).
pub struct EqualizerEngine {
    handle: SharedEqualizerHandle,
    states: [[BiquadState; EQ_BAND_COUNT]; MAX_CHANNELS],
    last_sample_rate: u32,
}

impl EqualizerEngine {
    pub fn new(handle: SharedEqualizerHandle, sample_rate: u32) -> Self {
        handle.set_sample_rate(sample_rate);
        Self {
            handle,
            states: [[BiquadState::default(); EQ_BAND_COUNT]; MAX_CHANNELS],
            last_sample_rate: sample_rate,
        }
    }

    pub fn reset_state(&mut self) {
        self.states = [[BiquadState::default(); EQ_BAND_COUNT]; MAX_CHANNELS];
    }

    pub fn configure_stream(&mut self, sample_rate: u32) {
        if sample_rate != self.last_sample_rate && sample_rate >= 8_000 {
            self.last_sample_rate = sample_rate;
            self.handle.set_sample_rate(sample_rate);
            self.reset_state();
        }
    }

    /// Processes interleaved `f32` PCM samples in-place with zero heap allocations.
    pub fn process_interleaved_f32(&mut self, samples: &mut [f32], channels: usize) {
        let ch_count = channels.clamp(1, MAX_CHANNELS);
        let snap = self.handle.read_snapshot();
        if !snap.enabled {
            return;
        }

        for frame in samples.chunks_exact_mut(ch_count) {
            for (ch, sample_ref) in frame.iter_mut().enumerate() {
                let mut x = (*sample_ref as f64) * snap.preamp_linear;
                let ch_states = &mut self.states[ch];
                for (band_idx, c) in snap.bands.iter().enumerate() {
                    let st = &mut ch_states[band_idx];
                    // Direct Form II Transposed in f64 precision
                    let y = c.b0 * x + st.z1;
                    st.z1 = c.b1 * x - c.a1 * y + st.z2;
                    st.z2 = c.b2 * x - c.a2 * y;
                    x = y;
                }
                *sample_ref = soft_clip_f64(x) as f32;
            }
        }
    }

    /// Processes interleaved little-endian `i16` PCM samples in-place (used by Media3 AudioProcessor when output is PCM_16BIT).
    pub fn process_interleaved_i16(&mut self, samples: &mut [i16], channels: usize) {
        let ch_count = channels.clamp(1, MAX_CHANNELS);
        let snap = self.handle.read_snapshot();
        if !snap.enabled {
            return;
        }

        const INV_I16: f64 = 1.0 / 32768.0;
        for frame in samples.chunks_exact_mut(ch_count) {
            for (ch, sample_ref) in frame.iter_mut().enumerate() {
                let mut x = (*sample_ref as f64) * INV_I16 * snap.preamp_linear;
                let ch_states = &mut self.states[ch];
                for (band_idx, c) in snap.bands.iter().enumerate() {
                    let st = &mut ch_states[band_idx];
                    let y = c.b0 * x + st.z1;
                    st.z1 = c.b1 * x - c.a1 * y + st.z2;
                    st.z2 = c.b2 * x - c.a2 * y;
                    x = y;
                }
                let clipped = soft_clip_f64(x);
                *sample_ref = (clipped * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
            }
        }
    }
}

/// Transparent below ±0.95; smooth knee above ±0.95 so +12 dB EQ boosts never hard-clip harshly.
#[inline]
fn soft_clip_f64(x: f64) -> f64 {
    let abs = x.abs();
    if abs <= 0.95 {
        x
    } else {
        let excess = abs - 0.95;
        let compressed = 0.95 + 0.05 * (excess / 0.05).tanh();
        compressed.copysign(x)
    }
}

/// Built-in 10-band graphic equalizer presets required by the specification.
pub fn builtin_eq_presets() -> Vec<EqPreset> {
    vec![
        EqPreset {
            id: "flat".into(),
            name: "Flat".into(),
            preamp_db: 0.0,
            gains_db: vec![0.0; 10],
            is_builtin: true,
        },
        EqPreset {
            id: "rock".into(),
            name: "Rock".into(),
            preamp_db: -1.5,
            gains_db: vec![4.5, 3.5, 1.5, -1.5, -2.0, -0.5, 2.0, 3.5, 4.5, 4.5],
            is_builtin: true,
        },
        EqPreset {
            id: "pop".into(),
            name: "Pop".into(),
            preamp_db: -1.0,
            gains_db: vec![-1.0, 1.5, 3.5, 4.5, 3.0, 0.0, -1.0, -1.0, 1.0, 2.0],
            is_builtin: true,
        },
        EqPreset {
            id: "jazz".into(),
            name: "Jazz".into(),
            preamp_db: -1.0,
            gains_db: vec![3.5, 2.5, 1.0, 2.0, -1.5, -1.5, 0.0, 1.5, 3.0, 3.5],
            is_builtin: true,
        },
        EqPreset {
            id: "classical".into(),
            name: "Classica".into(),
            preamp_db: -1.0,
            gains_db: vec![4.0, 3.0, 2.0, 1.0, -1.0, -1.0, 0.0, 2.0, 3.0, 4.0],
            is_builtin: true,
        },
        EqPreset {
            id: "bass_boost".into(),
            name: "Bassi potenziati".into(),
            preamp_db: -2.5,
            gains_db: vec![6.5, 5.5, 4.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            is_builtin: true,
        },
        EqPreset {
            id: "vocal".into(),
            name: "Voce".into(),
            preamp_db: -1.0,
            gains_db: vec![-2.5, -2.0, -1.0, 1.5, 4.0, 4.5, 3.5, 1.5, 0.0, -1.0],
            is_builtin: true,
        },
        EqPreset {
            id: "electronic".into(),
            name: "Elettronica & Trap".into(),
            preamp_db: -2.0,
            gains_db: vec![5.5, 4.5, 1.5, 0.0, -2.0, 1.5, 1.0, 2.5, 4.5, 5.0],
            is_builtin: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_sine_gain_db(engine: &mut EqualizerEngine, freq_hz: f64, sr: u32) -> f64 {
        let total_frames = (sr as usize) / 2; // 0.5s signal
        let settle_frames = total_frames / 2;
        let amp = 0.15_f64; // Low enough to never engage the +0.95 soft-clipper even at +12 dB
        let mut buf = Vec::with_capacity(total_frames);
        for n in 0..total_frames {
            let s = amp * (2.0 * PI * freq_hz * (n as f64) / (sr as f64)).sin();
            buf.push(s as f32);
        }
        engine.reset_state();
        engine.process_interleaved_f32(&mut buf, 1);

        let mut in_sq = 0.0_f64;
        let mut out_sq = 0.0_f64;
        for (n, &y) in buf.iter().enumerate().skip(settle_frames) {
            let x = amp * (2.0 * PI * freq_hz * (n as f64) / (sr as f64)).sin();
            in_sq += x * x;
            out_sq += (y as f64) * (y as f64);
        }
        10.0 * (out_sq / in_sq).log10()
    }

    #[test]
    fn test_eq_bypass_and_flat_response() {
        let handle = SharedEqualizerHandle::new();
        let mut engine = EqualizerEngine::new(handle.clone(), 48_000);

        // Disabled -> bit-exact passthrough
        let orig = vec![0.25_f32, -0.5_f32, 0.75_f32, -0.1_f32];
        let mut out = orig.clone();
        engine.process_interleaved_f32(&mut out, 2);
        assert_eq!(orig, out);

        // Enabled Flat (0 dB across all 10 bands) -> 0 dB across audible spectrum
        handle.update_settings(&EqSettings {
            enabled: true,
            preamp_db: 0.0,
            gains_db: vec![0.0; 10],
            active_preset_id: "flat".into(),
        });

        for &f in &[31.25, 125.0, 1000.0, 8000.0, 16000.0] {
            let db = measure_sine_gain_db(&mut engine, f, 48_000);
            assert!(
                db.abs() < 0.02,
                "Expected flat 0 dB at {f} Hz, measured {db:.4} dB"
            );
        }
    }

    #[test]
    fn test_eq_single_band_boost_and_cut_frequency_response() {
        let handle = SharedEqualizerHandle::new();
        let mut engine = EqualizerEngine::new(handle.clone(), 48_000);

        // Boost 1 kHz (band index 5) by +9 dB, cut 62.5 Hz (band index 1) by -8 dB
        let mut gains = vec![0.0_f32; 10];
        gains[1] = -8.0;
        gains[5] = 9.0;

        handle.update_settings(&EqSettings {
            enabled: true,
            preamp_db: 0.0,
            gains_db: gains,
            active_preset_id: "custom".into(),
        });

        let gain_1k = measure_sine_gain_db(&mut engine, 1000.0, 48_000);
        let gain_62 = measure_sine_gain_db(&mut engine, 62.5, 48_000);
        let gain_8k = measure_sine_gain_db(&mut engine, 8000.0, 48_000);

        assert!(
            (gain_1k - 9.0).abs() < 0.25,
            "Expected ~+9 dB at 1 kHz, got {gain_1k:.2} dB"
        );
        assert!(
            (gain_62 + 8.0).abs() < 0.25,
            "Expected ~-8 dB at 62.5 Hz, got {gain_62:.2} dB"
        );
        assert!(
            gain_8k.abs() < 0.35,
            "Expected ~0 dB far away at 8 kHz, got {gain_8k:.2} dB"
        );
    }

    #[test]
    fn test_eq_preamp_and_i16_processing() {
        let handle = SharedEqualizerHandle::new();
        let mut engine = EqualizerEngine::new(handle.clone(), 44_100);

        handle.update_settings(&EqSettings {
            enabled: true,
            preamp_db: -6.0,
            gains_db: vec![0.0; 10],
            active_preset_id: "flat".into(),
        });

        let gain = measure_sine_gain_db(&mut engine, 1000.0, 44_100);
        assert!(
            (gain + 6.0).abs() < 0.1,
            "Expected -6 dB preamp attenuation, got {gain:.2} dB"
        );

        // Verify i16 stereo buffer scales by ~0.5 (-6 dB)
        let mut pcm16 = vec![10_000_i16, -10_000_i16, 8_000_i16, -8_000_i16];
        engine.process_interleaved_i16(&mut pcm16, 2);
        assert!((pcm16[0] - 5011).abs() <= 20);
        assert!((pcm16[1] + 5011).abs() <= 20);
    }
}
