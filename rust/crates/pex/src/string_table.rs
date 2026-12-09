//! String table.
//!
//! In the C++ code a `StringTable::Index` owns a pointer back to its table.
//! In Rust the table lives on the [`Binary`](crate::Binary) and an index is a
//! plain `u16`; resolution helpers take the table explicitly.

/// Sentinel used by the C++ `Index::UNDEFINED`.
pub const UNDEFINED: u16 = 0xFFFF;

/// The string "undefined" returned for undefined indexes (`UNDEFINED_STRING`).
pub const UNDEFINED_STRING: &str = "undefined";

/// Ordered table of strings; indexes are positions in this vector.
#[derive(Debug, Default, Clone)]
pub struct StringTable {
    table: Vec<String>,
}

impl StringTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve an index, mirroring `StringTable::get`:
    /// out-of-range throws unless it is the `UNDEFINED` sentinel.
    pub fn get(&self, index: u16) -> Result<Index, crate::PexError> {
        if (index as usize) < self.table.len() {
            Ok(Index(index))
        } else if index == UNDEFINED {
            Ok(Index(UNDEFINED))
        } else {
            Err(crate::PexError::InvalidStringIndex)
        }
    }

    /// Case-insensitive lookup, mirroring `findIdentifier`
    /// (uses `strcasecmp` semantics on the raw bytes).
    pub fn find_identifier(&self, id: &str) -> Index {
        for (i, item) in self.table.iter().enumerate() {
            if eq_ignore_ascii_case_bytes(item.as_bytes(), id.as_bytes()) {
                return Index(i as u16);
            }
        }
        Index(UNDEFINED)
    }

    pub fn push_back(&mut self, value: String) {
        self.table.push(value);
    }

    pub fn len(&self) -> usize {
        self.table.len()
    }

    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }

    pub fn as_str(&self, index: Index) -> &str {
        if index.0 != UNDEFINED {
            &self.table[index.0 as usize]
        } else {
            UNDEFINED_STRING
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &String> {
        self.table.iter()
    }
}

impl std::ops::Index<u16> for StringTable {
    type Output = String;
    fn index(&self, index: u16) -> &String {
        &self.table[index as usize]
    }
}

/// Index into a [`StringTable`]. `0xFFFF` is the C++ `UNDEFINED` value and
/// doubles as the "unset/invalid" state (the C++ default-constructed `Index`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Index(pub u16);

impl Default for Index {
    fn default() -> Self {
        Index(UNDEFINED)
    }
}

impl Index {
    pub const UNDEFINED: u16 = UNDEFINED;

    pub fn undefined() -> Self {
        Index(UNDEFINED)
    }

    pub fn as_index(self) -> u16 {
        self.0
    }

    pub fn is_valid(&self) -> bool {
        self.0 == UNDEFINED // an undefined index is still "valid" per C++
    }

    pub fn is_undefined(&self) -> bool {
        self.0 == UNDEFINED
    }

    /// Resolve against a table; `UNDEFINED` yields `"undefined"`.
    pub fn as_string(self, table: &StringTable) -> &str {
        table.as_str(self)
    }
}

/// Byte-wise ASCII case-insensitive comparison (`strcasecmp`).
pub fn eq_ignore_ascii_case_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| x.to_ascii_lowercase() == y.to_ascii_lowercase())
}

/// `strncasecmp(a, b) == 0` equivalent for equal-or-prefix comparisons.
pub fn caseless_eq(a: &str, b: &str) -> bool {
    eq_ignore_ascii_case_bytes(a.as_bytes(), b.as_bytes())
}
