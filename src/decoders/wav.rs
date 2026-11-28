use crate::{
    decoders::{AudioRes, read_u16, read_u32},
    error::Error,
};
use log::debug;

pub const PCM_GUID: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

pub const IEEE_GUID: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

pub const ALAW_GUID: [u8; 16] = [
    0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

pub const MULAW_GUID: [u8; 16] = [
    0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

fn find_chunk(bytes: &[u8], id: &[u8; 4], name: &'static str) -> Result<(usize, u32), Error> {
    let mut pos: usize = 12;

    loop {
        let header = bytes.get(pos..pos + 8).ok_or(Error::MissingChunk(name))?;

        let chunk_id = &header[0..4];
        let chunk_size = read_u32(bytes, pos + 4)?;

        if chunk_id == id {
            return Ok((pos, chunk_size));
        }

        let padded_size = chunk_size as usize + (chunk_size as usize & 1);

        pos = pos
            .checked_add(8)
            .and_then(|p| p.checked_add(padded_size))
            .ok_or(Error::ArithmeticOverflow)?;
    }
}

pub fn decode_wav(bytes: &[u8]) -> Result<AudioRes, Error> {
    let (fmt_pos, _fmt_size) = find_chunk(bytes, b"fmt ", "fmt ")?;

    let channels = read_u16(bytes, fmt_pos + 0xA)?;
    let sample_rate = read_u32(bytes, fmt_pos + 0xC)?;
    let bits_per_sample = read_u16(bytes, fmt_pos + 0x16)?;
    let block_align = read_u16(bytes, fmt_pos + 0x14)?;

    let format = read_u16(bytes, fmt_pos + 0x8)?;
    let format = match format {
        0xFFFE => decode_wfe_format(bytes, fmt_pos, channels, bits_per_sample)?,
        _ => format,
    };

    let (data_pos, sample_amount) = find_chunk(bytes, b"data", "data")?;

    if bits_per_sample == 0 || bits_per_sample % 8 != 0 {
        return Err(Error::UnsupportedBitDepth(bits_per_sample));
    }
    let sample_size_bytes = bits_per_sample / 8;

    debug!(
        "Collected data in wav decoding:
    fmt_pos: {fmt_pos}
    format: {format}
    channels: {channels}
    sample_rate: {sample_rate}
    bits_per_sample: {bits_per_sample}
    block_align: {block_align}
    data_pos: {data_pos}
    sample_amount: {sample_amount}
    sample_size_bytes: {sample_size_bytes}"
    );

    let expected_block_align = channels as u32 * bits_per_sample as u32 / 8;

    if block_align as u32 != expected_block_align {
        return Err(Error::InvalidBlockAlign(expected_block_align, block_align));
    }

    let start = data_pos.checked_add(8).ok_or(Error::ArithmeticOverflow)?;

    let end = start
        .checked_add(sample_amount as usize)
        .ok_or(Error::ArithmeticOverflow)?;

    let data = bytes
        .get(start..end)
        .ok_or(Error::UnexpectedEof(sample_amount as usize, bytes.len()))?;

    let mut samples: Vec<f32> = Vec::with_capacity(data.len() / sample_size_bytes as usize);

    for chunk in data.chunks_exact(sample_size_bytes as usize) {
        let sample = match format {
            0x1 => decode_pcm_sample(chunk, bits_per_sample),
            0x3 => decode_ieee_sample(chunk, bits_per_sample),
            0x6 => decode_alaw_sample(chunk),
            0x7 => decode_mulaw_sample(chunk),
            _ => Err(Error::UnsupportedWavFormat(format)),
        }?;

        samples.push(sample);
    }

    Ok(AudioRes {
        sample_rate,
        channels,
        data: samples,
    })
}

pub fn decode_pcm_sample(chunk: &[u8], bits: u16) -> Result<f32, Error> {
    let sample = match bits {
        8 => (chunk[0] as f32 - 128.0) / 128.0,
        16 => i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0,
        24 => {
            let value = (chunk[0] as i32) | ((chunk[1] as i32) << 8) | ((chunk[2] as i32) << 16);

            let signed = (value << 8) >> 8;

            signed as f32 / 8_388_608.0
        }
        32 => i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as f32 / 2_147_483_648.0,
        _ => return Err(Error::UnsupportedBitDepth(bits)),
    };

    Ok(sample)
}

pub fn decode_ieee_sample(chunk: &[u8], bits: u16) -> Result<f32, Error> {
    let sample = match bits {
        32 => f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
        64 => f64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]) as f32,
        _ => return Err(Error::UnsupportedBitDepth(bits)),
    };

    Ok(sample)
}

pub fn decode_alaw_sample(chunk: &[u8]) -> Result<f32, Error> {
    let a_val = chunk[0] ^ 0x55;

    let sign = a_val & 0x80;
    let exponent = (a_val & 0x70) >> 4;
    let mantissa = (a_val & 0x0F) as i32;

    let mut magnitude = mantissa << 4;
    magnitude += if exponent == 0 { 8 } else { 0x108 };

    if exponent > 1 {
        magnitude <<= exponent - 1;
    }

    let sample = if sign != 0 { magnitude } else { -magnitude };

    Ok(sample as f32 / 32768.0)
}

pub fn decode_mulaw_sample(chunk: &[u8]) -> Result<f32, Error> {
    let u_val = !chunk[0];

    let sign = u_val & 0x80;
    let exponent = (u_val & 0x70) >> 4;
    let mantissa = (u_val & 0x0F) as i32;

    let magnitude = ((mantissa << 3) + 0x84) << exponent;

    let sample = if sign != 0 {
        0x84 - magnitude
    } else {
        magnitude - 0x84
    };

    Ok(sample as f32 / 32768.0)
}

pub fn decode_wfe_format(
    bytes: &[u8],
    fmt_pos: usize,
    channels: u16,
    bits_per_sample: u16,
) -> Result<u16, Error> {
    let fmt_size = read_u32(bytes, fmt_pos + 4)?;

    if fmt_size < 40 {
        return Err(Error::InvalidFmtChunkSize(fmt_size));
    }

    let extension_size = read_u16(bytes, fmt_pos + 0x18)?;

    if extension_size < 22 {
        return Err(Error::InvalidExtensionSize(extension_size));
    }

    let valid_bits = read_u16(bytes, fmt_pos + 0x1A)?;

    let channel_mask = read_u32(bytes, fmt_pos + 0x1C)?;

    let guid = bytes
        .get(fmt_pos + 0x20..fmt_pos + 0x30)
        .ok_or(Error::UnexpectedEof(16, bytes.len()))?;

    debug!(
        "WAVE_FORMAT_EXTENSIBLE:
        valid_bits: {valid_bits}
        channel_mask: {channel_mask}"
    );

    if valid_bits == 0 || valid_bits > bits_per_sample {
        return Err(Error::InvalidValidBitsPerSample(
            valid_bits,
            bits_per_sample,
        ));
    }

    if channel_mask != 0 && channel_mask.count_ones() as u16 != channels {
        return Err(Error::InvalidChannelMask(channel_mask, channels));
    }

    let resolved = if guid == PCM_GUID {
        0x1
    } else if guid == IEEE_GUID {
        0x3
    } else if guid == ALAW_GUID {
        0x6
    } else if guid == MULAW_GUID {
        0x7
    } else {
        let mut guid_bytes = [0u8; 16];
        guid_bytes.copy_from_slice(guid);
        return Err(Error::UnsupportedSubFormat(guid_bytes));
    };

    debug!("WAVE_FORMAT_EXTENSIBLE resolved to format 0x{resolved:x}");
    Ok(resolved)
}
