//! Papyrus decompiler — port of `PscDecompiler`.
//!
//! One instance decompiles a single function; the output lines are the
//! decompiled Papyrus statements (plus optional assembly comments).

use std::collections::{BTreeMap, HashMap};

use crate::block::Block;
use crate::node::{Arena, BLOCK_END};
use crate::error::DecompError;
use crate::node::{prec, slot, Ip, NodeId};
use pex::debug_info::FunctionInfo;
use pex::instruction::OpCode;
use pex::object::{Function, Object};
use pex::string_table::{caseless_eq, Index, StringTable};
use pex::value::ValueType;
use pex::Value;

/// `isTempVar` from `PscDecompiler.cpp`.
pub fn is_temp_var(name: &str) -> bool {
    (name.len() > 6
        && &name[..6.min(name.len())] == "::temp"
        && (name.len() < 4 || &name[name.len() - 4..] != "_var"))
        || caseless_eq(name, "::nonevar")
}

/// `isTempVar` from `PscCodeGenerator.cpp` (no `::nonevar` check).
pub fn is_temp_var_gen(name: &str) -> bool {
    name.len() > 6 && &name[..6] == "::temp" && &name[name.len() - 4..] != "_var"
}

/// `getVarName` from `PscDecompiler.cpp` (handles mangled names).
pub fn get_var_name(name: &str) -> String {
    if name.len() > 6 && &name[..2] == "::" && &name[name.len() - 4..] == "_var" {
        return name[2..name.len() - 4].to_string();
    } else if name.len() > 12 && &name[..10] == "::mangled_" {
        if let Some(index) = name.rfind('_') {
            if index >= 10 {
                return name[10..index].to_string();
            }
        }
    }
    name.to_string()
}

/// `getVarName` from `PscCodeGenerator.cpp` (no mangled handling).
pub fn get_var_name_gen(name: &str) -> String {
    if name.len() > 6 && &name[..2] == "::" && &name[name.len() - 4..] == "_var" {
        return name[2..name.len() - 4].to_string();
    }
    name.to_string()
}

pub struct PscDecompiler<'a> {
    pub arena: Arena,
    /// Block storage; `block_map` maps begin index → block index.
    pub blocks: Vec<Block>,
    pub block_map: BTreeMap<usize, usize>,
    pub var_types: HashMap<u16, Index>,
    pub none_var: Index,
    pub function: &'a Function,
    pub object: &'a Object,
    pub return_none: bool,
    pub comment_asm: bool,
    pub trace_decompilation: bool,
    pub dump_tree: bool,
    pub debug_info: FunctionInfo,
    /// Decompiled output lines.
    pub output: Vec<String>,
    /// Decompiled line → original debug line numbers.
    pub line_map: HashMap<usize, Vec<u16>>,
    pub temp_table: StringTable,
    pub table: StringTable,
}

impl<'a> PscDecompiler<'a> {
    /// Port of the `PscDecompiler` constructor: runs the whole pipeline.
    pub fn new(
        function: &'a Function,
        object: &'a Object,
        debug_info: Option<&FunctionInfo>,
        comment_asm: bool,
        trace_decompilation: bool,
        dump_tree: bool,
        table: &StringTable,
    ) -> Result<Self, DecompError> {
        let mut decompiler = PscDecompiler {
            arena: Arena::new(),
            blocks: Vec::new(),
            block_map: BTreeMap::new(),
            var_types: HashMap::new(),
            none_var: Index::default(),
            function,
            object,
            return_none: false,
            comment_asm,
            trace_decompilation,
            dump_tree,
            debug_info: debug_info.cloned().unwrap_or_default(),
            output: Vec::new(),
            line_map: HashMap::new(),
            temp_table: StringTable::new(),
            table: table.clone(),
        };

        if function.instructions.is_empty() {
            decompiler.output.push("; Empty function".to_string());
            return Ok(decompiler);
        }

        decompiler.return_none = function.return_type_name == decompiler.find_identifier("NONE");

        // Temporary string table used for method names the compiler generates.
        for s in [
            "true",
            "false",
            "find",
            "findstruct",
            "rfind",
            "rfindstruct",
            "add",
            "insert",
            "removelast",
            "remove",
            "clear",
            "GetMatchingStructs",
        ] {
            decompiler.temp_table.push_back(s.to_string());
        }

        decompiler.find_var_types();
        decompiler.create_flow_blocks()?;
        decompiler.rebuild_expressions_in_blocks();
        let count = function.instructions.len();
        decompiler.rebuild_boolean_operators(0, count)?;
        let program_tree = decompiler.rebuild_control_flow(0, count)?;
        decompiler.declare_variables(program_tree);
        decompiler.rebuild_locks(program_tree);
        decompiler.clean_up_tree(program_tree)?;
        decompiler.generate_code(program_tree);
        Ok(decompiler)
    }

    pub fn find_identifier(&self, id: &str) -> Index {
        self.table.find_identifier(id)
    }

    pub fn str_of(&self, index: Index) -> &str {
        index.as_string(&&self.table)
    }

    /// `findVarTypes`.
    fn find_var_types(&mut self) {
        for var in &self.object.variables {
            self.var_types.insert(var.name.as_index(), var.type_name);
        }
        for var in &self.function.params {
            self.var_types.insert(var.name.as_index(), var.type_name);
        }
        for var in &self.function.locals {
            self.var_types.insert(var.name.as_index(), var.type_name);
        }
        self.none_var = self.find_identifier("::nonevar");
    }

    /// `typeOfVar`.
    pub fn type_of_var(&self, var: Index) -> Index {
        self.var_types
            .get(&var.as_index())
            .copied()
            .unwrap_or(Index::default())
    }

    /// `fromValue`.
    fn from_value(&mut self, ip: Ip, value: Value) -> NodeId {
        self.arena.new_constant(ip, value)
    }

    /// `checkAssign` — wrap an expression in an assign when its result is a
    /// non-temporary variable.
    fn check_assign(&mut self, expression: NodeId) -> NodeId {
        let result = self.arena.get(expression).result;
        if result != Index::default() {
            let name = result.as_string(&self.table).to_string();
            if !is_temp_var(&name) {
                let begin = self.arena.get(expression).begin;
                let dest = self.arena.new_constant(begin, Value::Identifier(result));
                return self.arena.new_assign(begin, dest, expression);
            }
        }
        expression
    }

    /// `decodeToAsm` — emit a range of instructions as assembly comments.
    pub fn decode_to_asm(&mut self, level: u8, begin: usize, end: usize) {
        if !self.comment_asm {
            return;
        }
        let instructions = &self.function.instructions;
        if begin >= instructions.len() || end >= instructions.len() {
            return;
        }
        for ip in begin..=end {
            let ins = &instructions[ip];
            let mut line = String::new();
            for _ in 0..level {
                line.push_str("  ");
            }
            line.push_str(&format!("; {:03} : {} ", ip, ins.opcode_name()));
            match ins.opcode {
                OpCode::Jmp => {
                    let target = ip as i64 + ins.args[0].as_integer().unwrap_or(0) as i64;
                    line.push_str(&format!("{:03}", target));
                }
                OpCode::Jmpf | OpCode::Jmpt => {
                    line.push_str(&format!("{} ", ins.args[0].to_string_resolved(&self.table)));
                    let target = ip as i64 + ins.args[1].as_integer().unwrap_or(0) as i64;
                    line.push_str(&format!("{:03}", target));
                }
                _ => {
                    for arg in &ins.args {
                        line.push_str(&format!("{} ", arg.to_string_resolved(&self.table)));
                    }
                    if ins.has_var_args() {
                        for arg in &ins.var_args {
                            line.push_str(&format!("{} ", arg.to_string_resolved(&self.table)));
                        }
                    }
                }
            }
            self.output.push(line);
        }
    }

    /// `createFlowBlocks` — build the block graph and then the statement
    /// nodes for every block.
    fn create_flow_blocks(&mut self) -> Result<(), DecompError> {
        let size = self.function.instructions.len();
        let full = Block::new(&mut self.arena, 0, size - 1);
        let full_idx = self.blocks.len();
        self.blocks.push(full);
        self.block_map.insert(0, full_idx);

        let sentinel = Block::new(&mut self.arena, size, BLOCK_END);
        let sentinel_idx = self.blocks.len();
        self.blocks.push(sentinel);
        self.block_map.insert(size, sentinel_idx);

        for ip in 0..size {
            let ins = &self.function.instructions[ip];
            let block_key = self.find_block_for_instruction(ip);
            match ins.opcode {
                OpCode::Jmp => {
                    let target = (ip as i64 + ins.args[0].as_integer().unwrap_or(0) as i64) as usize;
                    // Split the block at the jump and set the next block to
                    // the target of the jump.
                    if !self.block_map.contains_key(&(ip + 1)) {
                        let bi = self.block_map[&block_key];
                        let new_block = self.blocks[bi].split(&mut self.arena, ip + 1);
                        let ni = self.blocks.len();
                        self.blocks.push(new_block);
                        self.block_map.insert(ip + 1, ni);
                    }
                    let bi = self.block_map[&block_key];
                    self.blocks[bi].next = target;

                    if !self.block_map.contains_key(&target) {
                        let container_key = self.find_block_for_instruction(target);
                        let ci = self.block_map[&container_key];
                        let target_block = self.blocks[ci].split(&mut self.arena, target);
                        let ti = self.blocks.len();
                        self.blocks.push(target_block);
                        self.block_map.insert(target, ti);
                    }
                }
                OpCode::Jmpf | OpCode::Jmpt => {
                    let target = (ip as i64 + ins.args[1].as_integer().unwrap_or(0) as i64) as usize;
                    if !self.block_map.contains_key(&(ip + 1)) {
                        let bi = self.block_map[&block_key];
                        let new_block = self.blocks[bi].split(&mut self.arena, ip + 1);
                        let ni = self.blocks.len();
                        self.blocks.push(new_block);
                        self.block_map.insert(ip + 1, ni);
                    }
                    if !self.block_map.contains_key(&target) {
                        let container_key = self.find_block_for_instruction(target);
                        let ci = self.block_map[&container_key];
                        let target_block = self.blocks[ci].split(&mut self.arena, target);
                        let ti = self.blocks.len();
                        self.blocks.push(target_block);
                        self.block_map.insert(target, ti);
                    }

                    let condition = match &ins.args[0] {
                        Value::Identifier(id) => *id,
                        Value::Bool(true) => self.temp_table.find_identifier("true"),
                        Value::Bool(false) => self.temp_table.find_identifier("false"),
                        Value::Integer(n) => {
                            self.temp_table.get(*n as u16).unwrap_or(Index::default())
                        }
                        _ => Index::default(),
                    };

                    let bi = self.block_map[&block_key];
                    if ins.opcode == OpCode::Jmpf {
                        self.blocks[bi].condition = condition;
                        self.blocks[bi].next = ip + 1;
                        self.blocks[bi].on_false = target;
                    } else {
                        self.blocks[bi].condition = condition;
                        self.blocks[bi].next = target;
                        self.blocks[bi].on_false = ip + 1;
                    }
                }
                _ => {}
            }
        }

        // Create the nodes for the blocks.
        let keys: Vec<usize> = self.block_map.keys().copied().collect();
        for key in keys {
            self.create_nodes_for_blocks(key)?;
        }
        Ok(())
    }

    /// `findBlockForInstruction` — key (begin) of the block containing `ip`.
    pub fn find_block_for_instruction(&self, ip: usize) -> usize {
        for (&key, &bi) in &self.block_map {
            let block = &self.blocks[bi];
            if block.begin <= ip && ip <= block.end {
                return key;
            }
        }
        BLOCK_END
    }

    /// `createNodesForBlocks` — build statement nodes for each instruction.
    fn create_nodes_for_blocks(&mut self, block_key: usize) -> Result<(), DecompError> {
        let bi = self.block_map[&block_key];
        let scope = self.blocks[bi].scope;
        let size = self.function.instructions.len();
        if self.blocks[bi].begin < size {
            for ip in self.blocks[bi].begin..=self.blocks[bi].end.min(size - 1) {
                let ins = self.function.instructions[ip].clone();
                let node = self.node_for_instruction(ip, &ins)?;
                if let Some(node) = node {
                    let wrapped = self.check_assign(node);
                    self.arena.push(scope, wrapped);
                }
            }
        }
        Ok(())
    }

    /// Build the node(s) for one instruction — port of the giant `switch`.
    fn node_for_instruction(
        &mut self,
        ip: usize,
        ins: &pex::instruction::Instruction,
    ) -> Result<Option<NodeId>, DecompError> {
        let args = &ins.args;
        let ip = ip as Ip;
        let id0 = |a: &pex::value::Value| a.as_identifier().unwrap_or_default();
        let node = match ins.opcode {
            OpCode::Nop => None,
            OpCode::Iadd | OpCode::Fadd | OpCode::Strcat => {
                Some(self.mk_binary(ip, prec::ADD, id0(&args[0]), args[1], "+", args[2]))
            }
            OpCode::Isub | OpCode::Fsub => {
                Some(self.mk_binary(ip, prec::ADD, id0(&args[0]), args[1], "-", args[2]))
            }
            OpCode::Imul | OpCode::Fmul => {
                Some(self.mk_binary(ip, prec::MUL, id0(&args[0]), args[1], "*", args[2]))
            }
            OpCode::Idiv | OpCode::Fdiv => {
                Some(self.mk_binary(ip, prec::MUL, id0(&args[0]), args[1], "/", args[2]))
            }
            OpCode::Imod => {
                Some(self.mk_binary(ip, prec::MUL, id0(&args[0]), args[1], "%", args[2]))
            }
            OpCode::Not => Some(self.mk_unary(ip, prec::NOT, id0(&args[0]), "!", args[1])),
            OpCode::Ineg | OpCode::Fneg => {
                Some(self.mk_unary(ip, prec::NOT, id0(&args[0]), "-", args[1]))
            }
            OpCode::Assign => Some(self.mk_copy(ip, id0(&args[0]), args[1])),
            OpCode::Cast => {
                if args[1].value_type() == ValueType::None {
                    Some(self.mk_copy(ip, id0(&args[0]), args[1]))
                } else if args[1].value_type() != ValueType::Identifier
                    || (self.type_of_var(id0(&args[0])) != self.type_of_var(id0(&args[1]))
                        && id0(&args[1]) != self.none_var)
                {
                    Some(self.mk_cast(ip, id0(&args[0]), args[1], self.type_of_var(id0(&args[0]))))
                } else {
                    // Two variables of the same type, equivalent to an assign.
                    Some(self.mk_copy(ip, id0(&args[0]), args[1]))
                }
            }
            OpCode::CmpEq => {
                Some(self.mk_binary(ip, prec::CMP, id0(&args[0]), args[1], "==", args[2]))
            }
            OpCode::CmpLt => {
                Some(self.mk_binary(ip, prec::CMP, id0(&args[0]), args[1], "<", args[2]))
            }
            OpCode::CmpLte => {
                Some(self.mk_binary(ip, prec::CMP, id0(&args[0]), args[1], "<=", args[2]))
            }
            OpCode::CmpGt => {
                Some(self.mk_binary(ip, prec::CMP, id0(&args[0]), args[1], ">", args[2]))
            }
            OpCode::CmpGte => {
                Some(self.mk_binary(ip, prec::CMP, id0(&args[0]), args[1], ">=", args[2]))
            }
            OpCode::Jmp | OpCode::Jmpt | OpCode::Jmpf => None,
            OpCode::CallMethod => Some(self.mk_call(
                ip,
                id0(&args[2]),
                Some(args[1]),
                &self.method_name(id0(&args[0])),
                false,
                &ins.var_args,
            )),
            OpCode::CallParent => Some(self.mk_call_parent(ip, id0(&args[1]), &self.method_name(id0(&args[0])), &ins.var_args)),
            OpCode::CallStatic => Some(self.mk_call(
                ip,
                id0(&args[2]),
                Some(args[0]),
                &self.method_name(id0(&args[1])),
                false,
                &ins.var_args,
            )),
            OpCode::Return => {
                if self.return_none {
                    Some(self.arena.new_return(ip, None))
                } else {
                    Some(self.mk_return(ip, Some(args[0])))
                }
            }
            OpCode::PropGet => {
                Some(self.mk_property_access(ip, id0(&args[2]), Some(args[1]), id0(&args[0])))
            }
            OpCode::PropSet => {
                let access =
                    self.mk_property_access(ip, Index::default(), Some(args[1]), id0(&args[0]));
                Some(self.mk_assign_to(ip, access, args[2]))
            }
            OpCode::ArrayCreate => {
                let ty = self.type_of_var(id0(&args[0]));
                let size = self.arena.new_constant(ip, args[1]);
                Some(self.arena.new_array_create(ip, id0(&args[0]), ty, size))
            }
            OpCode::ArrayLength => {
                Some(self.mk_array_length(ip, id0(&args[0]), args[1]))
            }
            OpCode::ArrayGetElement => {
                Some(self.mk_array_access(ip, id0(&args[0]), Some(args[1]), Some(args[2])))
            }
            OpCode::ArraySetElement => {
                let access =
                    self.mk_array_access(ip, Index::default(), Some(args[0]), Some(args[1]));
                Some(self.mk_assign_to(ip, access, args[2]))
            }
            OpCode::ArrayFindElement => Some(self.mk_call(
                ip,
                id0(&args[1]),
                Some(args[0]),
                &self.temp_method("find"),
                false,
                &[args[2], args[3]],
            )),
            OpCode::ArrayRFindElement => Some(self.mk_call(
                ip,
                id0(&args[1]),
                Some(args[0]),
                &self.temp_method("rfind"),
                false,
                &[args[2], args[3]],
            )),
            OpCode::Is => Some(self.mk_binary(ip, 0, id0(&args[0]), args[1], "is", args[2])),
            OpCode::StructCreate => Some(self.arena.new_struct_create(
                ip,
                id0(&args[0]),
                self.type_of_var(id0(&args[0])),
            )),
            OpCode::StructGet => {
                Some(self.mk_property_access(ip, id0(&args[0]), Some(args[1]), id0(&args[2])))
            }
            OpCode::StructSet => {
                let access =
                    self.mk_property_access(ip, Index::default(), Some(args[0]), id0(&args[1]));
                Some(self.mk_assign_to(ip, access, args[2]))
            }
            OpCode::ArrayFindStruct => Some(self.mk_call(
                ip,
                id0(&args[1]),
                Some(args[0]),
                &self.temp_method("findstruct"),
                false,
                &[args[2], args[3], args[4]],
            )),
            OpCode::ArrayRFindStruct => Some(self.mk_call(
                ip,
                id0(&args[1]),
                Some(args[0]),
                &self.temp_method("rfindstruct"),
                false,
                &[args[2], args[3], args[4]],
            )),
            OpCode::ArrayAdd => Some(self.mk_call(
                ip,
                Index::default(),
                Some(args[0]),
                &self.temp_method("add"),
                false,
                &[args[1], args[2]],
            )),
            OpCode::ArrayInsert => Some(self.mk_call(
                ip,
                Index::default(),
                Some(args[0]),
                &self.temp_method("insert"),
                false,
                &[args[1], args[2]],
            )),
            OpCode::ArrayRemoveLast => Some(self.mk_call(
                ip,
                Index::default(),
                Some(args[0]),
                &self.temp_method("removelast"),
                false,
                &[],
            )),
            OpCode::ArrayRemove => Some(self.mk_call(
                ip,
                Index::default(),
                Some(args[0]),
                &self.temp_method("remove"),
                false,
                &[args[1], args[2]],
            )),
            OpCode::ArrayClear => Some(self.mk_call(
                ip,
                Index::default(),
                Some(args[0]),
                &self.temp_method("clear"),
                false,
                &[],
            )),
            OpCode::ArrayGetAllMatchingStructs => Some(self.mk_call(
                ip,
                id0(&args[1]),
                Some(args[0]),
                &self.temp_method("GetMatchingStructs"),
                true, // TODO: VERIFY: remove after verifying syntax
                &[args[2], args[3], args[4], args[5]],
            )),
            OpCode::LockGuards => {
                let new_scope = self.arena.new_scope();
                let lock = self.arena.new_guard_statement(ip, new_scope);
                let params = self.arena.child(lock, slot::PARAMETERS).unwrap();
                for varg in &ins.var_args {
                    let a = self.arena.new_constant(ip, *varg);
                    self.arena.push(params, a);
                }
                Some(lock)
            }
            OpCode::UnlockGuards => {
                let unlock = self.arena.new_end_guard(ip);
                let params = self.arena.child(unlock, slot::PARAMETERS).unwrap();
                for varg in &ins.var_args {
                    let a = self.arena.new_constant(ip, *varg);
                    self.arena.push(params, a);
                }
                Some(unlock)
            }
            OpCode::TryLockGuards => {
                let new_scope = self.arena.new_scope();
                let trylock = self.arena.new_try_guard(ip, id0(&args[0]), new_scope);
                let params = self.arena.child(trylock, slot::PARAMETERS).unwrap();
                for varg in &ins.var_args {
                    let a = self.arena.new_constant(ip, *varg);
                    self.arena.push(params, a);
                }
                Some(trylock)
            }
        };
        Ok(node)
    }

    // ---- node construction helpers (own the arena borrow) ----------------

    fn mk_binary(&mut self, ip: Ip, precedence: u8, result: Index, left: Value, op: &str, right: Value) -> NodeId {
        let l = self.arena.new_constant(ip, left);
        let r = self.arena.new_constant(ip, right);
        self.arena.new_binary(ip, precedence, result, l, op, r)
    }

    fn mk_unary(&mut self, ip: Ip, precedence: u8, result: Index, op: &str, value: Value) -> NodeId {
        let v = self.arena.new_constant(ip, value);
        self.arena.new_unary(ip, precedence, result, op, v)
    }

    fn mk_copy(&mut self, ip: Ip, result: Index, value: Value) -> NodeId {
        let v = self.arena.new_constant(ip, value);
        self.arena.new_copy(ip, result, v)
    }

    fn mk_cast(&mut self, ip: Ip, result: Index, value: Value, type_name: Index) -> NodeId {
        let v = self.arena.new_constant(ip, value);
        self.arena.new_cast(ip, result, v, type_name)
    }

    fn mk_return(&mut self, ip: Ip, value: Option<Value>) -> NodeId {
        let v = value.map(|val| self.arena.new_constant(ip, val));
        self.arena.new_return(ip, v)
    }

    fn mk_assign_to(&mut self, ip: Ip, destination: NodeId, value: Value) -> NodeId {
        let v = self.arena.new_constant(ip, value);
        self.arena.new_assign(ip, destination, v)
    }

    fn mk_property_access(&mut self, ip: Ip, result: Index, object: Option<Value>, property: Index) -> NodeId {
        let obj = object
            .map(|val| self.arena.new_constant(ip, val))
            .unwrap_or_else(|| self.arena.new_constant(ip, Value::None));
        self.arena.new_property_access(ip, result, obj, property)
    }

    fn mk_array_length(&mut self, ip: Ip, result: Index, object: Value) -> NodeId {
        let obj = self.arena.new_constant(ip, object);
        self.arena.new_array_length(ip, result, obj)
    }

    fn mk_array_access(&mut self, ip: Ip, result: Index, object: Option<Value>, index: Option<Value>) -> NodeId {
        let obj = object
            .map(|val| self.arena.new_constant(ip, val))
            .unwrap_or_else(|| self.arena.new_constant(ip, Value::None));
        let idx = index
            .map(|val| self.arena.new_constant(ip, val))
            .unwrap_or_else(|| self.arena.new_constant(ip, Value::None));
        self.arena.new_array_access(ip, result, obj, idx)
    }

    /// Resolve a method-name index against the PEX table (CallMethod's
    /// `m_Method` in C++ carries its own table pointer; we resolve eagerly).
    fn method_name(&self, index: Index) -> String {
        index.as_string(&self.table).to_string()
    }

    /// Synthetic method names (find/add/...) live in the temp table.
    fn temp_method(&self, name: &str) -> String {
        self.temp_table.find_identifier(name).as_string(&self.temp_table).to_string()
    }

    fn mk_call(
        &mut self,
        ip: Ip,
        result: Index,
        object: Option<Value>,
        method: &str,
        experimental: bool,
        var_args: &[Value],
    ) -> NodeId {
        let obj = object
            .map(|val| self.arena.new_constant(ip, val))
            .unwrap_or_else(|| self.arena.new_constant(ip, Value::None));
        let call = self.arena.new_call_method(ip, result, obj, method, experimental);
        let params = self.arena.child(call, slot::CALL_PARAMETERS).unwrap();
        for varg in var_args {
            let a = self.arena.new_constant(ip, *varg);
            self.arena.push(params, a);
        }
        call
    }

    fn mk_call_parent(&mut self, ip: Ip, result: Index, method: &str, var_args: &[Value]) -> NodeId {
        let parent = self.arena.new_identifier_string(ip, "Parent");
        let call = self.arena.new_call_method(ip, result, parent, method, false);
        let params = self.arena.child(call, slot::CALL_PARAMETERS).unwrap();
        for varg in var_args {
            let a = self.arena.new_constant(ip, *varg);
            self.arena.push(params, a);
        }
        call
    }
}
