//! Tree-to-source code generation — port of `PscCodeGenerator`.

use crate::decompiler::PscDecompiler;
use crate::node::{slot, NodeId, NodeKind};
use crate::type_names::map_type;

pub const WARNING_COMMENT_PREFIX: &str = ";***";

/// Visitor state; the decompiler owns the arena and the output buffer.
pub struct GeneratorState {
    result: String,
    level: u8,
    min_ip: i64,
    max_ip: i64,
    experimental_warnings: Vec<String>,
}

impl Default for GeneratorState {
    fn default() -> Self {
        Self::new()
    }
}

impl GeneratorState {
    pub fn new() -> Self {
        GeneratorState {
            result: String::new(),
            level: 0,
            min_ip: -1,
            max_ip: -1,
            experimental_warnings: Vec::new(),
        }
    }

    fn new_line(&mut self, d: &mut PscDecompiler) {
        if !self.experimental_warnings.is_empty() {
            self.result.push_str(&format!(
                " {} WARNING: Experimental syntax, may be incorrect: ",
                WARNING_COMMENT_PREFIX
            ));
            for warn in &self.experimental_warnings {
                self.result.push_str(warn);
                self.result.push(' ');
            }
            self.experimental_warnings.clear();
        }
        let nums = d
            .debug_info
            .line_numbers_for_ip_range(self.min_ip, self.max_ip);
        self.min_ip = -1;
        self.max_ip = -1;
        d.output.push(self.result.clone());
        let line = d.output.len() - 1;
        d.line_map.insert(line, nums);
        self.result.clear();
        for _ in 0..self.level {
            self.result.push_str("  ");
        }
    }

    fn add_ip_range(&mut self, begin: i64, end: i64) {
        if begin <= -1 || end <= -1 {
            return;
        }
        if self.min_ip <= -1 || begin < self.min_ip {
            self.min_ip = begin;
        }
        if self.max_ip <= -1 || end > self.max_ip {
            self.max_ip = end;
        }
    }

    fn reset_ips(&mut self) {
        self.min_ip = -1;
        self.max_ip = -1;
    }

    /// Dispatch on node kind (the C++ virtual `visit`).
    pub fn visit(&mut self, d: &mut PscDecompiler, node: NodeId) {
        match d.arena.kind(node).clone() {
            NodeKind::Scope => self.visit_scope_kind(d, node),
            NodeKind::BinaryOperator { op } => self.visit_binary(d, node, &op),
            NodeKind::UnaryOperator { op } => self.visit_unary(d, node, &op),
            NodeKind::Assign => self.visit_assign(d, node),
            NodeKind::AssignOperator { op } => self.visit_assign_operator(d, node, &op),
            NodeKind::Copy => self.visit_copy(d, node),
            NodeKind::Cast { type_name } => self.visit_cast(d, node, type_name),
            NodeKind::CallMethod { method, experimental } => {
                self.visit_call_method(d, node, method, experimental)
            }
            NodeKind::Params => self.visit_params(d, node),
            NodeKind::Return => self.visit_return(d, node),
            NodeKind::PropertyAccess { property } => self.visit_property_access(d, node, property),
            NodeKind::StructCreate { type_name } => self.visit_struct_create(d, type_name),
            NodeKind::ArrayCreate { type_name } => self.visit_array_create(d, node, type_name),
            NodeKind::ArrayLength => self.visit_array_length(d, node),
            NodeKind::ArrayAccess => self.visit_array_access(d, node),
            NodeKind::Constant { value } => {
                self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
                self.result
                    .push_str(&value.to_string_resolved(&d.table));
            }
            NodeKind::IdentifierString { identifier } => {
                self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
                if identifier == "self" {
                    self.result.push_str("Self");
                } else {
                    self.result.push_str(&identifier);
                }
            }
            NodeKind::While => self.visit_while(d, node),
            NodeKind::IfElse => self.visit_if_else(d, node),
            NodeKind::Declare { type_name } => {
                self.add_ip_range(d.arena.get(node).end, d.arena.get(node).end);
                self.result.push_str(&map_type(type_name.as_string(&d.table)));
                self.result.push(' ');
                let object = d.arena.child(node, slot::OBJECT).unwrap();
                self.visit(d, object);
            }
            NodeKind::GuardStatement => self.visit_guard(d, node, "Guard"),
            NodeKind::TryGuard => self.visit_guard(d, node, "TryGuard"),
            NodeKind::EndGuard => {}
        }
    }

    /// `visit(Scope*)` — also used as the entry point.
    pub fn visit_scope(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.visit_scope_kind(d, node)
    }

    fn visit_scope_kind(&mut self, d: &mut PscDecompiler, node: NodeId) {
        let mut not_first = false;
        let children: Vec<NodeId> = d.arena.nodes[node].children.iter().flatten().copied().collect();
        for statement in children {
            if not_first {
                self.new_line(d);
            } else {
                not_first = true;
            }
            let (begin, end) = (d.arena.get(statement).begin, d.arena.get(statement).end);
            if begin != -1 && end != -1 {
                d.decode_to_asm(self.level, begin as usize, end as usize);
            }
            self.visit(d, statement);
        }
        if d.arena.nodes[node].parent.is_none() {
            self.new_line(d);
        }
    }

    fn visit_binary(&mut self, d: &mut PscDecompiler, node: NodeId, op: &str) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let left = d.arena.child(node, slot::LEFT).unwrap();
        let right = d.arena.child(node, slot::RIGHT).unwrap();
        let precedence = d.arena.get(node).precedence;

        let mut paren_on_left = precedence < d.arena.get(left).precedence;
        if let NodeKind::BinaryOperator { .. } = d.arena.kind(left) {
            let l = left;
            let l_left = d.arena.child(l, slot::LEFT).unwrap();
            let l_right = d.arena.child(l, slot::RIGHT).unwrap();
            if matches!(d.arena.kind(l_left), NodeKind::Cast { .. })
                || matches!(d.arena.kind(l_right), NodeKind::Cast { .. })
            {
                paren_on_left = true;
            }
        }
        let mut paren_on_right = precedence < d.arena.get(right).precedence;
        if let NodeKind::BinaryOperator { .. } = d.arena.kind(right) {
            let r = right;
            let r_left = d.arena.child(r, slot::LEFT).unwrap();
            let r_right = d.arena.child(r, slot::RIGHT).unwrap();
            if matches!(d.arena.kind(r_left), NodeKind::Cast { .. })
                || matches!(d.arena.kind(r_right), NodeKind::Cast { .. })
            {
                paren_on_right = true;
            }
        }

        if paren_on_left {
            self.result.push('(');
        }
        self.visit(d, left);
        if paren_on_left {
            self.result.push(')');
        }
        self.result.push(' ');
        self.result.push_str(op);
        self.result.push(' ');
        if paren_on_right {
            self.result.push('(');
        }
        if op == "is" {
            if let NodeKind::IdentifierString { identifier } = d.arena.kind(right) {
                self.result.push_str(&map_type(identifier));
            } else {
                self.visit(d, right);
            }
        } else {
            self.visit(d, right);
        }
        if paren_on_right {
            self.result.push(')');
        }
    }

    fn visit_unary(&mut self, d: &mut PscDecompiler, node: NodeId, op: &str) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let value = d.arena.child(node, slot::VALUE).unwrap();
        let paren = d.arena.get(node).precedence < d.arena.get(value).precedence;
        self.result.push_str(op);
        if paren {
            self.result.push('(');
        }
        self.visit(d, value);
        if paren {
            self.result.push(')');
        }
    }

    fn visit_assign(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let dest = d.arena.child(node, slot::DESTINATION).unwrap();
        let value = d.arena.child(node, slot::VALUE).unwrap();
        self.visit(d, dest);
        self.result.push_str(" = ");
        self.visit(d, value);
    }

    fn visit_assign_operator(&mut self, d: &mut PscDecompiler, node: NodeId, op: &str) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let dest = d.arena.child(node, slot::DESTINATION).unwrap();
        let value = d.arena.child(node, slot::VALUE).unwrap();
        self.visit(d, dest);
        self.result.push(' ');
        self.result.push_str(op);
        self.result.push(' ');
        self.visit(d, value);
    }

    fn visit_copy(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let value = d.arena.child(node, slot::VALUE).unwrap();
        self.visit(d, value);
    }

    fn visit_cast(&mut self, d: &mut PscDecompiler, node: NodeId, type_name: pex::string_table::Index) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let value = d.arena.child(node, slot::VALUE).unwrap();
        let paren = d.arena.get(node).precedence < d.arena.get(value).precedence
            || matches!(d.arena.kind(value), NodeKind::Cast { .. });
        if paren {
            self.result.push('(');
        }
        self.visit(d, value);
        if paren {
            self.result.push(')');
        }
        self.result.push_str(" as ");
        self.result.push_str(&map_type(type_name.as_string(&d.table)));
    }

    fn visit_call_method(
        &mut self,
        d: &mut PscDecompiler,
        node: NodeId,
        method: String,
        experimental: bool,
    ) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let object = d.arena.child(node, slot::OBJECT).unwrap();
        let params = d.arena.child(node, slot::CALL_PARAMETERS).unwrap();
        let paren = d.arena.get(node).precedence < d.arena.get(object).precedence;
        if paren {
            self.result.push('(');
        }
        if let NodeKind::IdentifierString { identifier } = d.arena.kind(object) {
            self.result.push_str(&map_type(identifier));
        } else {
            self.visit(d, object);
        }
        if paren {
            self.result.push(')');
        }
        self.result.push('.');
        self.result.push_str(&method);
        self.result.push('(');
        self.visit(d, params);
        self.result.push(')');
        if experimental {
            self.experimental_warnings.push(method.clone());
        }
    }

    fn visit_params(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let children: Vec<NodeId> = d.arena.nodes[node].children.iter().flatten().copied().collect();
        let mut not_first = false;
        for param in children {
            if not_first {
                self.result.push_str(", ");
            } else {
                not_first = true;
            }
            self.visit(d, param);
        }
    }

    fn visit_return(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        self.result.push_str("Return ");
        if let Some(value) = d.arena.child(node, slot::VALUE) {
            self.visit(d, value);
        }
    }

    fn visit_property_access(
        &mut self,
        d: &mut PscDecompiler,
        node: NodeId,
        property: pex::string_table::Index,
    ) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let object = d.arena.child(node, slot::OBJECT).unwrap();
        let paren = d.arena.get(node).precedence < d.arena.get(object).precedence;
        if paren {
            self.result.push('(');
        }
        self.visit(d, object);
        if paren {
            self.result.push(')');
        }
        self.result.push('.');
        self.result.push_str(property.as_string(&d.table));
    }

    fn visit_struct_create(&mut self, d: &mut PscDecompiler, type_name: pex::string_table::Index) {
        self.result.push_str("new ");
        self.result.push_str(&map_type(type_name.as_string(&d.table)));
    }

    fn visit_array_create(
        &mut self,
        d: &mut PscDecompiler,
        node: NodeId,
        type_name: pex::string_table::Index,
    ) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let type_str = map_type(type_name.as_string(&d.table));
        self.result.push_str("new ");
        self.result.push_str(&type_str[..type_str.len() - 2]);
        self.result.push('[');
        let index = d.arena.child(node, 0).unwrap();
        self.visit(d, index);
        self.result.push(']');
    }

    fn visit_array_length(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let array = d.arena.child(node, slot::ARRAY).unwrap();
        let paren = d.arena.get(node).precedence < d.arena.get(array).precedence;
        if paren {
            self.result.push('(');
        }
        self.visit(d, array);
        if paren {
            self.result.push(')');
        }
        self.result.push_str(".Length");
    }

    fn visit_array_access(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let array = d.arena.child(node, slot::ARRAY).unwrap();
        let index = d.arena.child(node, slot::INDEX).unwrap();
        let paren = d.arena.get(node).precedence < d.arena.get(array).precedence;
        if paren {
            self.result.push('(');
        }
        self.visit(d, array);
        if paren {
            self.result.push(')');
        }
        self.result.push('[');
        self.visit(d, index);
        self.result.push(']');
    }

    fn visit_while(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.result.push_str("While ");
        let condition = d.arena.child(node, slot::CONDITION).unwrap();
        let body = d.arena.child(node, slot::BODY).unwrap();
        self.visit(d, condition);
        self.level += 1;
        self.new_line(d);
        self.visit(d, body);
        self.level -= 1;
        self.new_line(d);
        if d.arena.children_len(body) != 0 {
            let back = d.arena.children_last(body).unwrap();
            let end = d.arena.get(back).end;
            d.decode_to_asm(self.level, (end + 1) as usize, (end + 1) as usize);
        }
        // EndWhile has no valid debug line numbers.
        self.reset_ips();
        self.result.push_str("EndWhile");
    }

    fn visit_if_else(&mut self, d: &mut PscDecompiler, node: NodeId) {
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).end);
        let condition = d.arena.child(node, slot::CONDITION).unwrap();
        let body = d.arena.child(node, slot::BODY).unwrap();
        let else_node = d.arena.child(node, slot::ELSE).unwrap();
        let else_if = d.arena.child(node, slot::ELSE_IF).unwrap();

        self.result.push_str("If ");
        self.visit(d, condition);
        self.level += 1;
        self.new_line(d);
        self.visit(d, body);
        self.level -= 1;
        self.new_line(d);
        let mut last_body = body;

        let else_if_children: Vec<NodeId> =
            d.arena.nodes[else_if].children.iter().flatten().copied().collect();
        for child in else_if_children {
            let begin = d.arena.get(child).begin;
            let end = d.arena.get(child).end;
            d.decode_to_asm(self.level, (begin - 1) as usize, end as usize);
            let if_condition = d.arena.child(child, slot::CONDITION).unwrap();
            let if_body = d.arena.child(child, slot::BODY).unwrap();
            self.result.push_str("ElseIf ");
            self.visit(d, if_condition);
            self.level += 1;
            self.new_line(d);
            self.visit(d, if_body);
            self.level -= 1;
            self.new_line(d);
            last_body = if_body;
        }
        let last_end = d.arena.get(last_body).end;
        d.decode_to_asm(self.level, (last_end + 1) as usize, (last_end + 1) as usize);
        if d.arena.children_len(else_node) != 0 {
            self.result.push_str("Else");
            self.level += 1;
            // Else has no valid debug line numbers.
            self.reset_ips();
            self.new_line(d);
            self.visit(d, else_node);
            self.level -= 1;
            self.new_line(d);
        }
        // EndIf has no valid debug line numbers.
        self.reset_ips();
        self.result.push_str("EndIf");
    }

    fn visit_guard(&mut self, d: &mut PscDecompiler, node: NodeId, keyword: &str) {
        self.result.push_str(keyword);
        self.result.push(' ');
        self.add_ip_range(d.arena.get(node).begin, d.arena.get(node).begin);
        let params = d.arena.child(node, slot::PARAMETERS).unwrap();
        let body = d.arena.child(node, slot::BODY).unwrap();
        self.visit(d, params);
        self.level += 1;
        // TODO: VERIFY: remove when syntax is verified
        self.experimental_warnings.push(keyword.to_string());
        self.new_line(d);
        self.visit(d, body);
        self.level -= 1;
        self.new_line(d);
        self.result.push_str("EndGuard");
        self.experimental_warnings.push("EndGuard".to_string());
    }
}
