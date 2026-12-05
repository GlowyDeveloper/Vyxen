use crate::error::{Error, ErrorCategory, ErrorTrait};

/// A mixed error type.
///
/// This includes errors for `Game`, `Scene`, etc.
///
/// But also includes select errors that may later get moved into their own type.
#[derive(Debug, PartialEq, PartialOrd, Clone, thiserror::Error)]
pub enum CoreError {
    #[error("Root node cannot be removed")]
    RootNodeRemoval,

    #[error("Event loop cannot be recreated")]
    EventLoopRecreation,
    #[error("Event loop cannot be executed")]
    EventLoopExecution,
    #[error("Failed to fire event loop proxy")]
    FailedToSendProxy,

    #[error("Font reference cannot be created")]
    FontRefCreation,

    #[error("Invalid data length, minimium length is 8 bytes")]
    InvalidDataSize,
    #[error("Unsupported file format, only pngs and jpegs are supported")]
    UnsupportedFileFormat,
    #[error("PNG failed to run EXPAND on file")]
    FailedToExpand,
    #[error("Failed to get dimensions of image")]
    CannotGetDimensions,
    #[error("Invalid PNG file")]
    InvalidPNG,
    #[error("Invalid JPEG file")]
    InvalidJPEG,

    #[error("This is not supported on WASM32")]
    NotWASMCompatabile,
}

impl ErrorTrait for CoreError {
    fn category(&self) -> ErrorCategory {
        ErrorCategory::Core
    }
    fn into_error(self) -> Error
    where
        Self: Sized,
    {
        Error::Core(self)
    }
}
