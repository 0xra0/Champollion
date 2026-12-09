//! Typed values stored in PEX files (port of `Pex::Value`).

use crate::string_table::{Index, StringTable};

/// Value type tag, values match the on-disk encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ValueType {
    None = 0,
    Identifier = 1,
    String = 2,
    Integer = 3,
    Float = 4,
    Bool = 5,
}

impl ValueType {
    pub fn from_u8(v: u8) -> Option<ValueType> {
        Some(match v {
            0 => ValueType::None,
            1 => ValueType::Identifier,
            2 => ValueType::String,
            3 => ValueType::Integer,
            4 => ValueType::Float,
            5 => ValueType::Bool,
            _ => return None,
        })
    }
}

/// Variant value: identifiers/strings hold string-table indexes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    None,
    /// `true` in the C++ constructor means "identifier".
    Identifier(Index),
    String(Index),
    Integer(i32),
    Float(f32),
    Bool(bool),
}

impl Default for Value {
    fn default() -> Self {
        Value::None
    }
}

impl Value {
    /// `Value()` default constructor — the `None` variant.
    pub fn none() -> Value {
        Value::None
    }
    pub fn value_type(&self) -> ValueType {
        match self {
            Value::None => ValueType::None,
            Value::Identifier(_) => ValueType::Identifier,
            Value::String(_) => ValueType::String,
            Value::Integer(_) => ValueType::Integer,
            Value::Float(_) => ValueType::Float,
            Value::Bool(_) => ValueType::Bool,
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Value::None)
    }

    pub fn as_identifier(&self) -> Option<Index> {
        match self {
            Value::Identifier(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_string_index(&self) -> Option<Index> {
        match self {
            Value::String(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i32> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f32> {
        match self {
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Convert to a Papyrus literal, exactly mirroring `Pex::Value::toString`.
    pub fn to_string_resolved(&self, table: &StringTable) -> String {
        match self {
            Value::None => "None".to_string(),
            Value::Identifier(i) => i.as_string(table).to_string(),
            Value::String(i) => {
                let mut result = String::with_capacity(16);
                result.push('"');
                for c in i.as_string(table).chars() {
                    match c {
                        '\n' => result.push_str("\\n"),
                        '\t' => result.push_str("\\t"),
                        '\\' => result.push_str("\\\\"),
                        '"' => result.push_str("\\\""),
                        _ => result.push(c),
                    }
                }
                result.push('"');
                result
            }
            Value::Integer(i) => i.to_string(),
            Value::Float(f) => format_float(*f),
            Value::Bool(b) => {
                if *b {
                    "True".to_string()
                } else {
                    "False".to_string()
                }
            }
        }
    }
}

/// Float formatting identical to the C++ `Value::toString` float branch:
/// `std::showpoint << std::fixed << std::setprecision(9)`, then trailing-zero
/// trimming that always leaves at least one digit after the point.
pub fn format_float(value: f32) -> String {
    let mut str = format!("{:.9}", value);
    // Prevent a point being the last character.
    if str.ends_with('.') {
        str.push('0');
    }
    let mut bytes = str.into_bytes();
    let mut i = bytes.len() as i64 - 1;
    while i >= 0 {
        let c = bytes[i as usize];
        if c != b'0' {
            if c == b'.' {
                i += 1;
            }
            break;
        }
        i -= 1;
    }
    let end = (i + 1).max(0) as usize;
    bytes.truncate(end);
    String::from_utf8(bytes).unwrap_or_default()
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::None => write!(f, "None"),
            Value::Identifier(i) => write!(f, "{}", i.0),
            Value::String(i) => write!(f, "{}", i.0),
            Value::Integer(i) => write!(f, "{}", i),
            Value::Float(v) => write!(f, "{}", v),
            Value::Bool(b) => write!(f, "{}", b),
        }
    }
}
