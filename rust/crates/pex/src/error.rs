use thiserror::Error;

/// Errors produced while reading a PEX file.
///
/// Message texts mirror the `std::runtime_error` strings thrown by the C++
/// reader so user-visible diagnostics stay identical.
#[derive(Debug, Error)]
pub enum PexError {
    #[error("Unable to open file")]
    Open,
    #[error("Error reading file")]
    Read,
    #[error("Invalid file magic")]
    InvalidMagic,
    #[error("Invalid string index")]
    InvalidStringIndex,
    #[error("Invalid value type {0}")]
    InvalidValueType(u8),
    #[error("Invalid opcode 0x{0:02x}")]
    InvalidOpcode(u8),
    #[error("Invalid value for varargs")]
    InvalidVarArgs,
    #[error("Unable to read string")]
    ReadString,
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
