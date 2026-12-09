//! Errors for the decompiler crate; message texts mirror the C++
//! `std::runtime_error` strings.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecompError {
    #[error("Failed to rebuild expression in {funcname} at instruction {ip}")]
    RebuildExpression { funcname: String, ip: i64 },
    #[error("Failed to rebuild control flow for {0}.")]
    ControlFlow(String),
    #[error("Orphaned nodes in {funcname} from instruction {begin} to {end}.")]
    OrphanedNodes {
        funcname: String,
        begin: i64,
        end: i64,
    },
    #[error("Unknown opcode {0}")]
    UnknownOpcode(i32),
    #[error("Auto variable for property not found")]
    AutoVarNotFound,
    #[error("Unable to locate the struct member by the name of '{0}'")]
    StructMemberNotFound(String),
    #[error("Unable to locate the property by the name of '{0}' referenced in the debug info")]
    PropertyNotFound(String),
    #[error("Pex error: {0}")]
    Pex(#[from] pex::PexError),
}
