//! PEX → PSC writer — port of `PscCoder`.

use crate::decompiler::PscDecompiler;
use crate::error::DecompError;
use crate::event_names::{
    FALLOUT4_EVENT_NAMES_LOWER_CASE, FALLOUT4_NATIVE_CLASSES,
    SKYRIM_EVENT_NAMES_LOWER_CASE, STARFIELD_EVENT_NAMES_LOWER_CASE,
    STARFIELD_NATIVE_CLASSES,
};
use crate::type_names::map_type;
use pex::debug_info::FunctionType;
use pex::instruction::OpCode;
use pex::object::{find_variable_by_name, Function, Object, Property};
use pex::string_table::{caseless_eq, StringTable};
use pex::{Binary, ScriptType};

pub const CHAMPOLLION_VERSION_STRING: &str = "v1.3.2";
pub const WARNING_COMMENT_PREFIX: &str = ";***";

/// Options for the PSC writer.
#[derive(Debug, Clone)]
pub struct PscCoderOptions {
    /// Output assembly instructions as comments.
    pub comment_asm: bool,
    /// Write the PEX header as a block comment.
    pub write_header: bool,
    /// Trace the decompilation to rebuild logs (not ported yet).
    pub trace_decompilation: bool,
    /// Dump the tree during tracing.
    pub dump_tree: bool,
    /// Decompile debug and compiler-generated functions.
    pub write_debug_funcs: bool,
    /// Comment decompiled lines with debug line numbers.
    pub print_debug_line_no: bool,
    /// Directory for decompilation trace logs.
    pub trace_dir: String,
}

impl Default for PscCoderOptions {
    fn default() -> Self {
        PscCoderOptions {
            comment_asm: false,
            write_header: false,
            trace_decompilation: false,
            dump_tree: true,
            write_debug_funcs: false,
            print_debug_line_no: true,
            trace_dir: String::new(),
        }
    }
}

/// Writes a PEX binary as a Papyrus source file, collecting output lines.
pub struct PscCoder {
    pub options: PscCoderOptions,
    /// The binary's string table, bound at the start of `code`.
    table: StringTable,
    lines: Vec<String>,
}

impl PscCoder {
    pub fn new(options: PscCoderOptions) -> Self {
        PscCoder { options, table: StringTable::new(), lines: Vec::new() }
    }

    /// Decompile a full PEX binary; returns the collected lines.
    pub fn code(mut self, pex: &Binary) -> Result<Vec<String>, DecompError> {
        self.table = pex.string_table.clone();
        if self.options.write_header {
            self.write_header(pex);
        }
        for object in &pex.objects {
            self.write_object(object, pex)?;
        }
        Ok(self.lines)
    }

    fn write(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    fn indent(&self, i: i32) -> String {
        "  ".repeat(i.max(0) as usize)
    }

    /// Port of `writeHeader`.
    fn write_header(&mut self, pex: &Binary) {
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
        self.write(format!(
            ";/ Decompiled by Champollion {}",
            CHAMPOLLION_VERSION_STRING
        ));
        self.write(format!(
            "PEX format v{}.{} GameID: {}",
            header.major_version, header.minor_version, header.game_id
        ));
        self.write(format!("Source   : {}", header.source_file_name));
        if debug.modification_time != 0 {
            self.write(format!("Modified : {}", fmt_time(debug.modification_time)));
        }
        self.write(format!("Compiled : {}", fmt_time(header.compilation_time)));
        self.write(format!("User     : {}", header.user_name));
        self.write(format!("Computer : {}", header.computer_name));
        self.write("/;");
    }

    /// Port of `isNativeObject`.
    fn is_native_object(&self, object: &Object, script_type: ScriptType) -> bool {
        let name = object.name.as_string(&self.table);
        let list: &[&str] = match script_type {
            ScriptType::Fallout4Script => FALLOUT4_NATIVE_CLASSES,
            ScriptType::StarfieldScript => STARFIELD_NATIVE_CLASSES,
            _ => return false,
        };
        list.iter().any(|native| caseless_eq(name, native))
    }

    /// Port of `writeObject`.
    fn write_object(&mut self, object: &Object, pex: &Binary) -> Result<(), DecompError> {
        let mut stream = String::new();
        stream.push_str(&format!("ScriptName {}", object.name.as_string(&self.table)));
        if !object.parent_class_name.as_string(&self.table).is_empty() {
            stream.push_str(&format!(
                " Extends {}",
                object.parent_class_name.as_string(&self.table)
            ));
        }

        if self.is_native_object(object, pex.game_type()) {
            stream.push_str(" Native");
        }

        if object.const_flag != 0 {
            stream.push_str(" Const");
        }

        self.write_user_flag_to(&mut stream, object.user_flags, pex);
        self.write(stream);

        { let doc = object.doc_string.as_string(&self.table).to_string();
        self.write_doc_string(0, &doc); }

        if !object.struct_infos.is_empty() {
            self.write("");
            self.write(";-- Structs -----------------------------------------");
            self.write_structs(object, pex)?;
        }

        if !object.variables.is_empty() {
            self.write("");
            self.write(";-- Variables ---------------------------------------");
            self.write_variables(object, pex);
        }

        if !object.guards.is_empty() {
            self.write("");
            self.write(";-- Guards ------------------------------------------");
            self.write(format!(
                "{} WARNING: Guard declaration syntax is EXPERIMENTAL, subject to change",
                WARNING_COMMENT_PREFIX
            ));
            self.write_guards(object);
        }

        if !object.properties.is_empty() {
            self.write("");
            self.write(";-- Properties --------------------------------------");
            self.write_properties(object, pex)?;
        }

        self.write_states(object, pex)?;
        Ok(())
    }

    /// Port of `writeStructs`.
    fn write_structs(&mut self, object: &Object, pex: &Binary) -> Result<(), DecompError> {
        for s_info in &object.struct_infos {
            self.write(format!("Struct {}", s_info.name.as_string(&self.table)));

            let mut found_info = false;
            if !pex.debug_info.struct_orders.is_empty() {
                // With debug info we have the original member order.
                for s_order in &pex.debug_info.struct_orders {
                    if s_order.object_name == object.name && s_order.order_name == s_info.name {
                        if s_order.names.len() == s_info.members.len() {
                            found_info = true;
                            for order_name in &s_order.names {
                                let mut found = false;
                                let members = s_info.members.clone();
                                for member in &members {
                                    if member.name == *order_name {
                                        self.write_struct_member(member, pex);
                                        found = true;
                                        break;
                                    }
                                }
                                if !found {
                                    return Err(DecompError::StructMemberNotFound(
                                        order_name.as_string(&self.table).to_string(),
                                    ));
                                }
                            }
                        } else {
                            // Debug info missing members: fall back to file order.
                            break;
                        }
                    }
                }
            }

            if !found_info {
                let members = s_info.members.clone();
                for member in &members {
                    self.write_struct_member(member, pex);
                }
            }

            self.write("EndStruct");
            self.write("");
        }
        Ok(())
    }

    /// Port of `writeStructMember`.
    fn write_struct_member(&mut self, member: &pex::object::StructMember, pex: &Binary) {
        let mut stream = self.indent(1);
        stream.push_str(&format!(
            "{} {}",
            map_type(member.type_name.as_string(&self.table)),
            member.name.as_string(&self.table)
        ));
        if member.value.value_type() != pex::ValueType::None {
            stream.push_str(&format!(
                " = {}",
                member.value.to_string_resolved(&self.table)
            ));
        }
        self.write_user_flag_to(&mut stream, member.user_flags, pex);
        if member.const_flag != 0 {
            stream.push_str(" Const");
        }
        self.write(stream);
        { let doc = member.doc_string.as_string(&self.table).to_string();
        self.write_doc_string(1, &doc); }
    }

    /// Port of `writeProperties`.
    fn write_properties(&mut self, object: &Object, pex: &Binary) -> Result<(), DecompError> {
        let mut found_info = false;
        if !pex.debug_info.property_groups.is_empty() {
            let mut total_properties = 0usize;
            for prop_group in &pex.debug_info.property_groups {
                if prop_group.object_name == object.name {
                    total_properties += prop_group.names.len();
                }
            }

            if total_properties == object.properties.len() {
                found_info = true;
                let groups = pex.debug_info.property_groups.clone();
                for prop_group in &groups {
                    if prop_group.object_name == object.name {
                        let mut property_indent = 0;
                        if !prop_group.group_name.as_string(&self.table).is_empty() {
                            let mut stream = self.indent(0);
                            stream.push_str(&format!(
                                "Group {}",
                                prop_group.group_name.as_string(&self.table)
                            ));
                            self.write_user_flag_to(&mut stream, prop_group.user_flags, pex);
                            self.write(stream);
                            { let doc = prop_group.doc_string.as_string(&self.table).to_string();
                            self.write_doc_string(0, &doc); }
                            property_indent = 1;
                        }

                        for prop_name in &prop_group.names {
                            let mut found = false;
                            let props = object.properties.clone();
                            for prop in &props {
                                if prop.name == *prop_name {
                                    self.write_property(property_indent, prop, object, pex)?;
                                    found = true;
                                    break;
                                }
                            }
                            if !found {
                                return Err(DecompError::PropertyNotFound(
                                    prop_name.as_string(&self.table).to_string(),
                                ));
                            }
                        }

                        if !prop_group.group_name.as_string(&self.table).is_empty() {
                            self.write("EndGroup");
                            self.write("");
                        }
                    }
                }
            }
        }

        if !found_info {
            let props = object.properties.clone();
            for prop in &props {
                self.write_property(0, prop, object, pex)?;
            }
        }
        Ok(())
    }

    /// Port of `writeProperty`.
    fn write_property(
        &mut self,
        i: i32,
        prop: &Property,
        object: &Object,
        pex: &Binary,
    ) -> Result<(), DecompError> {
        let no_state = self.table.find_identifier("");
        let mut stream = self.indent(i);
        let is_auto_read_only = !prop.has_auto_var()
            && prop.is_readable()
            && !prop.is_writable()
            && prop.read_function.instructions.len() == 1
            && prop.read_function.instructions[0].opcode == OpCode::Return
            && prop.read_function.instructions[0].args.len() == 1
            && prop.read_function.instructions[0].args[0].value_type()
                != pex::ValueType::Identifier;

        stream.push_str(&format!(
            "{} Property {}",
            map_type(prop.type_name.as_string(&self.table)),
            prop.name.as_string(&self.table)
        ));
        if prop.has_auto_var() {
            let var = find_variable_by_name(&object.variables, &self.table, prop.auto_var_name)
                .ok_or(DecompError::AutoVarNotFound)?;
            let initial_value = var.default_value;
            if initial_value.value_type() != pex::ValueType::None {
                stream.push_str(&format!(" = {}", initial_value.to_string_resolved(&self.table)));
            }
            stream.push_str(" Auto");

            // Flags defined on the variable are set on the property.
            self.write_user_flag_to(&mut stream, var.user_flags, pex);
            if var.const_flag != 0 {
                stream.push_str(" Const");
            }
        } else if is_auto_read_only {
            stream.push_str(&format!(
                " = {}",
                prop.read_function.instructions[0].args[0].to_string_resolved(&self.table)
            ));
            stream.push_str(" AutoReadOnly");
        }
        self.write_user_flag_to(&mut stream, prop.user_flags, pex);
        self.write(stream);
        { let doc = prop.doc_string.as_string(&self.table).to_string();
        self.write_doc_string(i, &doc); }

        if !prop.has_auto_var() && !is_auto_read_only {
            if prop.is_readable() {
                let info = pex.debug_info.get_function_info(
                    object.name,
                    no_state,
                    prop.name,
                    FunctionType::Getter,
                );
                let func = prop.read_function.clone();
                self.write_function(i + 1, &func, object, pex, info, "Get")?;
            }
            if prop.is_writable() {
                let info = pex.debug_info.get_function_info(
                    object.name,
                    no_state,
                    prop.name,
                    FunctionType::Setter,
                );
                let func = prop.write_function.clone();
                self.write_function(i + 1, &func, object, pex, info, "Set")?;
            }
            self.write(format!("{}EndProperty", self.indent(i)));
        }
        Ok(())
    }

    /// Port of `writeVariables`.
    fn write_variables(&mut self, object: &Object, pex: &Binary) {
        let vars = object.variables.clone();
        for var in &vars {
            let name = var.name.as_string(&self.table).to_string();
            let compiler_generated = name.len() > 2 && name.starts_with("::");
            let mut stream = self.indent(0);

            if compiler_generated {
                stream.push_str("; ");
            }

            stream.push_str(&format!(
                "{} {}",
                map_type(var.type_name.as_string(&self.table)),
                name
            ));
            let initial_value = var.default_value;
            if initial_value.value_type() != pex::ValueType::None {
                stream.push_str(&format!(" = {}", initial_value.to_string_resolved(&self.table)));
            }
            self.write_user_flag_to(&mut stream, var.user_flags, pex);

            if var.const_flag != 0 {
                stream.push_str(" Const");
            }

            if self.options.comment_asm || !compiler_generated {
                self.write(stream);
            }
        }
    }

    /// Port of `writeGuards`.
    fn write_guards(&mut self, object: &Object) {
        for guard in &object.guards {
            let name = guard.name.as_string(&self.table).to_string();
            self.write(format!("Guard {}", name));
        }
    }

    /// Port of `writeStates`.
    fn write_states(&mut self, object: &Object, pex: &Binary) -> Result<(), DecompError> {
        let states = object.states.clone();
        for state in &states {
            let name = state.name.as_string(&self.table).to_string();
            if name.is_empty() {
                if !state.functions.is_empty() {
                    self.write("");
                    self.write(";-- Functions ---------------------------------------");
                    self.write_functions(0, state, object, pex)?;
                }
            } else {
                self.write("");
                self.write(";-- State -------------------------------------------");
                let mut stream = self.indent(0);

                // The auto state name can be a different index than the state
                // name even when the values match.
                if caseless_eq(
                    state.name.as_string(&self.table),
                    object.auto_state_name.as_string(&self.table),
                ) {
                    stream.push_str("Auto ");
                }
                self.write(format!("{}State {}", stream, name));
                self.write_functions(1, state, object, pex)?;
                self.write(format!("{}EndState", self.indent(0)));
            }
        }
        Ok(())
    }

    /// Port of `writeFunctions`.
    fn write_functions(
        &mut self,
        i: i32,
        state: &pex::object::State,
        object: &Object,
        pex: &Binary,
    ) -> Result<(), DecompError> {
        let funcs = state.functions.clone();
        for func in &funcs {
            self.write("");
            let info = pex.debug_info.get_function_info(
                object.name,
                state.name,
                func.name,
                FunctionType::Method,
            );
            self.write_function(i, func, object, pex, info, "")?;
        }
        Ok(())
    }

    /// Port of `writeFunction`.
    fn write_function(
        &mut self,
        i: i32,
        function: &Function,
        object: &Object,
        pex: &Binary,
        function_info: Option<&pex::debug_info::FunctionInfo>,
        name: &str,
    ) -> Result<(), DecompError> {
        let mut function_name = if name.is_empty() {
            function.name.as_string(&self.table).to_string()
        } else {
            name.to_string()
        };

        let mut is_event = false;

        if function_name.len() > 2 && caseless_eq(&function_name[..2], "on") {
            // Check against the built-in event names for the target game.
            let function_lower = function_name.to_lowercase();
            let events: &[&str] = match pex.game_type() {
                ScriptType::SkyrimScript => SKYRIM_EVENT_NAMES_LOWER_CASE,
                ScriptType::Fallout4Script => FALLOUT4_EVENT_NAMES_LOWER_CASE,
                ScriptType::StarfieldScript => STARFIELD_EVENT_NAMES_LOWER_CASE,
                _ => &[],
            };
            if events.contains(&function_lower.as_str()) {
                is_event = true;
            }
        }

        if function_name.len() > 9 && caseless_eq(&function_name[..9], "::remote_") {
            is_event = true;
            function_name = function_name[9..].to_string();
            if let Some(param) = function.params.first() {
                let idx = param.type_name.as_string(&self.table).len();
                if idx < function_name.len() {
                    let mut bytes = function_name.into_bytes();
                    bytes[idx] = b'.';
                    function_name = String::from_utf8(bytes).unwrap_or_default();
                }
            }
        }

        if self.is_compiler_generated_func(&function_name, object, pex.game_type()) {
            self.write(format!(
                "{}; Skipped compiler generated {}",
                self.indent(i),
                function_name
            ));
            return Ok(());
        }

        let mut stream = self.indent(i);
        if !caseless_eq(function.return_type_name.as_string(&self.table), "none") {
            stream.push_str(&map_type(
                function.return_type_name.as_string(&self.table),
            ));
            stream.push(' ');
        }

        if is_event {
            stream.push_str("Event ");
        } else {
            stream.push_str("Function ");
        }
        stream.push_str(&function_name);
        stream.push('(');

        let mut first = true;
        for param in &function.params {
            if first {
                first = false;
            } else {
                stream.push_str(", ");
            }
            stream.push_str(&format!(
                "{} {}",
                map_type(param.type_name.as_string(&self.table)),
                param.name.as_string(&self.table)
            ));
        }
        stream.push(')');

        if function.is_global() {
            stream.push_str(" Global");
        }

        if function.is_native() {
            stream.push_str(" Native");
            self.write_user_flag_to(&mut stream, function.user_flags, pex);
            self.write(stream);
            { let doc = function.doc_string.as_string(&self.table).to_string();
            self.write_doc_string(i, &doc); }
        } else {
            let decomp = PscDecompiler::new(
                function,
                object,
                function_info,
                self.options.comment_asm,
                self.options.trace_decompilation,
                self.options.dump_tree,
                &self.table,
            )?;

            self.write_function_body(
                i,
                decomp,
                function_name,
                is_event,
                function,
                object,
                pex,
                stream,
            )?;
        }
        Ok(())
    }

    /// The non-native function body: debug fixups, debug line comments and
    /// the EndFunction/EndEvent epilogue.
    #[allow(clippy::too_many_arguments)]
    fn write_function_body(
        &mut self,
        i: i32,
        decomp: PscDecompiler,
        function_name: String,
        is_event: bool,
        function: &Function,
        object: &Object,
        pex: &Binary,
        mut stream: String,
    ) -> Result<(), DecompError> {
        let mut lines = decomp.output.clone();

        if decomp.is_debug_function() {
            // Starfield debug function fixup hacks.
            let mut fixed = false;
            if pex.game_type() == ScriptType::StarfieldScript {
                let obj_name = object.name.as_string(&self.table);
                let temp_re = regex::Regex::new(r"::temp\d+").unwrap();
                if function_name == "warning"
                    || (caseless_eq(obj_name, "ENV_Hazard_ParentScript")
                        && function_name == "GlobalWarning")
                    || (caseless_eq(obj_name, "ENV_AfflictionScript")
                        && function_name == "TraceStats")
                {
                    fixed = true;
                    for line in lines.iter_mut() {
                        if temp_re.is_match(line) {
                            *line = temp_re.replace_all(line, "false").into_owned();
                        }
                    }
                } else if caseless_eq(obj_name, "RobotQuestRunner") {
                    if function_name == "UpdateState" {
                        fixed = true;
                        for line in lines.iter_mut() {
                            if temp_re.is_match(line) {
                                *line = temp_re.replace_all(line, "None").into_owned();
                            }
                        }
                    } else if function_name == "MakeQuestNameSave" {
                        fixed = true;
                        for line in lines.iter_mut() {
                            if temp_re.is_match(line) {
                                *line = temp_re.replace_all(line, "questName").into_owned();
                            }
                        }
                    }
                }
            }
            if fixed {
                self.write(format!(
                    "{}; Fixup hacks for debug-only function: {}",
                    self.indent(i),
                    function_name
                ));
            } else if self.options.write_debug_funcs {
                self.write(format!(
                    "{}; WARNING: possibly inoperative debug function {}",
                    self.indent(i),
                    function_name
                ));
            } else {
                self.write(format!(
                    "{}; Skipped inoperative debug function {}",
                    self.indent(i),
                    function_name
                ));
                return Ok(());
            }
        } else if caseless_eq(&function_name, "GotoState")
            || caseless_eq(&function_name, "GetState")
        {
            // Starfield GotoState/GetState fixup for ScriptObject.
            if caseless_eq(object.name.as_string(&self.table), "ScriptObject") {
                self.write(format!(
                    "{}; Fixup hacks for native ScriptObject::GotoState/GetState",
                    self.indent(i)
                ));
                let state_re = regex::Regex::new(r"::State").unwrap();
                for line in lines.iter_mut() {
                    if line.contains("::State") {
                        *line = state_re.replace_all(line, "__state").into_owned();
                    }
                }
            }
        }

        self.write_user_flag_to(&mut stream, function.user_flags, pex);
        self.write(stream);
        { let doc = function.doc_string.as_string(&self.table).to_string();
            self.write_doc_string(i, &doc); }

        for (index, mut line) in lines.into_iter().enumerate() {
            if self.options.print_debug_line_no {
                if let Some(result) = decomp.line_map.get(&index) {
                    if !result.is_empty() {
                        line.push_str(" ; #DEBUG_LINE_NO:");
                        for (n, ln) in result.iter().enumerate() {
                            if n > 0 {
                                line.push(',');
                            }
                            line.push_str(&ln.to_string());
                        }
                    }
                }
            }
            self.write(format!("{}{}", self.indent(i + 1), line));
        }

        if is_event {
            self.write(format!("{}EndEvent", self.indent(i)));
        } else {
            self.write(format!("{}EndFunction", self.indent(i)));
        }
        Ok(())
    }

    /// Append user flags to an in-progress line (`writeUserFlag`).
    fn write_user_flag_to(&self, stream: &mut String, flags: u32, pex: &Binary) {
        for flag in &pex.user_flags {
            if flags & flag.flag_mask() != 0 {
                stream.push(' ');
                stream.push_str(flag.name.as_string(&self.table));
            }
        }
    }

    /// Port of `writeDocString`.
    fn write_doc_string(&mut self, i: i32, doc: &str) {
        if !doc.is_empty() {
            self.write(format!("{}{{ {} }}", self.indent(i), doc));
        }
    }

    /// Port of `isCompilerGeneratedFunc`.
    fn is_compiler_generated_func(
        &self,
        name: &str,
        object: &Object,
        _script_type: ScriptType,
    ) -> bool {
        const GLOBAL_COMPILER_GENERATED_FUNCS: [&str; 2] = ["getstate", "gotostate"];
        // Do not remove these for the actual ScriptObject base class.
        if caseless_eq(object.name.as_string(&self.table), "ScriptObject") {
            return false;
        }
        let name_lower = name.to_lowercase();
        GLOBAL_COMPILER_GENERATED_FUNCS.contains(&name_lower.as_str())
    }
}
