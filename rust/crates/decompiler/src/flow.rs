//! Flow reconstruction passes — port of `rebuildExpression`,
//! `rebuildBooleanOperators` and `rebuildControlFlow`.

use crate::node::BLOCK_END;
use crate::construct::collect_kind;
use crate::decompiler::PscDecompiler;
use crate::error::DecompError;
use crate::node::{prec, slot, Arena, NodeId, NodeKind};
use pex::string_table::Index;
use pex::Value;

impl<'a> PscDecompiler<'a> {
    /// `rebuildExpressionsInBlocks`.
    pub fn rebuild_expressions_in_blocks(&mut self) {
        let keys: Vec<usize> = self.block_map.keys().copied().collect();
        for key in keys {
            let bi = self.block_map[&key];
            let scope = self.blocks[bi].scope;
            self.rebuild_expression(scope);
        }
    }

    /// `rebuildExpression` — propagate each expression's result into the
    /// statement that uses it, so temporary variables disappear.
    pub fn rebuild_expression(&mut self, scope: NodeId) -> Result<(), DecompError> {
        let mut i = 0usize;
        let mut guard = 0usize;
        loop {
            guard += 1;
            if guard > 100_000 {
                eprintln!("HANG: rebuild_expression scope={} len={}", scope, self.arena.nodes[scope].children.len());
                return Err(DecompError::ControlFlow("rebuild_expression loop".into()));
            }
            let children: Vec<NodeId> = self.arena.nodes[scope]
                .children
                .iter()
                .flatten()
                .copied()
                .collect();
            if i >= children.len() {
                return Ok(());
            }
            let cur = children[i];
            let has_next = i + 1 < children.len();
            let table = &self.table;
            if !self.arena.is_final(cur, table) && has_next {
                let use_node = children[i + 1];
                let result = self.arena.get(cur).result;
                // Find Constant nodes in `use_node` whose identifier equals
                // the result of the current expression.
                let mut matches: Vec<NodeId> = Vec::new();
                let mut pred = |arena: &Arena, id: NodeId| match arena.kind(id) {
                    NodeKind::Constant { value } => *value == Value::Identifier(result),
                    _ => false,
                };
                collect_kind(&self.arena, use_node, &mut pred, &mut matches);
                match matches.len() {
                    0 => i += 1,
                    1 => {
                        // Replace the constant with the expression node; the
                        // expression leaves the scope, so restart from the top.
                        let target = matches[0];
                        let parent = self.arena.nodes[target].parent.unwrap();
                        self.arena.replace_child(parent, target, cur);
                        i = 0;
                    }
                    _ => {
                        let funcname = self.function_name_or_unknown();
                        let ip = self.arena.get(use_node).begin;
                        return Err(DecompError::RebuildExpression { funcname, ip });
                    }
                }
            } else {
                i += 1;
            }
        }
    }

    pub(crate) fn function_name_or_unknown(&self) -> String {
        if self.function.name != Index::default() {
            self.function.name.as_string(&self.table).to_string()
        } else {
            "unknown function".to_string()
        }
    }

    /// `rebuildBooleanOperators` — detect the `&&` / `||` patterns produced
    /// by the Papyrus compiler and merge the conditional blocks.
    pub fn rebuild_boolean_operators(
        &mut self,
        start_block: usize,
        end_block: usize,
    ) -> Result<(), DecompError> {
        let mut it_key = start_block;
        let mut guard = 0usize;
        while it_key != end_block {
            guard += 1;
            if guard > 200_000 {
                eprintln!("HANG: rebuild_boolean_operators start={} end={} it={}", start_block, end_block, it_key);
                return Err(DecompError::ControlFlow("boolean loop".into()));
            }
            if !self.block_map.contains_key(&it_key) {
                break;
            }
            let source_idx = self.block_map[&it_key];
            let mut advance = 1usize;

            let (is_cond, scope_len) = {
                let s = &self.blocks[source_idx];
                (s.is_conditional(), self.arena.children_len(s.scope))
            };

            if is_cond && scope_len != 0 {
                let scope = self.blocks[source_idx].scope;
                let back = self.arena.children_last(scope).unwrap();
                let mut result = self.arena.get(back).result;

                if let NodeKind::Assign = self.arena.kind(back) {
                    let dest = self.arena.child(back, slot::DESTINATION).unwrap();
                    if let NodeKind::Constant { value } = self.arena.kind(dest) {
                        if let Value::Identifier(id) = *value {
                            result = id;
                        }
                    }
                }

                let condition = self.blocks[source_idx].condition;
                if condition == result {
                    let (end, on_true, on_false) = {
                        let s = &self.blocks[source_idx];
                        (s.end, s.next, s.on_false)
                    };
                    let mut maybe_and = on_true == end + 1;
                    let mut maybe_or = on_false == end + 1;
                    debug_assert!(!(maybe_and && maybe_or));

                    let next = if maybe_and { on_true } else { on_false };
                    let jumpnext = if maybe_and { on_false } else { on_true };

                    // Debug info heuristic: only squeeze statements that were
                    // on the same (or the immediately following) source line.
                    if !self.debug_info.line_numbers.is_empty()
                        && next != BLOCK_END
                        && self.block_map.contains_key(&next)
                        && self.blocks[self.block_map[&next]].end != BLOCK_END
                    {
                        let next_idx = self.block_map[&next];
                        let source_lines = self.debug_info.line_numbers_for_ip_range(
                            self.arena.get(back).begin,
                            self.arena.get(back).end,
                        );
                        let next_scope = self.blocks[next_idx].scope;
                        let next_node = self
                            .arena
                            .children_first(next_scope)
                            .unwrap_or(next_scope);
                        let next_lines = self.debug_info.line_numbers_for_ip_range(
                            self.arena.get(next_node).begin,
                            self.arena.get(next_node).end,
                        );
                        if !source_lines.is_empty() && !next_lines.is_empty() {
                            let last = *source_lines.last().unwrap();
                            let first = *next_lines.first().unwrap();
                            if last != first {
                                if first as i64 - last as i64 == 1 {
                                    if let NodeKind::Assign = self.arena.kind(next_node) {
                                        maybe_and = false;
                                        maybe_or = false;
                                    }
                                } else {
                                    maybe_and = false;
                                    maybe_or = false;
                                }
                            }
                        }
                    }

                    if maybe_and {
                        self.rebuild_boolean_operators(on_true, on_false)?;
                        let on_true_idx = self.block_map[&on_true];
                        let on_false_idx = self.block_map[&on_false];
                        let on_true_scope = self.blocks[on_true_idx].scope;
                        if self.arena.children_len(on_true_scope) == 1 {
                            let on_true_back = self.arena.children_last(on_true_scope).unwrap();
                            let mut and_result = self.arena.get(on_true_back).result;
                            let source_back_is_assign =
                                matches!(self.arena.kind(back), NodeKind::Assign);
                            if let NodeKind::Assign = self.arena.kind(on_true_back) {
                                if source_back_is_assign {
                                    let dest =
                                        self.arena.child(on_true_back, slot::DESTINATION).unwrap();
                                    if let NodeKind::Constant { value } = self.arena.kind(dest) {
                                        if let Value::Identifier(id) = *value {
                                            and_result = id;
                                            if self.arena.children_len(on_true_scope) == 1
                                                && and_result == condition
                                            {
                                                let val = self
                                                    .arena
                                                    .child(on_true_back, slot::VALUE)
                                                    .unwrap();
                                                self.arena.remove_child(on_true_scope, on_true_back);
                                                self.arena.push(on_true_scope, val);
                                            }
                                        }
                                    }
                                }
                            }

                            if self.arena.children_len(on_true_scope) == 1
                                && and_result == condition
                            {
                                let left = self.arena.children_last(scope).unwrap();
                                let mut leftval = left;
                                let mut fixassign = false;
                                if let NodeKind::Assign = self.arena.kind(left) {
                                    leftval = self.arena.child(left, slot::VALUE).unwrap();
                                    fixassign = true;
                                } else {
                                    self.arena.remove_child(scope, left);
                                }

                                let right = self.arena.children_first(on_true_scope).unwrap();
                                self.arena.remove_child(on_true_scope, right);

                                let and_op = self.arena.new_binary(
                                    -1,
                                    prec::AND_AND,
                                    condition,
                                    leftval,
                                    "&&",
                                    right,
                                );
                                if fixassign {
                                    self.arena.set_child_slot(left, slot::VALUE, Some(and_op));
                                    self.arena.nodes[and_op].parent = Some(left);
                                } else {
                                    self.arena.push(scope, and_op);
                                }
                                // Remove the true block now the expression is
                                // rebuilt, and merge the false block.
                                self.block_map.remove(&self.blocks[on_true_idx].begin);
                                self.arena
                                    .merge_children(scope, self.blocks[on_false_idx].scope);
                                self.rebuild_expression(scope);
                                let on_false_end = self.blocks[on_false_idx].end;
                                if on_false_end != BLOCK_END {
                                    let of = &self.blocks[on_false_idx];
                                    let (cond, nxt, onf, ofb) =
                                        (of.condition, of.next, of.on_false, of.begin);
                                    let s = &mut self.blocks[source_idx];
                                    s.end = on_false_end;
                                    s.condition = cond;
                                    s.next = nxt;
                                    s.on_false = onf;
                                    self.block_map.remove(&ofb);
                                    advance = 0;
                                } else {
                                    let of = &self.blocks[on_false_idx];
                                    let (end2, cond) = (of.begin, of.condition);
                                    let s = &mut self.blocks[source_idx];
                                    s.end = end2;
                                    s.condition = cond;
                                    s.next = end2;
                                    s.on_false = end2;
                                }
                            }
                        }
                        it_key = self.blocks[source_idx].begin;
                    } else if maybe_or {
                        self.rebuild_boolean_operators(on_false, on_true)?;
                        let on_true_idx = self.block_map[&on_true];
                        let on_false_idx = self.block_map[&on_false];
                        let on_false_scope = self.blocks[on_false_idx].scope;
                        let mut merged = false;
                        if self.arena.children_len(on_false_scope) >= 1 {
                            let on_false_back = self.arena.children_last(on_false_scope).unwrap();
                            let mut or_result = self.arena.get(on_false_back).result;
                            if let NodeKind::Assign = self.arena.kind(on_false_back) {
                                let dest =
                                    self.arena.child(on_false_back, slot::DESTINATION).unwrap();
                                if let NodeKind::Constant { value } = self.arena.kind(dest) {
                                    if let Value::Identifier(id) = *value {
                                        or_result = id;
                                        if self.arena.children_len(on_false_scope) == 1
                                            && or_result == condition
                                        {
                                            let val = self
                                                .arena
                                                .child(on_false_back, slot::VALUE)
                                                .unwrap();
                                            self.arena.remove_child(on_false_scope, on_false_back);
                                            self.arena.push(on_false_scope, val);
                                        }
                                    }
                                }
                            }

                            if self.arena.children_len(on_false_scope) == 1
                                && or_result == condition
                            {
                                let left = self.arena.children_last(scope).unwrap();
                                let mut leftval = left;
                                let mut fixassign = false;
                                if let NodeKind::Assign = self.arena.kind(left) {
                                    leftval = self.arena.child(left, slot::VALUE).unwrap();
                                    fixassign = true;
                                } else {
                                    self.arena.remove_child(scope, left);
                                }

                                let right = self.arena.children_first(on_false_scope).unwrap();
                                self.arena.remove_child(on_false_scope, right);

                                let or_op = self.arena.new_binary(
                                    -1,
                                    prec::OR_OR,
                                    condition,
                                    leftval,
                                    "||",
                                    right,
                                );
                                if fixassign {
                                    self.arena.set_child_slot(left, slot::VALUE, Some(or_op));
                                    self.arena.nodes[or_op].parent = Some(left);
                                } else {
                                    self.arena.push(scope, or_op);
                                }
                                // Remove the false block and merge the true one.
                                merged = true;
                                self.block_map.remove(&self.blocks[on_false_idx].begin);
                                self.arena
                                    .merge_children(scope, self.blocks[on_true_idx].scope);
                                self.rebuild_expression(scope);
                                let on_true_end = self.blocks[on_true_idx].end;
                                if on_true_end != BLOCK_END {
                                    let ot = &self.blocks[on_true_idx];
                                    let (cond, nxt, onf, otb) =
                                        (ot.condition, ot.next, ot.on_false, ot.begin);
                                    let s = &mut self.blocks[source_idx];
                                    s.end = on_true_end;
                                    s.condition = cond;
                                    s.next = nxt;
                                    s.on_false = onf;
                                    self.block_map.remove(&otb);
                                    advance = 0;
                                } else {
                                    let ot = &self.blocks[on_true_idx];
                                    let (end2, cond) = (ot.begin, ot.condition);
                                    let s = &mut self.blocks[source_idx];
                                    s.end = end2;
                                    s.condition = cond;
                                    s.next = end2;
                                    s.on_false = end2;
                                }
                            }
                        }
                        it_key = self.blocks[source_idx].begin;
                        // C++ sets advance = 0 unconditionally here; when the
                        // merge does not apply this re-processes the same block
                        // forever, so only stall when something merged.
                        advance = if merged { 0 } else { 1 };
                    }
                }
            }

            if advance == 0 {
                // `it` was repositioned above (or stays put).
            } else {
                match self.block_map.range(it_key + 1..).next() {
                    Some((&next_key, _)) => it_key = next_key,
                    None => break,
                }
            }
        }
        Ok(())
    }

    /// `rebuildControlFlow` — detect `if` / `while` patterns and rebuild the
    /// statement tree between two block boundaries.
    pub fn rebuild_control_flow(
        &mut self,
        start_block: usize,
        end_block: usize,
    ) -> Result<NodeId, DecompError> {
        if end_block < start_block {
            return Err(DecompError::ControlFlow(self.function_name_or_unknown()));
        }
        let result = self.arena.new_scope();
        let mut it_key = start_block;
        let mut guard = 0usize;
        let mut guard = 0usize;
        while it_key != end_block {
            guard += 1;
            if guard > 200_000 {
                eprintln!("HANG: rebuild_boolean_operators start={} end={} it={}", start_block, end_block, it_key);
                return Err(DecompError::ControlFlow("boolean loop".into()));
            }
            if !self.block_map.contains_key(&it_key) {
                break;
            }
            let current = it_key;
            let source_idx = self.block_map[&it_key];
            let mut advance = 1usize;

            if self.blocks[source_idx].is_conditional() {
                let mut exit = self.blocks[source_idx].on_false;
                let mut before_exit = self.find_block_for_instruction(exit - 1);
                if before_exit == BLOCK_END {
                    return Err(DecompError::ControlFlow(self.function_name_or_unknown()));
                }
                let mut condition = self
                    .arena
                    .new_constant(-1, Value::Identifier(self.blocks[source_idx].condition));

                if self.block_map[&before_exit] == source_idx {
                    debug_assert!(self.blocks[source_idx].on_false < self.blocks[source_idx].next);
                    // Negate the condition and swap the branches.
                    condition = self.arena.new_unary(
                        -1,
                        10,
                        self.blocks[source_idx].condition,
                        "!",
                        condition,
                    );
                    let (old_next, old_on_false) = {
                        let s = &mut self.blocks[source_idx];
                        let n = s.next;
                        let f = s.on_false;
                        s.next = f;
                        s.on_false = n;
                        (n, f)
                    };
                    let _ = (old_next, old_on_false);
                    exit = self.blocks[source_idx].on_false;
                    before_exit = self.find_block_for_instruction(exit - 1);
                }
                let last_idx = self.block_map[&before_exit];

                let last_is_cond = self.blocks[last_idx].is_conditional();
                let last_next = self.blocks[last_idx].next;
                if !last_is_cond && last_next == current {
                    // while loop
                    let while_start = self.blocks[source_idx].next;
                    let while_end = self.blocks[source_idx].on_false;
                    self.arena.merge_children(result, self.blocks[source_idx].scope);
                    let while_body = self.rebuild_control_flow(while_start, while_end)?;
                    let while_node = self.arena.new_while(-1, condition, while_body);
                    self.arena.push(result, while_node);
                    advance = 0;
                    it_key = while_end;
                } else if !last_is_cond {
                    if last_next == exit {
                        // Simple if
                        let if_start = self.blocks[source_idx].next;
                        let if_end = self.blocks[source_idx].on_false;
                        self.arena.merge_children(result, self.blocks[source_idx].scope);
                        let if_body = self.rebuild_control_flow(if_start, if_end)?;
                        let if_node = self.arena.new_if_else(-1, condition, if_body, None);
                        self.arena.push(result, if_node);
                        advance = 0;
                        it_key = if_end;
                    } else {
                        // if-else statement
                        let if_start = self.blocks[source_idx].next;
                        let else_start = self.blocks[source_idx].on_false;
                        let end_else = last_next;
                        self.arena.merge_children(result, self.blocks[source_idx].scope);
                        let if_body = self.rebuild_control_flow(if_start, else_start)?;
                        let else_body = self.rebuild_control_flow(else_start, end_else)?;
                        let if_node =
                            self.arena.new_if_else(-1, condition, if_body, Some(else_body));
                        self.arena.push(result, if_node);
                        advance = 0;
                        it_key = end_else;
                    }
                }
            } else {
                // On unconditional flow, merge the current block statements
                // into the result scope.
                self.arena.merge_children(result, self.blocks[source_idx].scope);
            }

            if advance == 0 {
                // it_key was repositioned above.
            } else {
                match self.block_map.range(it_key + 1..).next() {
                    Some((&next_key, _)) => it_key = next_key,
                    None => break,
                }
            }
        }
        self.rebuild_expression(result);
        Ok(result)
    }

    /// `findScopeForVariable` — lowest common scope of a variable's uses.
    pub fn find_scope_for_variable(&self, var: Index, scope: NodeId) -> NodeId {
        let mut result = scope;
        let mut references: Vec<NodeId> = Vec::new();
        let mut pred = |arena: &Arena, id: NodeId| match arena.kind(id) {
            NodeKind::Constant { value } => *value == Value::Identifier(var),
            _ => false,
        };
        collect_kind(&self.arena, scope, &mut pred, &mut references);

        if !references.is_empty() {
            // Scope hierarchy of the first reference, outermost first.
            let mut common_scopes: Vec<NodeId> = Vec::new();
            let mut node = references[0];
            loop {
                if matches!(self.arena.kind(node), NodeKind::Scope) {
                    common_scopes.insert(0, node);
                }
                match self.arena.nodes[node].parent {
                    Some(p) => node = p,
                    None => break,
                }
            }

            // Narrow to the common scope of every remaining reference.
            for &reference in &references[1..] {
                let mut reference = reference;
                let mut found: Option<usize> = None;
                while found.is_none() {
                    while !matches!(self.arena.kind(reference), NodeKind::Scope) {
                        match self.arena.nodes[reference].parent {
                            Some(p) => reference = p,
                            None => break,
                        }
                    }
                    found = common_scopes.iter().position(|&s| s == reference);
                    if found.is_some() {
                        break;
                    }
                    match self.arena.nodes[reference].parent {
                        Some(p) => reference = p,
                        None => break,
                    }
                }
                if let Some(pos) = found {
                    if pos + 1 < common_scopes.len() {
                        common_scopes.truncate(pos + 1);
                    }
                }
            }
            if let Some(&last) = common_scopes.last() {
                result = last;
            }
        }
        result
    }
}
