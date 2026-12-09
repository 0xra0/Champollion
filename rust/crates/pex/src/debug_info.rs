//! Debug information section (port of `Pex::DebugInfo`).

use crate::string_table::Index;

/// Function type stored in the debug info.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum FunctionType {
    #[default]
    Method = 0,
    Getter = 1,
    Setter = 2,
}

impl FunctionType {
    pub fn from_u8(v: u8) -> Option<FunctionType> {
        Some(match v {
            0 => FunctionType::Method,
            1 => FunctionType::Getter,
            2 => FunctionType::Setter,
            _ => return None,
        })
    }
}

/// Debug info for a specific function, referenced by object/state/name.
#[derive(Debug, Clone, Default)]
pub struct FunctionInfo {
    pub object_name: Index,
    pub state_name: Index,
    pub function_name: Index,
    pub function_type: FunctionType,
    /// One entry per bytecode instruction in the function body.
    pub line_numbers: Vec<u16>,
}

impl FunctionInfo {
    /// Unique line numbers for an instruction-pointer range
    /// (port of `getLineNumbersForIpRange`).
    pub fn line_numbers_for_ip_range(&self, begin: i64, end: i64) -> Vec<u16> {
        if begin < 0 || end < 0 {
            return Vec::new();
        }
        if self.line_numbers.is_empty() || begin > self.line_numbers.len() as i64 - 1 {
            return Vec::new();
        }
        let mut result = Vec::new();
        let mut i = begin;
        while i <= end {
            if (i as usize) < self.line_numbers.len()
                && !result.contains(&self.line_numbers[i as usize])
            {
                result.push(self.line_numbers[i as usize]);
            }
            i += 1;
        }
        result
    }
}

/// Property grouping/ordering debug info.
#[derive(Debug, Clone, Default)]
pub struct PropertyGroup {
    pub object_name: Index,
    pub group_name: Index,
    pub doc_string: Index,
    pub user_flags: u32,
    pub names: Vec<Index>,
}

/// Struct member ordering debug info.
#[derive(Debug, Clone, Default)]
pub struct StructOrder {
    pub object_name: Index,
    pub order_name: Index,
    pub names: Vec<Index>,
}

/// Debug information associated with objects and functions.
#[derive(Debug, Clone, Default)]
pub struct DebugInfo {
    pub modification_time: i64,
    pub function_infos: Vec<FunctionInfo>,
    pub property_groups: Vec<PropertyGroup>,
    pub struct_orders: Vec<StructOrder>,
}

impl DebugInfo {
    /// Find function info by (object, state, name, type).
    pub fn get_function_info(
        &self,
        object: Index,
        state: Index,
        name: Index,
        ftype: FunctionType,
    ) -> Option<&FunctionInfo> {
        self.function_infos.iter().find(|item| {
            item.object_name == object
                && item.state_name == state
                && item.function_name == name
                && item.function_type == ftype
        })
    }
}
