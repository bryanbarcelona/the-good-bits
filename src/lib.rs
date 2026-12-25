//! Montage maker. Every call into FFmpeg goes through [`ffmpeg::Tools`].

pub mod analyze;
pub mod ffmpeg;
pub mod library;
pub mod media;
pub mod music;
pub mod places;
pub mod plan;
pub mod render;
pub mod stock;
pub mod themes;

pub const VERSION: &str = env!("GOODBITS_VERSION");
