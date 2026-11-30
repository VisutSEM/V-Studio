//! Voice engines and VoxCPM2 local pipeline.

pub mod audio;
pub mod chunker;
pub mod khmer_prosody;
pub mod profiles;
pub mod voices;
pub mod voxcpm;
pub mod voxcpm_server;
pub mod wav;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Km,
    En,
}

impl Language {
    pub fn from_str_loose(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "en" | "english" => Self::En,
            _ => Self::Km,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Mp3,
    Wav,
}

impl AudioFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
        }
    }
}

/// One spoken word/piece with its time span in the audio.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordTiming {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone)]
pub struct TtsRequest {
    pub text: String,
    pub voice: String,
    pub rate: i32,
    pub pitch: i32,
}

pub struct TtsOutput {
    pub audio: Vec<u8>,
    pub format: AudioFormat,
    pub words: Vec<WordTiming>,
}

#[derive(Clone, Default)]
pub struct RetryHooks {
    pub cancel: CancellationToken,
}

pub type TtsFuture<'a> = Pin<Box<dyn Future<Output = Result<TtsOutput, TtsError>> + Send + 'a>>;

pub trait TtsEngine: Send + Sync {
    fn synthesize<'a>(&'a self, request: &'a TtsRequest, hooks: &'a RetryHooks) -> TtsFuture<'a>;
}

#[derive(Debug, thiserror::Error)]
pub enum TtsError {
    #[error("Cancelled")]
    Cancelled,
    #[error("The voice engine returned unusable audio: {0}")]
    BadAudio(String),
    #[error("Local voice engine missing / crashed / model not installed: {0}")]
    LocalUnavailable(String),
    #[error("{0}")]
    Local(String),
}
