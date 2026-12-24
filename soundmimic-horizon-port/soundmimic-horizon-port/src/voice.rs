//! Stored voice records, including the original SoundMimic `.voice` binary format.
//!
//! The codec is compatible with the Java `DataOutputStream` layout used by
//! SoundMimic 1.0.2: big-endian integers and Java modified-UTF strings.

use std::fmt;

pub const VOICE_MAGIC: u32 = 0x534D_5631;
/// Maximum PCM payload accepted by the original stored-voice/network format.
pub const MAX_PCM_BYTES: usize = 268_696;
/// Forge capture ceiling: six seconds at the default 22,050 Hz mono PCM16 rate.
pub const MAX_CAPTURE_PCM_BYTES: usize = 264_600;
pub const MIN_SAMPLE_RATE: u32 = 8_000;
pub const MAX_SAMPLE_RATE: u32 = 48_000;
pub const MAX_ALIASES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredVoice {
    pub key: String,
    pub owner: String,
    pub aliases: Vec<String>,
    pub sample_rate: u32,
    /// Mono, signed PCM16 little-endian bytes.
    pub pcm: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError {
    BadMagic,
    Truncated,
    InvalidModifiedUtf,
    StringTooLong,
    TooManyAliases,
    InvalidSampleRate,
    InvalidPcmLength,
    TrailingData,
}

impl fmt::Display for VoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "bad voice-file magic"),
            Self::Truncated => write!(f, "truncated voice file"),
            Self::InvalidModifiedUtf => write!(f, "invalid Java modified-UTF string"),
            Self::StringTooLong => write!(f, "string exceeds Java writeUTF's 65535-byte limit"),
            Self::TooManyAliases => write!(f, "voice contains more than {MAX_ALIASES} aliases"),
            Self::InvalidSampleRate => write!(f, "sample rate must be {MIN_SAMPLE_RATE}–{MAX_SAMPLE_RATE} Hz"),
            Self::InvalidPcmLength => write!(f, "PCM must be non-empty, even-sized, and at most {MAX_PCM_BYTES} bytes"),
            Self::TrailingData => write!(f, "unexpected trailing data in voice file"),
        }
    }
}

impl std::error::Error for VoiceError {}

impl StoredVoice {
    pub fn validate(&self) -> Result<(), VoiceError> {
        if self.aliases.len() > MAX_ALIASES {
            return Err(VoiceError::TooManyAliases);
        }
        if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&self.sample_rate) {
            return Err(VoiceError::InvalidSampleRate);
        }
        if self.pcm.is_empty()
            || self.pcm.len() > MAX_PCM_BYTES
            || self.pcm.len() % 2 != 0
        {
            return Err(VoiceError::InvalidPcmLength);
        }
        Ok(())
    }

    /// Encodes the same record structure as the Forge mod's `.voice` files.
    pub fn encode_compatible(&self) -> Result<Vec<u8>, VoiceError> {
        self.validate()?;
        let mut out = Vec::with_capacity(32 + self.pcm.len());
        out.extend_from_slice(&VOICE_MAGIC.to_be_bytes());
        write_modified_utf(&mut out, &self.key)?;
        write_modified_utf(&mut out, &self.owner)?;
        out.extend_from_slice(&(self.aliases.len() as u32).to_be_bytes());
        for alias in &self.aliases {
            write_modified_utf(&mut out, alias)?;
        }
        out.extend_from_slice(&self.sample_rate.to_be_bytes());
        out.extend_from_slice(&(self.pcm.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.pcm);
        Ok(out)
    }

    /// Reads a SoundMimic 1.0.2-compatible `.voice` file.
    pub fn decode_compatible(bytes: &[u8]) -> Result<Self, VoiceError> {
        let mut cursor = Cursor::new(bytes);
        if cursor.read_u32()? != VOICE_MAGIC {
            return Err(VoiceError::BadMagic);
        }
        let key = cursor.read_modified_utf()?;
        let owner = cursor.read_modified_utf()?;
        let alias_count = cursor.read_u32()? as usize;
        if alias_count > MAX_ALIASES {
            return Err(VoiceError::TooManyAliases);
        }
        let mut aliases = Vec::with_capacity(alias_count);
        for _ in 0..alias_count {
            aliases.push(cursor.read_modified_utf()?);
        }
        let sample_rate = cursor.read_u32()?;
        let pcm_len = cursor.read_u32()? as usize;
        if pcm_len == 0 || pcm_len > MAX_PCM_BYTES || pcm_len % 2 != 0 {
            return Err(VoiceError::InvalidPcmLength);
        }
        let pcm = cursor.read_exact(pcm_len)?.to_vec();
        if !cursor.is_empty() {
            return Err(VoiceError::TrailingData);
        }
        let voice = Self {
            key,
            owner,
            aliases,
            sample_rate,
            pcm,
        };
        voice.validate()?;
        Ok(voice)
    }
}

fn write_modified_utf(out: &mut Vec<u8>, value: &str) -> Result<(), VoiceError> {
    let mut encoded = Vec::with_capacity(value.len());
    for unit in value.encode_utf16() {
        match unit {
            0x0001..=0x007F => encoded.push(unit as u8),
            0x0000..=0x07FF => {
                encoded.push((0xC0 | ((unit >> 6) & 0x1F)) as u8);
                encoded.push((0x80 | (unit & 0x3F)) as u8);
            }
            _ => {
                encoded.push((0xE0 | ((unit >> 12) & 0x0F)) as u8);
                encoded.push((0x80 | ((unit >> 6) & 0x3F)) as u8);
                encoded.push((0x80 | (unit & 0x3F)) as u8);
            }
        }
    }
    if encoded.len() > u16::MAX as usize {
        return Err(VoiceError::StringTooLong);
    }
    out.extend_from_slice(&(encoded.len() as u16).to_be_bytes());
    out.extend_from_slice(&encoded);
    Ok(())
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }

    fn read_exact(&mut self, length: usize) -> Result<&'a [u8], VoiceError> {
        let end = self.offset.checked_add(length).ok_or(VoiceError::Truncated)?;
        let result = self.bytes.get(self.offset..end).ok_or(VoiceError::Truncated)?;
        self.offset = end;
        Ok(result)
    }

    fn read_u16(&mut self) -> Result<u16, VoiceError> {
        let bytes = self.read_exact(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, VoiceError> {
        let bytes = self.read_exact(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read_modified_utf(&mut self) -> Result<String, VoiceError> {
        let length = self.read_u16()? as usize;
        let bytes = self.read_exact(length)?;
        let mut units = Vec::with_capacity(length);
        let mut index = 0;
        while index < bytes.len() {
            let first = bytes[index];
            if (0x01..=0x7F).contains(&first) {
                units.push(first as u16);
                index += 1;
            } else if first & 0xE0 == 0xC0 {
                if index + 1 >= bytes.len() || bytes[index + 1] & 0xC0 != 0x80 {
                    return Err(VoiceError::InvalidModifiedUtf);
                }
                let unit = (((first & 0x1F) as u16) << 6)
                    | ((bytes[index + 1] & 0x3F) as u16);
                // Java modified UTF only permits an encoded NUL as C0 80.
                if unit == 0 && (first != 0xC0 || bytes[index + 1] != 0x80) {
                    return Err(VoiceError::InvalidModifiedUtf);
                }
                units.push(unit);
                index += 2;
            } else if first & 0xF0 == 0xE0 {
                if index + 2 >= bytes.len()
                    || bytes[index + 1] & 0xC0 != 0x80
                    || bytes[index + 2] & 0xC0 != 0x80
                {
                    return Err(VoiceError::InvalidModifiedUtf);
                }
                let unit = (((first & 0x0F) as u16) << 12)
                    | (((bytes[index + 1] & 0x3F) as u16) << 6)
                    | ((bytes[index + 2] & 0x3F) as u16);
                units.push(unit);
                index += 3;
            } else {
                return Err(VoiceError::InvalidModifiedUtf);
            }
        }
        String::from_utf16(&units).map_err(|_| VoiceError::InvalidModifiedUtf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_round_trips_java_modified_utf_and_pcm() {
        let voice = StoredVoice {
            key: "minecraft:entity.player.hurt".into(),
            owner: "player-uuid".into(),
            aliases: vec!["hit".into(), "nul\0and-emoji-🦀".into()],
            sample_rate: 22_050,
            pcm: vec![0x00, 0x80, 0xFF, 0x7F],
        };
        let encoded = voice.encode_compatible().unwrap();
        assert_eq!(&encoded[..4], &VOICE_MAGIC.to_be_bytes());
        assert_eq!(StoredVoice::decode_compatible(&encoded).unwrap(), voice);
    }

    #[test]
    fn rejects_bad_magic_and_odd_pcm() {
        let voice = StoredVoice {
            key: "a".into(),
            owner: "b".into(),
            aliases: vec![],
            sample_rate: 22_050,
            pcm: vec![0, 1],
        };
        let mut bytes = voice.encode_compatible().unwrap();
        bytes[0] = 0;
        assert_eq!(StoredVoice::decode_compatible(&bytes), Err(VoiceError::BadMagic));
    }
}
