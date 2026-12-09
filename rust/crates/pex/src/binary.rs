//! The PEX file container (port of `Pex::Binary`).

use crate::debug_info::DebugInfo;
use crate::header::Header;
use crate::object::Objects;
use crate::string_table::{Index, StringTable};

/// Which game the script was compiled for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScriptType {
    #[default]
    Unknown,
    SkyrimScript,
    Fallout4Script,
    Fallout76Script,
    StarfieldScript,
}

/// The whole content of a PEX file.
#[derive(Debug, Clone, Default)]
pub struct Binary {
    pub header: Header,
    pub string_table: StringTable,
    pub debug_info: DebugInfo,
    /// (name, flag index) pairs from `UserFlags`.
    pub user_flags: Vec<UserFlag>,
    pub objects: Objects,
    pub script_type: ScriptType,
}

/// User flag definition: a name associated with a bit mask.
#[derive(Debug, Clone, Default)]
pub struct UserFlag {
    pub name: Index,
    pub flag_index: u8,
}

impl UserFlag {
    pub fn flag_mask(&self) -> u32 {
        1u32 << self.flag_index
    }
}

impl Binary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn game_type(&self) -> ScriptType {
        self.script_type
    }

    /// Case-insensitive identifier lookup in the string table.
    pub fn find_identifier(&self, id: &str) -> Index {
        self.string_table.find_identifier(id)
    }

    /// Resolve a value that holds an identifier or string.
    pub fn value_str(&self, v: &crate::value::Value) -> &str {
        match v {
            crate::value::Value::Identifier(i) | crate::value::Value::String(i) => {
                i.as_string(&self.string_table)
            }
            _ => "",
        }
    }

    /// Sort the contents exactly like `Pex::Binary::sort`.
    ///
    /// Objects, user flags and per-object members sort by name; the functions
    /// inside each state sort by first debug line number, then by name.
    pub fn sort(&mut self) {
        let table = self.string_table.clone();
        let key = |a: Index, b: Index| a.as_string(&table).cmp(b.as_string(&table));
        // First line number per (object, state, function) — collected up front
        // to avoid borrowing the debug info while sorting.
        let mut first_lines: std::collections::HashMap<(usize, usize, usize), u16> =
            std::collections::HashMap::new();
        for (oi, obj) in self.objects.iter().enumerate() {
            for (si, state) in obj.states.iter().enumerate() {
                for (fi, f) in state.functions.iter().enumerate() {
                    let line = self
                        .debug_info
                        .get_function_info(
                            obj.name,
                            state.name,
                            f.name,
                            crate::debug_info::FunctionType::Method,
                        )
                        .and_then(|info| info.line_numbers.first().copied())
                        .unwrap_or(0);
                    first_lines.insert((oi, si, fi), line);
                }
            }
        }

        self.objects.sort_by(|a, b| key(a.name, b.name));
        self.user_flags.sort_by(|a, b| key(a.name, b.name));

        for (oi, obj) in self.objects.iter_mut().enumerate() {
            obj.guards.sort_by(|a, b| key(a.name, b.name));
            obj.properties.sort_by(|a, b| key(a.name, b.name));
            obj.states.sort_by(|a, b| key(a.name, b.name));
            obj.struct_infos.sort_by(|a, b| key(a.name, b.name));
            obj.variables.sort_by(|a, b| key(a.name, b.name));

            for (si, state) in obj.states.iter_mut().enumerate() {
                let mut keyed: Vec<(u16, crate::object::Function)> = state
                    .functions
                    .drain(..)
                    .enumerate()
                    .map(|(fi, f)| {
                        (
                            first_lines.get(&(oi, si, fi)).copied().unwrap_or(0),
                            f,
                        )
                    })
                    .collect();
                keyed.sort_by(|a, b| {
                    if a.0 == b.0 {
                        key(a.1.name, b.1.name)
                    } else {
                        a.0.cmp(&b.0)
                    }
                });
                state.functions = keyed.into_iter().map(|(_, f)| f).collect();
            }
        }
    }
}
