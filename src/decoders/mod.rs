use crate::decoders::markers::*;
use crate::error::Error;

pub mod markers;
pub mod wav;

pub struct AudioRes {
    pub sample_rate: u32,
    pub channels: u16,
    pub data: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum AudioFormats {
    Wav,

    Unsupported,
}

pub fn get_audio_format(data: &[u8]) -> AudioFormats {
    if data.starts_with(RIFF_MARKER) && data.get(8..12) == Some(RIFF_WAV_FORM) {
        AudioFormats::Wav
    } else {
        AudioFormats::Unsupported
    }
}

pub fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or(Error::UnexpectedEof(2, bytes.len()))?;

    Ok(u16::from_le_bytes(slice.try_into().unwrap()))
}

pub fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or(Error::UnexpectedEof(4, bytes.len()))?;

    Ok(u32::from_le_bytes(slice.try_into().unwrap()))
}
