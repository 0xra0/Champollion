//! PEX disassembler (.pas output) — port of `AsmCoder`.

use std::collections::BTreeMap;

use pex::debug_info::FunctionInfo;
use pex::debug_info::FunctionType;
use pex::instruction::OpCode;
use pex::object::{Function, Object};
use pex::string_table::StringTable;
use pex::Binary;

/// Writes a PEX binary as Champollion assembly (`.pas`), collecting lines.
pub struct AsmCoder {
    table: StringTable,
    lines: Vec<String>,
}

pub fn disassemble(pex: &Binary) -> Vec<String> {
    let mut coder = AsmCoder { table: pex.string_table.clone(), lines: Vec::new() };
    coder.write_info(pex);
    coder.write_user_flags_ref(pex);
    coder.write_object_table(pex);
    coder.lines
}

impl AsmCoder {
    fn write(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    fn indent(&self, i: i32) -> String {
        "  ".repeat(i.max(0) as usize)
    }

    fn write_info(&mut self, pex: &Binary) {
        let header = &pex.header;
        let debug = &pex.debug_info;
        let fmt_time = |t: i64| -> String {
            if let Some(dt) = chrono::DateTime::from_timestamp(t, 0) {
                dt.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            } else {
                String::new()
            }
        };
        self.write(".info");
        self.write(format!(
            "  .source \"{}\"",
            header.source_file_name
        ));
        if debug.modification_time != 0 {
            self.write(format!(
                "  .modifyTime {} ;{}",
                debug.modification_time,
                fmt_time(debug.modification_time)
            ));
        }
        self.write(format!(
            "  .compileTime {} ;{}",
            header.compilation_time,
            fmt_time(header.compilation_time)
        ));
        self.write(format!("  .user \"{}\"", header.user_name));
        self.write(format!("  .computer \"{}\"", header.computer_name));
        self.write(".endInfo");
    }

    fn write_user_flags_ref(&mut self, pex: &Binary) {
        self.write(".userFlagsRef");
        for flag in &pex.user_flags {
            self.write(format!(
                "  .flag {} {} ;0x{:08X}",
                flag.name.as_string(&self.table),
                flag.flag_index,
                1u32 << flag.flag_index
            ));
        }
        self.write(".endUserFlagsRef");
    }

    fn write_user_flags_line(&mut self, indent: &str, flags: u32, pex: &Binary) {
        let mut stream = format!("{}.userFlags {} ;", indent, flags);
        if flags != 0 {
            for flagref in &pex.user_flags {
                if flags & (1 << flagref.flag_index) != 0 {
                    stream.push_str(flagref.name.as_string(&self.table));
                    stream.push(' ');
                }
            }
        } else {
            stream.push_str("none");
        }
        self.write(stream);
    }

    fn write_object_table(&mut self, pex: &Binary) {
        self.write(".objectTable");
        let objects = pex.objects.clone();
        for object in &objects {
            self.write(format!(
                "  .object {} {}",
                object.name.as_string(&self.table),
                object.parent_class_name.as_string(&self.table)
            ));
            self.write_user_flags_line("    ", object.user_flags, pex);
            self.write(format!(
                "    .docString \"{}\"",
                object.doc_string.as_string(&self.table)
            ));
            self.write(format!(
                "    .autoState {}",
                object.auto_state_name.as_string(&self.table)
            ));
            self.write_variable_table(2, object, pex);
            self.write_property_table(2, object, pex);
            self.write_state_table(2, object, pex);
            self.write("  .endObject");
        }
        self.write(".endObjectTable");
    }

    fn write_variable_table(&mut self, i: i32, object: &Object, pex: &Binary) {
        self.write(format!("{}{}", self.indent(i), ".variableTable"));
        for var in &object.variables {
            self.write(format!(
                "{}  .variable {} {}",
                self.indent(i + 1),
                var.name.as_string(&self.table),
                var.type_name.as_string(&self.table)
            ));
            self.write_user_flags_line(&self.indent(i + 2), var.user_flags, pex);
            self.write(format!(
                "{}  .initialValue {}",
                self.indent(i + 2),
                var.default_value.to_string_resolved(&self.table)
            ));
            self.write(format!("{}  .endVariable", self.indent(i + 1)));
        }
        self.write(format!("{}{}", self.indent(i), ".endVariableTable"));
    }

    fn write_property_table(&mut self, i: i32, object: &Object, pex: &Binary) {
        self.write(format!("{}{}", self.indent(i), ".propertyTable"));
        for property in &object.properties {
            self.write(format!(
                "{}  .property {} {}{}",
                self.indent(i + 1),
                property.name.as_string(&self.table),
                property.type_name.as_string(&self.table),
                if property.has_auto_var() { " auto" } else { "" }
            ));
            self.write_user_flags_line(&self.indent(i + 2), property.user_flags, pex);
            self.write(format!(
                "{}  .docString \"{}\"",
                self.indent(i + 2),
                property.doc_string.as_string(&self.table)
            ));

            if property.has_auto_var() {
                self.write(format!(
                    "{}  .autovar {}",
                    self.indent(i + 2),
                    property.auto_var_name.as_string(&self.table)
                ));
            } else {
                let no_state = self.table.find_identifier("");
                if property.is_readable() {
                    let info = pex.debug_info.get_function_info(
                        object.name,
                        no_state,
                        property.name,
                        FunctionType::Getter,
                    );
                    let func = property.read_function.clone();
                    self.write_function(i + 2, &func, pex, info, "get");
                }
                if property.is_writable() {
                    let info = pex.debug_info.get_function_info(
                        object.name,
                        no_state,
                        property.name,
                        FunctionType::Setter,
                    );
                    let func = property.write_function.clone();
                    self.write_function(i + 2, &func, pex, info, "set");
                }
            }
            self.write(format!("{}  .endProperty", self.indent(i + 1)));
        }
        self.write(format!("{}{}", self.indent(i), ".endPropertyTable"));
    }

    fn write_state_table(&mut self, i: i32, object: &Object, pex: &Binary) {
        self.write(format!("{}{}", self.indent(i), ".stateTable"));
        for state in &object.states {
            self.write(format!(
                "{}  .state {}",
                self.indent(i + 1),
                state.name.as_string(&self.table)
            ));
            for function in &state.functions {
                let info = pex.debug_info.get_function_info(
                    object.name,
                    state.name,
                    function.name,
                    FunctionType::Method,
                );
                self.write_function(i + 2, function, pex, info, "");
            }
            self.write(format!("{}  .endState", self.indent(i + 1)));
        }
        self.write(format!("{}{}", self.indent(i), ".endStateTable"));
    }

    fn write_function(
        &mut self,
        i: i32,
        function: &Function,
        pex: &Binary,
        info: Option<&FunctionInfo>,
        name: &str,
    ) {
        let function_name = if name.is_empty() {
            function.name.as_string(&self.table).to_string()
        } else {
            name.to_string()
        };

        self.write(format!("{}  .function {}", self.indent(i), function_name));
        if let Some(info) = info {
            self.write(format!(
                "{}   ; function type {}",
                self.indent(i + 1),
                info.function_type as u8
            ));
        }
        self.write_user_flags_line(&self.indent(i + 1), function.user_flags, pex);
        self.write(format!(
            "{}  .docString \"{}\"",
            self.indent(i + 1),
            function.doc_string.as_string(&self.table)
        ));
        self.write(format!(
            "{}  .return {}",
            self.indent(i + 1),
            function.return_type_name.as_string(&self.table)
        ));

        self.write(format!("{}  .paramTable", self.indent(i + 1)));
        for param in &function.params {
            self.write(format!(
                "{}    .param {} {}",
                self.indent(i + 2),
                param.name.as_string(&self.table),
                param.type_name.as_string(&self.table)
            ));
        }
        self.write(format!("{}  .endParamTable", self.indent(i + 1)));

        self.write(format!("{}  .localTable", self.indent(i + 1)));
        for local in &function.locals {
            self.write(format!(
                "{}    .local {} {}",
                self.indent(i + 2),
                local.name.as_string(&self.table),
                local.type_name.as_string(&self.table)
            ));
        }
        self.write(format!("{}  .endLocalTable", self.indent(i + 1)));

        self.write(format!("{}  .code", self.indent(i + 1)));
        self.write_code(i + 1, &function.instructions, info);
        self.write(format!("{}  .endCode", self.indent(i + 1)));

        self.write(format!("{}  .endFunction ;{}", self.indent(i), function_name));
    }

    fn write_code(&mut self, i: i32, instructions: &[pex::instruction::Instruction], info: Option<&FunctionInfo>) {
        let mut label: BTreeMap<u32, u32> = BTreeMap::new();
        let mut next_label = 0u32;
        let mut current_line = -1i64;

        // Find jumps and compute label positions.
        for (ip, ins) in instructions.iter().enumerate() {
            let target = match ins.opcode {
                OpCode::Jmp => Some((ip as i64 + ins.args[0].as_integer().unwrap_or(0) as i64) as u32),
                OpCode::Jmpf | OpCode::Jmpt => {
                    Some((ip as i64 + ins.args[1].as_integer().unwrap_or(0) as i64) as u32)
                }
                _ => None,
            };
            if let Some(target) = target {
                label.entry(target).or_insert_with(|| {
                    let l = next_label;
                    next_label += 1;
                    l
                });
            }
        }

        // Write the opcodes.
        for (ip, ins) in instructions.iter().enumerate() {
            let ip = ip as u32;
            if let Some(info) = info {
                if (ip as usize) < info.line_numbers.len()
                    && info.line_numbers[ip as usize] as i64 != current_line
                {
                    current_line = info.line_numbers[ip as usize] as i64;
                    self.write(format!("{}   ; line {}", self.indent(i + 1), current_line));
                }
            }
            if let Some(l) = label.get(&ip) {
                self.write(format!("{}{}_label{}:", self.indent(i), "", l));
            }
            let mut stream = format!("{}   {} ", self.indent(i + 1), ins.opcode_name());
            match ins.opcode {
                OpCode::Jmp => {
                    let target = (ip as i64 + ins.args[0].as_integer().unwrap_or(0) as i64) as u32;
                    stream.push_str(&format!("_label{}", label[&target]));
                }
                OpCode::Jmpf | OpCode::Jmpt => {
                    stream.push_str(&format!(
                        "{} ",
                        ins.args[0].to_string_resolved(&self.table)
                    ));
                    let target = (ip as i64 + ins.args[1].as_integer().unwrap_or(0) as i64) as u32;
                    stream.push_str(&format!("_label{}", label[&target]));
                }
                _ => {
                    for arg in &ins.args {
                        stream.push_str(&format!("{} ", arg.to_string_resolved(&self.table)));
                    }
                    if ins.has_var_args() {
                        for arg in &ins.var_args {
                            stream.push_str(&format!("{} ", arg.to_string_resolved(&self.table)));
                        }
                        stream.push_str(&format!(";{} variable args", ins.var_args.len()));
                    }
                }
            }
            self.write(stream);
        }
        // Write the last label, if one.
        if let Some(l) = label.get(&(instructions.len() as u32)) {
            self.write(format!("{}{}_label{}", self.indent(i), "", l));
        }
    }
}
