//! Header of a PEX file (port of `Pex::Header`).

/// Compilation metadata stored at the beginning of a PEX file.
#[derive(Debug, Clone, Default)]
pub struct Header {
    pub major_version: u8,
    pub minor_version: u8,
    /// Seconds since the epoch (i64, matching 64-bit `time_t`).
    pub compilation_time: i64,
    pub game_id: u16,
    pub source_file_name: String,
    pub user_name: String,
    pub computer_name: String,
}
