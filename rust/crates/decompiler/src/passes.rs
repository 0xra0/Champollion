//! Tree cleanup and lock reconstruction — port of `declareVariables`,
//! `cleanUpTree`, `rebuildLocks` and `generateCode`.

use crate::compare::is_same_tree;
use crate::construct::{collect_kind, transform_kind};
use crate::decompiler::{get_var_name, is_temp_var, PscDecompiler};
use crate::error::DecompError;
use crate::generator::GeneratorState;
use crate::node::{slot, Arena, NodeId, NodeKind};
use pex::string_table::Index;
use pex::Value;

impl<'a> PscDecompiler<'a> {
    /// `declareVariables` — declare locals at their lowest common scope,
    /// merging the declaration into the first assignment when possible.
    pub fn declare_variables(&mut self, program: NodeId) {
        let locals: Vec<(Index, Index)> = self
            .function
            .locals
            .iter()
            .map(|l| (l.name, l.type_name))
            .collect();
        for (name, type_name) in locals {
            let name_str = name.as_string(&self.table).to_string();
            if is_temp_var(&name_str) {
                continue;
            }
            let scope = self.find_scope_for_variable(name, program);
            let ident = self.arena.new_constant(-1, Value::Identifier(name));
            let declare = self.arena.new_declare(-1, ident, type_name);

            // Find all assignments to the variable within that scope.
            let mut assignments: Vec<NodeId> = Vec::new();
            let mut pred = |arena: &Arena, id: NodeId| {
                if let NodeKind::Assign = arena.kind(id) {
                    if let Some(dest) = arena.child(id, slot::DESTINATION) {
                        if let NodeKind::Constant { value } = arena.kind(dest) {
                            return *value == Value::Identifier(name);
                        }
                    }
                }
                false
            };
            collect_kind(&self.arena, scope, &mut pred, &mut assignments);

            if !assignments.is_empty() && self.arena.nodes[assignments[0]].parent == Some(scope) {
                let assign = assignments[0];
                self.arena.set_child_slot(assign, slot::DESTINATION, Some(declare));
                self.arena.nodes[declare].parent = Some(assign);
            } else {
                self.arena.push_front(scope, declare);
            }
        }
    }

    /// `cleanUpTree` — remove superfluous nodes and rebuild higher-level
    /// statements (`!=`, if/elseif/else, `+=` …).
    pub fn clean_up_tree(&mut self, program: NodeId) -> Result<(), DecompError> {
        self.arena.compute_instruction_bounds(program);

        // 1. Remove Copy nodes, which were used to assign to temporaries.
        {
            let mut pred =
                |arena: &Arena, id: NodeId| matches!(arena.kind(id), NodeKind::Copy);
            let mut replace = |arena: &mut Arena, id: NodeId| -> NodeId {
                arena.child(id, slot::VALUE).unwrap()
            };
            transform_kind(&mut self.arena, program, &mut pred, &mut replace);
        }

        // 2. Remove casts of a variable to its own type.
        {
            let mut targets: Vec<NodeId> = Vec::new();
            {
                let _pred = |arena: &Arena, id: NodeId| {
                    if let NodeKind::Cast { type_name } = arena.kind(id) {
                        if let Some(value) = arena.child(id, slot::VALUE) {
                            if let NodeKind::Constant {
                                value: Value::Identifier(vid),
                            } = arena.kind(value)
                            {
                                return type_name == vid;
                            }
                        }
                    }
                    false
                };
                // The cast pass condition is `typeOfVar(id) == node->getType()`,
                // so collect with access to the var-type map instead.
                targets.clear();
                collect_cast_same_type(self, program, &mut targets);
            }
            apply_id_transform(&mut self.arena, program, &targets, |arena, id| {
                arena.child(id, slot::VALUE).unwrap()
            });
        }

        // 3. Remove casts of None (invalid).
        {
            let mut targets: Vec<NodeId> = Vec::new();
            {
                let mut pred = |arena: &Arena, id: NodeId| {
                    if let NodeKind::Cast { .. } = arena.kind(id) {
                        if let Some(value) = arena.child(id, slot::VALUE) {
                            if let NodeKind::Constant { value } = arena.kind(value) {
                                return matches!(value, Value::None);
                            }
                        }
                    }
                    false
                };
                collect_kind(&self.arena, program, &mut pred, &mut targets);
            }
            apply_id_transform(&mut self.arena, program, &targets, |arena, id| {
                arena.child(id, slot::VALUE).unwrap()
            });
        }

        // 4. Replace identifier constants with unmangled names.
        self.replace_identifier_constants(program);

        // 5. Apply `!` on `==` comparisons to build `!=`.
        {
            let mut pred = |arena: &Arena, id: NodeId| {
                if let NodeKind::UnaryOperator { op } = arena.kind(id) {
                    if op == "!" {
                        if let Some(value) = arena.child(id, slot::VALUE) {
                            if let NodeKind::BinaryOperator { op } = arena.kind(value) {
                                return op == "==";
                            }
                        }
                    }
                }
                false
            };
            let mut replace = |arena: &mut Arena, id: NodeId| -> NodeId {
                let value = arena.child(id, slot::VALUE).unwrap();
                let (begin, precedence, result) = {
                    let n = arena.get(value);
                    (n.begin, n.precedence, n.result)
                };
                let left = arena.child(value, slot::LEFT).unwrap();
                let right = arena.child(value, slot::RIGHT).unwrap();
                let neq = arena.new_binary(begin, precedence, result, left, "!=", right);
                let end = arena.get(id).end;
                arena.include_instruction(neq, end as usize);
                neq
            };
            transform_kind(&mut self.arena, program, &mut pred, &mut replace);
        }

        // 6. Rebuild ElseIf structures.
        {
            let mut pred = |arena: &Arena, id: NodeId| {
                if let NodeKind::IfElse = arena.kind(id) {
                    if let Some(else_node) = arena.child(id, slot::ELSE) {
                        if arena.children_len(else_node) == 1 {
                            if let Some(first) = arena.children_first(else_node) {
                                return matches!(arena.kind(first), NodeKind::IfElse);
                            }
                        }
                    }
                }
                false
            };
            let mut replace = |arena: &mut Arena, id: NodeId| -> NodeId {
                let else_node = arena.child(id, slot::ELSE).unwrap();
                let child_if = arena.children_first(else_node).unwrap();
                let child_else = arena.child(child_if, slot::ELSE).unwrap();
                arena.set_child_slot(id, slot::ELSE, Some(child_else));
                arena.nodes[child_else].parent = Some(id);
                let new_scope = arena.new_scope();
                arena.set_child_slot(child_if, slot::ELSE, Some(new_scope));
                arena.nodes[new_scope].parent = Some(child_if);
                let else_if = arena.child(id, slot::ELSE_IF).unwrap();
                arena.push(else_if, child_if);
                let child_else_if = arena.child(child_if, slot::ELSE_IF).unwrap();
                arena.merge_children(else_if, child_else_if);
                id
            };
            transform_kind(&mut self.arena, program, &mut pred, &mut replace);
        }

        // 7. Extract assign operators (x = x + 1 => x += 1).
        {
            let mut pred = |arena: &Arena, id: NodeId| {
                if !matches!(arena.kind(id), NodeKind::Assign) {
                    return false;
                }
                let destination = arena.child(id, slot::DESTINATION).unwrap();
                let value = arena.child(id, slot::VALUE).unwrap();
                if let NodeKind::BinaryOperator { op } = arena.kind(value) {
                    // ||= and &&= are not valid; a.b.c += 1 and array[x] += 1
                    // do not compile either.
                    if op != "||" && op != "&&" {
                        let dest_is_prop =
                            matches!(arena.kind(destination), NodeKind::PropertyAccess { .. });
                        let dest_is_array = matches!(arena.kind(destination), NodeKind::ArrayAccess);
                        if !dest_is_prop && !dest_is_array {
                            let left = arena.child(value, slot::LEFT).unwrap();
                            return is_same_tree(arena, destination, left);
                        }
                    }
                }
                false
            };
            let mut replace = |arena: &mut Arena, id: NodeId| -> NodeId {
                let begin = arena.get(id).begin;
                let destination = arena.child(id, slot::DESTINATION).unwrap();
                let value = arena.child(id, slot::VALUE).unwrap();
                let (op, right) = {
                    let op = match arena.kind(value) {
                        NodeKind::BinaryOperator { op } => op.clone(),
                        _ => unreachable!(),
                    };
                    (op, arena.child(value, slot::RIGHT).unwrap())
                };
                arena.new_assign_operator(begin, destination, &format!("{}=", op), right)
            };
            transform_kind(&mut self.arena, program, &mut pred, &mut replace);
        }

        self.arena.compute_instruction_bounds(program);

        // Check for orphaned nodes in the block scopes.
        let keys: Vec<usize> = self.block_map.keys().copied().collect();
        for key in keys {
            let bi = self.block_map[&key];
            let scope = self.blocks[bi].scope;
            if self.arena.children_len(scope) > 0 {
                let front = self.arena.children_first(scope).unwrap();
                let back = self.arena.children_last(scope).unwrap();
                return Err(DecompError::OrphanedNodes {
                    funcname: self.function_name_or_unknown(),
                    begin: self.arena.get(front).begin,
                    end: self.arena.get(back).end,
                });
            }
        }
        Ok(())
    }

    /// The identifier replacement pass (needs the string table).
    fn replace_identifier_constants(&mut self, program: NodeId) {
        let names: Vec<(NodeId, i64, String)> = {
            let mut out: Vec<NodeId> = Vec::new();
            let mut pred = |arena: &Arena, id: NodeId| {
                matches!(
                    arena.kind(id),
                    NodeKind::Constant {
                        value: Value::Identifier(_)
                    }
                )
            };
            collect_kind(&self.arena, program, &mut pred, &mut out);
            out.iter()
                .map(|&id| {
                    let begin = self.arena.get(id).begin;
                    if let NodeKind::Constant {
                        value: Value::Identifier(vid),
                    } = self.arena.kind(id)
                    {
                        (id, begin, get_var_name(vid.as_string(&self.table)))
                    } else {
                        unreachable!()
                    }
                })
                .collect()
        };
        for (id, begin, name) in names {
            let replacement = self.arena.new_identifier_string(begin, &name);
            let parent = self.arena.nodes[id].parent.unwrap();
            self.arena.replace_child(parent, id, replacement);
        }
    }

    /// `rebuildLocks` — lift `Guard`/`TryGuard` bodies after the fact.
    pub fn rebuild_locks(&mut self, program: NodeId) -> Result<(), DecompError> {
        // Lift TryLocks: replace IfElse nodes whose condition is a TryGuard.
        {
            let mut targets: Vec<NodeId> = Vec::new();
            let mut pred = |arena: &Arena, id: NodeId| {
                if let NodeKind::IfElse = arena.kind(id) {
                    if let Some(cond) = arena.child(id, slot::CONDITION) {
                        return matches!(arena.kind(cond), NodeKind::TryGuard);
                    }
                }
                false
            };
            collect_kind(&self.arena, program, &mut pred, &mut targets);
            for if_node in targets {
                let tryguard = self.arena.child(if_node, slot::CONDITION).unwrap();
                let body = self.arena.child(if_node, slot::BODY).unwrap();
                self.arena.set_child_slot(tryguard, slot::BODY, Some(body));
                self.arena.nodes[body].parent = Some(tryguard);
                self.remove_unlocks_from_body(body, tryguard);
                let parent = self.arena.nodes[if_node].parent.unwrap();
                self.arena.replace_child(parent, if_node, tryguard);
            }
        }

        // Create guard bodies.
        let mut lock_nodes: Vec<NodeId> = Vec::new();
        let mut pred = |arena: &Arena, id: NodeId| matches!(arena.kind(id), NodeKind::GuardStatement);
        collect_kind(&self.arena, program, &mut pred, &mut lock_nodes);
        for node in lock_nodes {
            self.lift_lock_body(node)?;
        }

        // All remaining EndGuard nodes should be gone by now.
        let mut unlock_nodes: Vec<NodeId> = Vec::new();
        let mut pred = |arena: &Arena, id: NodeId| matches!(arena.kind(id), NodeKind::EndGuard);
        collect_kind(&self.arena, program, &mut pred, &mut unlock_nodes);
        debug_assert!(unlock_nodes.is_empty());
        Ok(())
    }

    /// `LiftLockBody` — move statements between a `Guard` and its matching
    /// `EndGuard` into the guard's body scope.
    fn lift_lock_body(&mut self, guard: NodeId) -> Result<(), DecompError> {
        let parent_scope = self.arena.nodes[guard].parent.unwrap();
        let guard_params = self.arena.child(guard, slot::PARAMETERS).unwrap();

        // EndGuards whose parameters match this guard's.
        let mut unlocks: Vec<NodeId> = Vec::new();
        let mut pred = |arena: &Arena, id: NodeId| {
            if matches!(arena.kind(id), NodeKind::EndGuard) {
                if let Some(unode_params) = arena.child(id, slot::PARAMETERS) {
                    return is_same_tree(arena, guard_params, unode_params);
                }
            }
            false
        };
        collect_kind(&self.arena, parent_scope, &mut pred, &mut unlocks);

        let lock_scope = self.arena.child(guard, slot::BODY).unwrap();

        // Walk the parent scope's children up to the guard node.
        let children: Vec<NodeId> = self.arena.nodes[parent_scope]
            .children
            .iter()
            .flatten()
            .copied()
            .collect();
        let mut it = 0usize;
        while it < children.len() {
            if children[it] == guard {
                it += 1;
                break;
            }
            it += 1;
        }

        let mut found_matching_unlock = false;
        let mut to_lift: Vec<NodeId> = Vec::new();
        while it < children.len() {
            let child = children[it];
            to_lift.push(child);
            if unlocks.contains(&child) {
                if unlocks.len() == 1 {
                    found_matching_unlock = true;
                    break;
                }
                // The compiler inserts an EndGuard before a Return inside a
                // guard body in addition to the scope-ending EndGuard.
                let is_return_next = children
                    .get(it + 1)
                    .map(|n| matches!(self.arena.kind(*n), NodeKind::Return))
                    .unwrap_or(false);
                if is_return_next && it + 2 == children.len() {
                    found_matching_unlock = true;
                    break;
                }
                found_matching_unlock = true;
                break;
            }
            it += 1;
        }
        debug_assert!(found_matching_unlock);

        // Lift the statements between the guard statements into the body.
        for n in to_lift {
            self.arena.push(lock_scope, n);
        }

        self.remove_unlocks_from_body(lock_scope, guard);
        self.rebuild_expression(lock_scope)?;
        Ok(())
    }

    /// `RemoveUnlocksFromBody`.
    fn remove_unlocks_from_body(&mut self, body: NodeId, matching_lock: NodeId) {
        let lock_params = self.arena.child(matching_lock, slot::PARAMETERS).unwrap();
        let mut unlock_nodes: Vec<NodeId> = Vec::new();
        let mut pred = |arena: &Arena, id: NodeId| {
            if matches!(arena.kind(id), NodeKind::EndGuard) {
                if let Some(unode_params) = arena.child(id, slot::PARAMETERS) {
                    return is_same_tree(arena, lock_params, unode_params);
                }
            }
            false
        };
        collect_kind(&self.arena, body, &mut pred, &mut unlock_nodes);
        for node in unlock_nodes {
            let parent = self.arena.nodes[node].parent.unwrap();
            self.arena.remove_child(parent, node);
        }
    }

    /// `generateCode` — emit the final Papyrus source from the program tree.
    pub fn generate_code(&mut self, program: NodeId) {
        if self.comment_asm {
            let locals: Vec<(Index, Index)> = self
                .function
                .locals
                .iter()
                .map(|l| (l.type_name, l.name))
                .collect();
            for (type_name, name) in locals {
                if is_temp_var(name.as_string(&self.table)) {
                    self.output.push(format!(
                        ";{} {}",
                        type_name.as_string(&self.table),
                        name.as_string(&self.table)
                    ));
                }
            }
            self.output.push(String::new());
        }

        let mut gen = GeneratorState::new();
        gen.visit_scope(self, program);
    }

    /// `isDebugFunction` — detect functions that read uninitialized debug
    /// variables (leftover `::temp` usage before any comment).
    pub fn is_debug_function(&self) -> bool {
        for line in &self.output {
            let i = line.find("::temp");
            let comment = line.find(';');
            if let Some(i) = i {
                if comment.is_none() || Some(i) < comment {
                    return true;
                }
            }
        }
        false
    }
}

/// Transform pass keyed on a pre-computed node id set (needed when the
/// predicate depends on decompiler state such as the variable type map).
fn apply_id_transform<F>(
    arena: &mut Arena,
    program: NodeId,
    targets: &[NodeId],
    replace: F,
) where
    F: Fn(&mut Arena, NodeId) -> NodeId,
{
    let set: std::collections::HashSet<NodeId> = targets.iter().copied().collect();
    let mut pred = |_arena: &Arena, id: NodeId| set.contains(&id);
    let mut replace = replace;
    crate::construct::transform_kind(arena, program, &mut pred, &mut replace);
}

/// Collect Cast nodes whose value is a variable cast to its own type.
fn collect_cast_same_type(d: &PscDecompiler, program: NodeId, out: &mut Vec<NodeId>) {
    let mut candidates: Vec<NodeId> = Vec::new();
    let mut pred = |arena: &Arena, id: NodeId| matches!(arena.kind(id), NodeKind::Cast { .. });
    collect_kind(&d.arena, program, &mut pred, &mut candidates);
    for id in candidates {
        let type_name = match d.arena.kind(id) {
            NodeKind::Cast { type_name } => *type_name,
            _ => continue,
        };
        if let Some(value) = d.arena.child(id, slot::VALUE) {
            if let NodeKind::Constant {
                value: Value::Identifier(vid),
            } = d.arena.kind(value)
            {
                if d.type_of_var(*vid) == type_name {
                    out.push(id);
                }
            }
        }
    }
}
