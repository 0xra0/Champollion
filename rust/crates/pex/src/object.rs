//! Object model: objects, states, functions, properties, variables,
//! struct infos and guards (ports of the corresponding `Pex/` classes).
//!
//! The C++ mixins (`NamedItem`, `TypedItem`, `DocumentedItem`, `UserFlagged`)
//! become plain struct fields.

use crate::string_table::Index;
use crate::value::Value;

/// A name/type pair (function parameters and locals).
#[derive(Debug, Clone, Default)]
pub struct TypedName {
    pub name: Index,
    pub type_name: Index,
}

pub type TypedNames = Vec<TypedName>;

/// Function flags byte semantics from `Pex::Function`.
pub const FUNCTION_FLAG_GLOBAL: u8 = 0x01;
pub const FUNCTION_FLAG_NATIVE: u8 = 0x02;

/// Function definition: signature and body.
#[derive(Debug, Clone, Default)]
pub struct Function {
    pub name: Index,
    pub return_type_name: Index,
    pub doc_string: Index,
    pub user_flags: u32,
    pub flags: u8,
    pub params: TypedNames,
    pub locals: TypedNames,
    pub instructions: Vec<crate::instruction::Instruction>,
}

impl Function {
    pub fn is_global(&self) -> bool {
        self.flags & FUNCTION_FLAG_GLOBAL != 0
    }

    pub fn is_native(&self) -> bool {
        self.flags & FUNCTION_FLAG_NATIVE != 0
    }
}

/// A state containing functions.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub name: Index,
    pub functions: Vec<Function>,
}

pub type States = Vec<State>;

/// Property flags from `Pex::PropertyFlag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PropertyFlag(pub u8);

impl PropertyFlag {
    pub const NO_FLAGS: PropertyFlag = PropertyFlag(0);
    pub const READ: PropertyFlag = PropertyFlag(1 << 0);
    pub const WRITE: PropertyFlag = PropertyFlag(1 << 1);
    pub const AUTOVAR: PropertyFlag = PropertyFlag(1 << 2);

    pub fn contains(self, other: PropertyFlag) -> bool {
        self.0 & other.0 == other.0
    }
}

/// Property definition with optional getter/setter functions.
#[derive(Debug, Clone, Default)]
pub struct Property {
    pub name: Index,
    pub type_name: Index,
    pub doc_string: Index,
    pub user_flags: u32,
    pub flags: PropertyFlag,
    pub auto_var_name: Index,
    pub read_function: Function,
    pub write_function: Function,
}

impl Property {
    pub fn is_readable(&self) -> bool {
        self.flags.contains(PropertyFlag::READ)
    }

    pub fn is_writable(&self) -> bool {
        self.flags.contains(PropertyFlag::WRITE)
    }

    pub fn has_auto_var(&self) -> bool {
        self.flags.contains(PropertyFlag::AUTOVAR)
    }
}

pub type Properties = Vec<Property>;

/// Object-level variable.
#[derive(Debug, Clone, Default)]
pub struct Variable {
    pub name: Index,
    pub type_name: Index,
    pub user_flags: u32,
    pub default_value: Value,
    pub const_flag: u8,
}

pub type Variables = Vec<Variable>;

/// Member of a struct info.
#[derive(Debug, Clone, Default)]
pub struct StructMember {
    pub name: Index,
    pub type_name: Index,
    pub user_flags: u32,
    pub value: Value,
    pub const_flag: u8,
    pub doc_string: Index,
}

/// Struct definition.
#[derive(Debug, Clone, Default)]
pub struct StructInfo {
    pub name: Index,
    pub members: Vec<StructMember>,
}

pub type StructInfos = Vec<StructInfo>;

/// Guard declaration (Starfield).
#[derive(Debug, Clone, Default)]
pub struct Guard {
    pub name: Index,
}

pub type Guards = Vec<Guard>;

/// An object (script) defined in a PEX file.
#[derive(Debug, Clone, Default)]
pub struct Object {
    pub name: Index,
    pub parent_class_name: Index,
    pub doc_string: Index,
    pub const_flag: u8,
    pub user_flags: u32,
    pub auto_state_name: Index,
    pub struct_infos: StructInfos,
    pub variables: Variables,
    pub properties: Properties,
    pub states: States,
    pub guards: Guards,
}

pub type Objects = Vec<Object>;

/// Case-insensitive variable lookup by name (`Variables::findByName`).
pub fn find_variable_by_name<'a>(
    variables: &'a [Variable],
    table: &crate::string_table::StringTable,
    name: Index,
) -> Option<&'a Variable> {
    let target = name.as_string(table);
    variables
        .iter()
        .find(|v| crate::string_table::caseless_eq(v.name.as_string(table), target))
}
