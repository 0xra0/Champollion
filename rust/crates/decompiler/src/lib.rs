//! Papyrus PEX-to-PSC decompiler — faithful Rust port of Champollion's
//! `Decompiler/` library.

pub mod asm;
pub mod block;
pub mod coder;
pub mod compare;
pub mod construct;
pub mod decompiler;
pub mod error;
pub mod event_names;
pub mod flow;
pub mod generator;
pub mod node;
pub mod passes;
pub mod type_names;

pub use coder::{PscCoder, PscCoderOptions};
pub use error::DecompError;
pub use node::{Arena, NodeId};

/// Decompile a whole PEX binary to Papyrus source lines.
pub fn decompile_pex(pex: &pex::Binary, options: PscCoderOptions) -> Result<Vec<String>, DecompError> {
    let coder = PscCoder::new(options);
    coder.code(pex)
}

/// Convenience: decompile and join lines with `\n` (the CLI file format).
pub fn decompile_to_string(pex: &pex::Binary, options: PscCoderOptions) -> Result<String, DecompError> {
    let lines = decompile_pex(pex, options)?;
    Ok(lines.join("\n") + "\n")
}
