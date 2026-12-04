#[derive(Debug, Clone, PartialEq, Hash)]
pub enum Error {
    RootNodeRemoval,

    EventLoopRecreation,
    EventLoopExecution,
    FailedToSendProxy,

    FontRefCreation,

    NoFileSystem,
    InvalidDataSize,
    UnsupportedFileFormat,
    FailedToExpand,
    CannotGetDimensions,
    InvalidPNG,
    InvalidJPEG,

    DeviceLost,
    VertexOverflow(u64, u64, u64),
    IndexOverflow(u64, u64, u64),
    RequestingAdapter(String),
    RequestingDevice(String),
    SurfaceCreation(String),

    NoAudioTrack,
    NoAudioCodec,
    NoAudioDecoded,
    FailedAudioProbe(String),
    FailedToCreateAudioDecoder(String),
    FailedToDecodeAudio(String),
    FailedToOpenAudioDevice(String),

    CantFindAudioFormat,
    CantGetChannel,
    CantGetSampleRate,
    CantGetBitsPerSample,

    MissingChunk(&'static str),
    UnsupportedWavFormat(u16),
    UnsupportedBitDepth(u16),
    UnsupportedSubFormat([u8; 16]),
    InvalidBlockAlign(u32, u16),
    InvalidFmtChunkSize(u32),
    InvalidExtensionSize(u16),
    InvalidValidBitsPerSample(u16, u16),
    InvalidChannelMask(u32, u16),
    ArithmeticOverflow,
    UnexpectedEof(usize, usize),

    InvalidMetadataBlockType,
    NoStreamInfoMetadata,
    NotOnByteBoundry,
    InvalidBlockSize,
    InvalidFrequency,
    InvalidChannelBits,
    InvalidBitDepth,
    AlignmentDrifted,
    CrcMismatch,
    InvalidSubFrameType(u8),
    InvalidFixedPredictionOrder(u8),
    InvalidLinearPredictionOrder(u8),
    InvalidCodedResidual(String),

    FailedToInitVideoDecoder(String),
    FailedToSanitizeVideo(String),

    NotWASMCompatabile,

    IoError(std::io::ErrorKind),
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::IoError(err.kind())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::RootNodeRemoval => {
                write!(f, "Root node cannot be removed")
            }
            Error::EventLoopRecreation => {
                write!(f, "Event loop cannot be recreated")
            }
            Error::EventLoopExecution => {
                write!(f, "Event loop cannot be executed")
            }
            Error::FailedToSendProxy => {
                write!(f, "Failed to fire event loop proxy")
            }
            Error::FontRefCreation => {
                write!(f, "Font reference cannot be created")
            }
            Error::NoFileSystem => {
                write!(f, "wasm32 does not support file systems")
            }
            Error::InvalidDataSize => {
                write!(f, "Invalid data length, minimium length is 8 bytes")
            }
            Error::UnsupportedFileFormat => {
                write!(
                    f,
                    "Unsupported file format, only pngs and jpegs are supported"
                )
            }
            Error::FailedToExpand => {
                write!(f, "PNG failed to run EXPAND on file")
            }
            Error::CannotGetDimensions => {
                write!(f, "Failed to get dimensions of image")
            }
            Error::InvalidPNG => {
                write!(f, "Invalid PNG file")
            }
            Error::InvalidJPEG => {
                write!(f, "Invalid JPEG file")
            }
            Error::DeviceLost => {
                write!(f, "Device lost, cannot continue")
            }
            Error::VertexOverflow(id, req, cap) => {
                write!(
                    f,
                    "Sprite index buffer overflow while rendering {}: required {} bytes, capacity {} bytes",
                    id, req, cap
                )
            }
            Error::IndexOverflow(id, req, cap) => {
                write!(
                    f,
                    "Sprite index buffer overflow while rendering {}: required {} bytes, capacity {} bytes",
                    id, req, cap
                )
            }
            Error::RequestingAdapter(str) => {
                write!(f, "Failed requesting adapter: {}", str)
            }
            Error::RequestingDevice(str) => {
                write!(f, "Failed requesting device: {}", str)
            }
            Error::SurfaceCreation(str) => {
                write!(f, "Failed creating surface: {}", str)
            }
            Error::NoAudioTrack => {
                write!(f, "No audio track found")
            }
            Error::NoAudioCodec => {
                write!(f, "No audio codec found")
            }
            Error::NoAudioDecoded => {
                write!(f, "No audio decoded")
            }
            Error::FailedAudioProbe(str) => {
                write!(f, "Failed audio probe: {}", str)
            }
            Error::FailedToCreateAudioDecoder(str) => {
                write!(f, "Failed to create audio decoder: {}", str)
            }
            Error::FailedToDecodeAudio(str) => {
                write!(f, "Failed to decode audio: {}", str)
            }
            Error::FailedToOpenAudioDevice(str) => {
                write!(f, "Failed to open audio device: {}", str)
            }
            Error::FailedToInitVideoDecoder(str) => {
                write!(f, "Failed to initilize GStreamer (Video Decoder): {}", str)
            }
            Error::FailedToSanitizeVideo(str) => {
                write!(f, "Failed to remove metadata from mp4: {}", str)
            }
            Error::NotWASMCompatabile => {
                write!(f, "This is not supported on WASM32")
            }
            Error::CantFindAudioFormat => {
                write!(f, "Cannot find audio format.")
            }
            Error::CantGetChannel => {
                write!(f, "Cannot find audio channel count.")
            }
            Error::CantGetSampleRate => {
                write!(f, "Cannot find audio sample rate.")
            }
            Error::CantGetBitsPerSample => {
                write!(f, "Cannot find audio bbits per sample.")
            }
            Error::MissingChunk(name) => {
                write!(f, "Missing required WAV chunk: \"{}\"", name)
            }
            Error::UnsupportedWavFormat(code) => {
                write!(f, "Unsupported WAV format code: 0x{}", code)
            }
            Error::UnsupportedBitDepth(bits) => {
                write!(f, "Unsupported bits-per-sample value: {}", bits)
            }
            Error::UnsupportedSubFormat(guid) => {
                write!(
                    f,
                    "Unsupported WAVE_FORMAT_EXTENSIBLE sub-format GUID: {:#?}",
                    guid
                )
            }
            Error::InvalidBlockAlign(expected, found) => {
                write!(
                    f,
                    "Invalid block align: expected {} bytes, found {}",
                    expected, found
                )
            }
            Error::InvalidFmtChunkSize(size) => {
                write!(f, "Invalid \"fmt \" chunk size: {} bytes", size)
            }
            Error::InvalidExtensionSize(size) => {
                write!(f, "Invalid format extension size: {} bytes", size)
            }
            Error::InvalidValidBitsPerSample(valid_bits, container_bits) => {
                write!(
                    f,
                    "Invalid valid bits per sample: {} exceeds container size of {} bits",
                    valid_bits, container_bits
                )
            }
            Error::InvalidChannelMask(mask, channels) => {
                write!(
                    f,
                    "Invalid channel mask 0x{:X}: set bit count does not match {} channel(s)",
                    mask, channels
                )
            }
            Error::ArithmeticOverflow => {
                write!(f, "Arithmetic overflow while computing chunk offsets")
            }
            Error::UnexpectedEof(needed, available) => {
                write!(
                    f,
                    "Unexpected end of data: tried to read {} byte(s), but only {} byte(s) are available",
                    needed, available
                )
            }
            Error::InvalidMetadataBlockType => {
                write!(f, "Metadata block of type 127 (Forbidden).")
            }
            Error::NoStreamInfoMetadata => {
                write!(f, "Audio missing StreamInfo metadata block.")
            }
            Error::NotOnByteBoundry => {
                write!(f, "Chunk is not on byte boundry")
            }
            Error::InvalidBlockSize => {
                write!(f, "Block size 0 is not allowed.")
            }
            Error::InvalidFrequency => {
                write!(f, "Sample Rate chosen is not supported by this format.")
            }
            Error::InvalidBitDepth => {
                write!(f, "Bit depth is reserved and cannot be used")
            }
            Error::InvalidChannelBits => {
                write!(f, "Channel bits is reserved and cannot be used")
            }
            Error::AlignmentDrifted => {
                write!(
                    f,
                    "The byte alignment has drifted. This either means there's an issue in an audio file or the audio decoder drifted."
                )
            }
            Error::CrcMismatch => {
                write!(
                    f,
                    "The computed crc does not match crc inside the audio file"
                )
            }
            Error::InvalidSubFrameType(subframe) => {
                write!(
                    f,
                    "This sub frame type ({}) is not allowed by FLAC",
                    subframe
                )
            }
            Error::InvalidFixedPredictionOrder(order) => {
                write!(
                    f,
                    "Order ({}) is not allowed by FLAC and shouldn't occur.",
                    order
                )
            }
            Error::InvalidLinearPredictionOrder(order) => {
                write!(
                    f,
                    "LPC order ({}) is not allowed by FLAC (must be 1..=32).",
                    order
                )
            }
            Error::InvalidCodedResidual(str) => {
                write!(f, "Coded Residual is invalid: {}", str)
            }
            Error::IoError(kind) => {
                write!(f, "I/O error: {kind}")
            }
        }
    }
}
