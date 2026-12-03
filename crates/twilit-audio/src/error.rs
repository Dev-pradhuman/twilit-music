//! Typed audio engine errors and IPC error conversions.

use thiserror::Error;
use twilit_core::{AppError, CoreError};

/// Structured error type for decoding, resampling, DSP, ring buffer, and device output.
#[derive(Debug, Error)]
pub enum AudioError {
    /// Stream source variant is not supported by the current audio engine milestone.
    #[error("unsupported audio source: {0}")]
    UnsupportedSource(String),

    /// Demuxing or audio decoding error.
    #[error("audio decode error: {0}")]
    Decode(String),

    /// Seeking failure or unsupported container seek operation.
    #[error("audio seek error: {0}")]
    Seek(String),

    /// Resampler initialization or processing failure.
    #[error("resampler error: {0}")]
    Resample(String),

    /// Audio hardware output device or stream failure.
    #[error("audio output device error: {0}")]
    Device(String),

    /// Invalid argument or command parameter supplied by caller.
    #[error("invalid audio input: {0}")]
    InvalidInput(String),

    /// Audio worker command channel is closed (engine already shut down).
    #[error("audio engine worker channel is closed")]
    ChannelClosed,

    /// Underlying filesystem or stream I/O error.
    #[error("audio i/o error: {0}")]
    Io(#[from] std::io::Error),

    /// Propagated core domain error.
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl From<&AudioError> for AppError {
    fn from(err: &AudioError) -> Self {
        match err {
            AudioError::Core(core_err) => AppError::from(core_err),
            AudioError::UnsupportedSource(_) => {
                AppError::new("AUDIO_UNSUPPORTED_SOURCE", err.to_string(), true)
            }
            AudioError::Decode(_) => AppError::new("AUDIO_DECODE_ERROR", err.to_string(), true),
            AudioError::Seek(_) => AppError::new("AUDIO_SEEK_ERROR", err.to_string(), true),
            AudioError::Resample(_) => AppError::new("AUDIO_RESAMPLE_ERROR", err.to_string(), true),
            AudioError::Device(_) => AppError::new("AUDIO_DEVICE_ERROR", err.to_string(), true),
            AudioError::InvalidInput(_) => AppError::new("INVALID_INPUT", err.to_string(), true),
            AudioError::ChannelClosed => {
                AppError::new("AUDIO_ENGINE_STOPPED", err.to_string(), false)
            }
            AudioError::Io(_) => AppError::new("IO_ERROR", err.to_string(), true),
        }
    }
}

impl From<AudioError> for AppError {
    fn from(err: AudioError) -> Self {
        Self::from(&err)
    }
}
