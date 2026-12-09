//! PEX binary format — faithful Rust port of Champollion's `Pex/` library.
//!
//! The reader reproduces the C++ `Pex::FileReader` behaviour exactly
//! (little- and big-endian files, field order, error conditions) so that
//! decompilation output stays byte-for-byte identical to the original tool.

pub mod binary;
pub mod debug_info;
pub mod error;
pub mod header;
pub mod instruction;
pub mod object;
pub mod reader;
pub mod string_table;
pub mod value;

pub use binary::{Binary, ScriptType};
pub use error::PexError;
pub use string_table::StringTable;
pub use value::{Value, ValueType};
