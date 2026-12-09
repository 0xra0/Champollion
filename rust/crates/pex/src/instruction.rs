//! Opcodes and bytecode instructions (port of `Pex::Instruction`).
//!
//! The opcode table is copied verbatim from the C++ `OPCODES` array —
//! including the original `comp_gte` / `array_getlement` spellings — because
//! assembly output must match byte for byte.

use crate::value::Value;

/// List of available opcodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OpCode {
    Nop = 0,
    Iadd,
    Fadd,
    Isub,
    Fsub,
    Imul,
    Fmul,
    Idiv,
    Fdiv,
    Imod,
    Not,
    Ineg,
    Fneg,
    Assign,
    Cast,
    CmpEq,
    CmpLt,
    CmpLte,
    CmpGt,
    CmpGte,
    Jmp,
    Jmpt,
    Jmpf,
    CallMethod,
    CallParent,
    CallStatic,
    Return,
    Strcat,
    PropGet,
    PropSet,
    ArrayCreate,
    ArrayLength,
    ArrayGetElement,
    ArraySetElement,
    ArrayFindElement,
    ArrayRFindElement,
    // New in Fallout 4
    Is,
    StructCreate,
    StructGet,
    StructSet,
    ArrayFindStruct,
    ArrayRFindStruct,
    ArrayAdd,
    ArrayInsert,
    ArrayRemoveLast,
    ArrayRemove,
    ArrayClear,
    // New in Fallout 76
    ArrayGetAllMatchingStructs,
    // New in Starfield
    LockGuards,
    UnlockGuards,
    TryLockGuards,
}

pub const MAX_OPCODE: u8 = 51;

impl OpCode {
    pub fn from_u8(v: u8) -> Option<OpCode> {
        if v >= MAX_OPCODE {
            None
        } else {
            // SAFETY: `OpCode` is `#[repr(u8)]` with contiguous discriminants
            // `0..MAX_OPCODE`, and `v < MAX_OPCODE` is checked above.
            Some(unsafe { std::mem::transmute::<u8, OpCode>(v) })
        }
    }

    pub fn opcode_info(self) -> &'static OpCodeInfo {
        &OPCODES[self as usize]
    }
}

/// Opcode information: name, number of fixed arguments, varargs flag.
pub struct OpCodeInfo {
    pub name: &'static str,
    pub args: usize,
    pub varargs: bool,
}

/// Opcode definition table — verbatim from the C++ source.
pub static OPCODES: [OpCodeInfo; 51] = [
    OpCodeInfo { name: "nop", args: 0, varargs: false },
    OpCodeInfo { name: "iadd", args: 3, varargs: false },
    OpCodeInfo { name: "fadd", args: 3, varargs: false },
    OpCodeInfo { name: "isub", args: 3, varargs: false },
    OpCodeInfo { name: "fsub", args: 3, varargs: false },
    OpCodeInfo { name: "imul", args: 3, varargs: false },
    OpCodeInfo { name: "fmul", args: 3, varargs: false },
    OpCodeInfo { name: "idiv", args: 3, varargs: false },
    OpCodeInfo { name: "fdiv", args: 3, varargs: false },
    OpCodeInfo { name: "imod", args: 3, varargs: false },
    OpCodeInfo { name: "not", args: 2, varargs: false },
    OpCodeInfo { name: "ineg", args: 2, varargs: false },
    OpCodeInfo { name: "fneg", args: 2, varargs: false },
    OpCodeInfo { name: "assign", args: 2, varargs: false },
    OpCodeInfo { name: "cast", args: 2, varargs: false },
    OpCodeInfo { name: "cmp_eq", args: 3, varargs: false },
    OpCodeInfo { name: "cmp_lt", args: 3, varargs: false },
    OpCodeInfo { name: "cmp_lte", args: 3, varargs: false },
    OpCodeInfo { name: "cmp_gt", args: 3, varargs: false },
    OpCodeInfo { name: "comp_gte", args: 3, varargs: false },
    OpCodeInfo { name: "jmp", args: 1, varargs: false },
    OpCodeInfo { name: "jmpt", args: 2, varargs: false },
    OpCodeInfo { name: "jmpf", args: 2, varargs: false },
    OpCodeInfo { name: "callmethod", args: 3, varargs: true },
    OpCodeInfo { name: "callparent", args: 2, varargs: true },
    OpCodeInfo { name: "callstatic", args: 3, varargs: true },
    OpCodeInfo { name: "return", args: 1, varargs: false },
    OpCodeInfo { name: "strcat", args: 3, varargs: false },
    OpCodeInfo { name: "propget", args: 3, varargs: false },
    OpCodeInfo { name: "propset", args: 3, varargs: false },
    OpCodeInfo { name: "array_create", args: 2, varargs: false },
    OpCodeInfo { name: "array_length", args: 2, varargs: false },
    OpCodeInfo { name: "array_getlement", args: 3, varargs: false },
    OpCodeInfo { name: "array_setelement", args: 3, varargs: false },
    OpCodeInfo { name: "array_findelement", args: 4, varargs: false },
    OpCodeInfo { name: "array_rfindelement", args: 4, varargs: false },
    OpCodeInfo { name: "is", args: 3, varargs: false },
    OpCodeInfo { name: "struct_create", args: 1, varargs: false },
    OpCodeInfo { name: "struct_get", args: 3, varargs: false },
    OpCodeInfo { name: "struct_set", args: 3, varargs: false },
    OpCodeInfo { name: "array_findstruct", args: 5, varargs: false },
    OpCodeInfo { name: "array_rfindstruct", args: 5, varargs: false },
    OpCodeInfo { name: "array_add", args: 3, varargs: false },
    OpCodeInfo { name: "array_insert", args: 3, varargs: false },
    OpCodeInfo { name: "array_removelast", args: 1, varargs: false },
    OpCodeInfo { name: "array_remove", args: 3, varargs: false },
    OpCodeInfo { name: "array_clear", args: 1, varargs: false },
    OpCodeInfo { name: "array_getallmatchingstructs", args: 6, varargs: false },
    OpCodeInfo { name: "lock_guards", args: 0, varargs: true },
    OpCodeInfo { name: "unlock_guards", args: 0, varargs: true },
    OpCodeInfo { name: "try_lock_guards", args: 1, varargs: true },
];

/// A bytecode instruction.
#[derive(Debug, Clone)]
pub struct Instruction {
    pub opcode: OpCode,
    pub args: Vec<Value>,
    pub var_args: Vec<Value>,
}

impl Instruction {
    pub fn new(opcode: OpCode) -> Self {
        Instruction { opcode, args: Vec::new(), var_args: Vec::new() }
    }

    pub fn opcode_name(&self) -> &'static str {
        self.opcode.opcode_info().name
    }

    pub fn opcode_arg_count(&self) -> usize {
        self.opcode.opcode_info().args
    }

    pub fn has_var_args(&self) -> bool {
        self.opcode.opcode_info().varargs
    }
}
