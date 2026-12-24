//! Portable Rust core for a Horizon-native port of SoundMimic.
//!
//! This crate deliberately does not pretend to be a finished `.hmod`: the
//! concrete Horizon SDK adapter, microphone backend and arbitrary-PCM output
//! backend must be implemented against the exact Horizon build being used.

pub mod adapter;
pub mod audio;
pub mod config;
pub mod engine;
pub mod voice;

pub use adapter::{ActionAttempt, ActionDecision, SoundDecision};
pub use audio::{Analysis, RecordingScore};
pub use config::{Config, StorePolicy};
pub use engine::{ActionKind, MimicCore};
pub use voice::{StoredVoice, VoiceError};
