//! Binary PEX file reader — faithful port of `Pex::FileReader`.
//!
//! Reads little-endian (Fallout 4 / Fallout 76 / Starfield) and big-endian
//! (Skyrim) files with identical field order and error behaviour.

use crate::binary::{Binary, ScriptType, UserFlag};
use crate::debug_info::{DebugInfo, FunctionInfo, FunctionType, PropertyGroup, StructOrder};
use crate::error::PexError;
use crate::header::Header;
use crate::instruction::{Instruction, OpCode};
use crate::object::{
    Function, Guard, Guards, Object, Properties, Property, PropertyFlag, State, StructInfo,
    StructInfos, StructMember, TypedName, TypedNames, Variable, Variables, States,
};
use crate::string_table::{Index, StringTable};
use crate::value::{Value, ValueType};

pub const LE_MAGIC_NUMBER: u32 = 0xFA57_C0DE;
pub const BE_MAGIC_NUMBER: u32 = 0xDE_C0_57_FA;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endianness {
    Big,
    Little,
}

/// Streaming reader over a byte slice.
pub struct FileReader<'a> {
    data: &'a [u8],
    pos: usize,
    endianness: Endianness,
    string_table: Option<StringTable>,
}

impl<'a> FileReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        FileReader {
            data,
            pos: 0,
            endianness: Endianness::Little,
            string_table: None,
        }
    }

    /// Read a complete PEX file, mirroring `FileReader::read`.
    pub fn read(mut self) -> Result<Binary, PexError> {
        let mut binary = Binary::new();
        self.read_header(&mut binary.header)?;

        binary.script_type = if self.endianness == Endianness::Big {
            ScriptType::SkyrimScript
        } else {
            match binary.header.game_id {
                4 => ScriptType::StarfieldScript,
                3 => ScriptType::Fallout76Script,
                _ => ScriptType::Fallout4Script,
            }
        };

        self.read_string_table(&mut binary.string_table)?;
        self.string_table = Some(binary.string_table.clone());
        self.read_debug_info(&mut binary.debug_info)?;
        self.read_user_flags(&mut binary.user_flags)?;
        self.read_objects(binary.script_type, &mut binary.objects)?;
        Ok(binary)
    }

    fn read_header(&mut self, header: &mut Header) -> Result<(), PexError> {
        // Read magic as little endian to determine endianness.
        let magic = self.get_u32_raw()?;
        self.endianness = if magic != LE_MAGIC_NUMBER {
            if magic != BE_MAGIC_NUMBER {
                return Err(PexError::InvalidMagic);
            }
            Endianness::Big
        } else {
            Endianness::Little
        };

        header.major_version = self.get_u8()?;
        header.minor_version = self.get_u8()?;
        header.game_id = self.get_u16()?;
        header.compilation_time = self.get_time()?;
        header.source_file_name = self.get_string()?;
        header.user_name = self.get_string()?;
        header.computer_name = self.get_string()?;
        Ok(())
    }

    fn read_string_table(&mut self, table: &mut StringTable) -> Result<(), PexError> {
        let len = self.get_u16()?;
        for _ in 0..len {
            table.push_back(self.get_string()?);
        }
        Ok(())
    }

    fn read_debug_info(&mut self, debug_info: &mut DebugInfo) -> Result<(), PexError> {
        let has_debug_info = self.get_u8()?;
        if has_debug_info != 0 {
            debug_info.modification_time = self.get_time()?;

            let function_count = self.get_u16()?;
            for _ in 0..function_count {
                let object_name = self.get_string_index()?;
                let state_name = self.get_string_index()?;
                let function_name = self.get_string_index()?;
                let function_type =
                    FunctionType::from_u8(self.get_u8()?).unwrap_or(FunctionType::Method);
                let instruction_count = self.get_u16()?;
                debug_info.function_infos.push(FunctionInfo {
                    object_name,
                    state_name,
                    function_name,
                    function_type,
                    line_numbers: (0..instruction_count)
                        .map(|_| self.get_u16())
                        .collect::<Result<Vec<_>, _>>()?,
                });
            }

            // Skyrim scripts do not have the following info.
            if self.endianness == Endianness::Big {
                return Ok(());
            }

            let group_count = self.get_u16()?;
            for _ in 0..group_count {
                let object_name = self.get_string_index()?;
                let group_name = self.get_string_index()?;
                let doc_string = self.get_string_index()?;
                let user_flags = self.get_u32()?;
                let name_count = self.get_u16()?;
                debug_info.property_groups.push(PropertyGroup {
                    object_name,
                    group_name,
                    doc_string,
                    user_flags,
                    names: (0..name_count)
                        .map(|_| self.get_string_index())
                        .collect::<Result<Vec<_>, _>>()?,
                });
            }

            let order_count = self.get_u16()?;
            for _ in 0..order_count {
                let object_name = self.get_string_index()?;
                let order_name = self.get_string_index()?;
                let name_count = self.get_u16()?;
                debug_info.struct_orders.push(StructOrder {
                    object_name,
                    order_name,
                    names: (0..name_count)
                        .map(|_| self.get_string_index())
                        .collect::<Result<Vec<_>, _>>()?,
                });
            }
        }
        Ok(())
    }

    fn read_user_flags(&mut self, user_flags: &mut Vec<UserFlag>) -> Result<(), PexError> {
        let count = self.get_u16()?;
        for _ in 0..count {
            user_flags.push(UserFlag {
                name: self.get_string_index()?,
                flag_index: self.get_u8()?,
            });
        }
        Ok(())
    }

    fn read_objects(
        &mut self,
        script_type: ScriptType,
        objects: &mut crate::object::Objects,
    ) -> Result<(), PexError> {
        let count = self.get_u16()?;
        for _ in 0..count {
            let name = self.get_string_index()?;
            let _unused = self.get_u32()?;
            let parent_class_name = self.get_string_index()?;
            let doc_string = self.get_string_index()?;
            // Skyrim scripts do not have this info.
            let const_flag = if self.endianness == Endianness::Little {
                self.get_u8()?
            } else {
                0
            };
            let user_flags = self.get_u32()?;
            let auto_state_name = self.get_string_index()?;
            // Skyrim scripts do not have this info.
            let mut struct_infos = StructInfos::new();
            if self.endianness == Endianness::Little {
                self.read_struct_infos(&mut struct_infos)?;
            }
            let mut variables = Variables::new();
            self.read_variables(&mut variables)?;
            let mut guards = Guards::new();
            if script_type == ScriptType::StarfieldScript {
                self.read_guards(&mut guards)?;
            }
            let mut properties = Properties::new();
            self.read_properties(&mut properties)?;
            let mut states = States::new();
            self.read_states(&mut states)?;
            objects.push(Object {
                name,
                parent_class_name,
                doc_string,
                const_flag,
                user_flags,
                auto_state_name,
                struct_infos,
                variables,
                properties,
                states,
                guards,
            });
        }
        Ok(())
    }

    fn read_struct_infos(&mut self, struct_infos: &mut Vec<StructInfo>) -> Result<(), PexError> {
        let info_count = self.get_u16()?;
        for _ in 0..info_count {
            let name = self.get_string_index()?;
            let member_count = self.get_u16()?;
            let mut members = Vec::with_capacity(member_count as usize);
            for _ in 0..member_count {
                members.push(StructMember {
                    name: self.get_string_index()?,
                    type_name: self.get_string_index()?,
                    user_flags: self.get_u32()?,
                    value: self.get_value()?,
                    const_flag: self.get_u8()?,
                    doc_string: self.get_string_index()?,
                });
            }
            struct_infos.push(StructInfo { name, members });
        }
        Ok(())
    }

    fn read_variables(&mut self, variables: &mut Vec<Variable>) -> Result<(), PexError> {
        let variable_count = self.get_u16()?;
        for _ in 0..variable_count {
            let name = self.get_string_index()?;
            let type_name = self.get_string_index()?;
            let user_flags = self.get_u32()?;
            let default_value = self.get_value()?;
            // Skyrim scripts do not have this info.
            let const_flag = if self.endianness == Endianness::Little {
                self.get_u8()?
            } else {
                0
            };
            variables.push(Variable { name, type_name, user_flags, default_value, const_flag });
        }
        Ok(())
    }

    fn read_properties(&mut self, properties: &mut Vec<Property>) -> Result<(), PexError> {
        let property_count = self.get_u16()?;
        for _ in 0..property_count {
            let name = self.get_string_index()?;
            let type_name = self.get_string_index()?;
            let doc_string = self.get_string_index()?;
            let user_flags = self.get_u32()?;
            let flags = PropertyFlag(self.get_u8()?);
            let (auto_var_name, read_function, write_function) = if flags.contains(PropertyFlag::AUTOVAR) {
                (self.get_string_index()?, Function::default(), Function::default())
            } else {
                let read_function = if flags.contains(PropertyFlag::READ) {
                    self.read_function()?
                } else {
                    Function::default()
                };
                let write_function = if flags.contains(PropertyFlag::WRITE) {
                    self.read_function()?
                } else {
                    Function::default()
                };
                (Index::default(), read_function, write_function)
            };
            properties.push(Property {
                name,
                type_name,
                doc_string,
                user_flags,
                flags,
                auto_var_name,
                read_function,
                write_function,
            });
        }
        Ok(())
    }

    fn read_states(&mut self, states: &mut Vec<State>) -> Result<(), PexError> {
        let state_count = self.get_u16()?;
        for _ in 0..state_count {
            let name = self.get_string_index()?;
            let function_count = self.get_u16()?;
            let mut functions = Vec::with_capacity(function_count as usize);
            for _ in 0..function_count {
                let fname = self.get_string_index()?;
                let mut f = self.read_named_function()?;
                f.name = fname;
                functions.push(f);
            }
            states.push(State { name, functions });
        }
        Ok(())
    }

    fn read_guards(&mut self, guards: &mut Vec<Guard>) -> Result<(), PexError> {
        let guard_count = self.get_u16()?;
        for _ in 0..guard_count {
            guards.push(Guard { name: self.get_string_index()? });
        }
        Ok(())
    }

    fn read_function(&mut self) -> Result<Function, PexError> {
        self.read_named_function()
    }

    /// Reads a function signature and body (the C++ `fill_function`).
    fn read_named_function(&mut self) -> Result<Function, PexError> {
        let return_type_name = self.get_string_index()?;
        let doc_string = self.get_string_index()?;
        let user_flags = self.get_u32()?;
        let flags = self.get_u8()?;
        let param_count = self.get_u16()?;
        let params = self.read_typed_names(param_count)?;
        let local_count = self.get_u16()?;
        let locals = self.read_typed_names(local_count)?;
        let mut instructions = Vec::new();
        self.read_instructions(&mut instructions)?;
        Ok(Function {
            name: Index::default(),
            return_type_name,
            doc_string,
            user_flags,
            flags,
            params,
            locals,
            instructions,
        })
    }

    fn read_typed_names(&mut self, count: u16) -> Result<TypedNames, PexError> {
        (0..count)
            .map(|_| {
                Ok(TypedName {
                    name: self.get_string_index()?,
                    type_name: self.get_string_index()?,
                })
            })
            .collect()
    }

    fn read_instructions(
        &mut self,
        instructions: &mut Vec<Instruction>,
    ) -> Result<(), PexError> {
        let instruction_count = self.get_u16()?;
        for _ in 0..instruction_count {
            let opcode_byte = self.get_u8()?;
            let opcode = OpCode::from_u8(opcode_byte)
                .ok_or(PexError::InvalidOpcode(opcode_byte))?;
            let mut instruction = Instruction::new(opcode);
            for _ in 0..instruction.opcode_arg_count() {
                instruction.args.push(self.get_value()?);
            }
            if instruction.has_var_args() {
                let argcount = self.get_value()?;
                let count = match argcount {
                    Value::Integer(n) => n,
                    _ => return Err(PexError::InvalidVarArgs),
                };
                for _ in 0..count.max(0) {
                    instruction.var_args.push(self.get_value()?);
                }
            }
            instructions.push(instruction);
        }
        Ok(())
    }

    // ---- primitive reads -------------------------------------------------

    fn get_u8(&mut self) -> Result<u8, PexError> {
        if self.pos >= self.data.len() {
            return Err(PexError::Read);
        }
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn get_bytes(&mut self, n: usize) -> Result<&'a [u8], PexError> {
        if self.pos + n > self.data.len() {
            return Err(PexError::Read);
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn get_u16(&mut self) -> Result<u16, PexError> {
        let b = self.get_bytes(2)?;
        let v = u16::from_le_bytes([b[0], b[1]]);
        Ok(if self.endianness == Endianness::Big {
            v.swap_bytes()
        } else {
            v
        })
    }

    /// `get_u32` with the `le_override` behaviour: used for the magic number,
    /// which is read raw regardless of the (yet unknown) endianness.
    fn get_u32_raw(&mut self) -> Result<u32, PexError> {
        let b = self.get_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn get_u32(&mut self) -> Result<u32, PexError> {
        let b = self.get_bytes(4)?;
        let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        Ok(if self.endianness == Endianness::Big {
            v.swap_bytes()
        } else {
            v
        })
    }

    fn get_string_index(&mut self) -> Result<Index, PexError> {
        let index = self.get_u16()?;
        let table = self
            .string_table
            .as_ref()
            .ok_or(PexError::InvalidStringIndex)?;
        if index as usize >= table.len() {
            return Err(PexError::InvalidStringIndex);
        }
        table.get(index)
    }

    fn get_time(&mut self) -> Result<i64, PexError> {
        let b = self.get_bytes(8)?;
        let v = i64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        Ok(if self.endianness == Endianness::Big {
            v.swap_bytes()
        } else {
            v
        })
    }

    fn get_string(&mut self) -> Result<String, PexError> {
        let len = self.get_u16()? as usize;
        let bytes = self.get_bytes(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn get_value(&mut self) -> Result<Value, PexError> {
        let value_type = self.get_u8()?;
        let vtype =
            ValueType::from_u8(value_type).ok_or(PexError::InvalidValueType(value_type))?;
        Ok(match vtype {
            ValueType::None => Value::None,
            ValueType::Identifier => Value::Identifier(self.get_string_index()?),
            ValueType::String => Value::String(self.get_string_index()?),
            ValueType::Integer => Value::Integer(self.get_u32()? as i32),
            ValueType::Float => {
                let bits = self.get_u32()?;
                let f = f32::from_bits(if self.endianness == Endianness::Big {
                    bits.swap_bytes()
                } else {
                    bits
                });
                Value::Float(f)
            }
            ValueType::Bool => Value::Bool(self.get_u8()? != 0),
        })
    }
}

/// Read a PEX file from disk.
pub fn read_file(path: &std::path::Path) -> Result<Binary, PexError> {
    let data = std::fs::read(path).map_err(PexError::Io)?;
    FileReader::new(&data).read()
}
