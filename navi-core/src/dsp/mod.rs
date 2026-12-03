pub mod equalizer;

pub use equalizer::{
    builtin_eq_presets, EqualizerEngine, SharedEqualizerHandle, EQ_BAND_COUNT, EQ_FREQUENCIES_HZ,
    EQ_LABELS,
};
