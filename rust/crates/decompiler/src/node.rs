//! AST arena — port of `Decompiler/Node` (Base, the node classes, the field
//! mixins and the visitor plumbing).
//!
//! The C++ tree uses `shared_ptr` nodes with parent back-pointers and a deque
//! of children (fixed-size slots for expression nodes, dynamic for scopes and
//! parameter lists). Here the tree lives in an [`Arena`] addressed by
//! [`NodeId`]; `None` child slots model C++ null children.

use pex::string_table::{caseless_eq, Index};
use pex::Value;

/// An instruction index; `-1` mirrors the C++ "unset" value.
pub type Ip = i64;

/// Instruction range end sentinel from `PscCodeBlock::END`.
pub const BLOCK_END: usize = usize::MAX;

#[derive(Debug, Clone)]
pub enum NodeKind {
    Scope,
    BinaryOperator { op: String },
    UnaryOperator { op: String },
    Assign,
    AssignOperator { op: String },
    Cast { type_name: Index },
    CallMethod { method: String, experimental: bool },
    Params,
    Copy,
    Return,
    PropertyAccess { property: Index },
    ArrayCreate { type_name: Index },
    ArrayLength,
    ArrayAccess,
    Constant { value: Value },
    IdentifierString { identifier: String },
    While,
    IfElse,
    Declare { type_name: Index },
    StructCreate { type_name: Index },
    GuardStatement,
    TryGuard,
    EndGuard,
}

/// Child slot numbers, matching the C++ field mixins.
pub mod slot {
    pub const VALUE: usize = 0;
    /// Parameters slot for GuardStatement / TryGuard / EndGuard
    /// (C++ `FieldParametersNodeMixin<0>`).
    pub const PARAMETERS: usize = 0;
    /// Parameters slot for CallMethod (C++ `FieldParametersNodeMixin<1>`);
    /// the object occupies slot 0 there.
    pub const CALL_PARAMETERS: usize = 1;
    pub const OBJECT: usize = 0;
    pub const LEFT: usize = 0;
    pub const ARRAY: usize = 0;
    pub const CONDITION: usize = 0;
    pub const INDEX: usize = 1;
    pub const RIGHT: usize = 1;
    pub const DESTINATION: usize = 1;
    pub const BODY: usize = 1;
    pub const ELSE: usize = 2;
    pub const ELSE_IF: usize = 3;
}

pub struct Node {
    pub kind: NodeKind,
    pub children: Vec<Option<NodeId>>,
    pub parent: Option<NodeId>,
    pub begin: Ip,
    pub end: Ip,
    pub fixed_size: bool,
    pub precedence: u8,
    pub result: Index,
}

pub type NodeId = usize;

/// Storage for all nodes of one decompilation.
#[derive(Default)]
pub struct Arena {
    pub nodes: Vec<Node>,
}

impl Arena {
    pub fn new() -> Self {
        Arena::default()
    }

    pub fn alloc(
        &mut self,
        kind: NodeKind,
        child_count: usize,
        ip: Ip,
        precedence: u8,
        result: Index,
    ) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(Node {
            kind,
            children: vec![None; child_count],
            parent: None,
            begin: ip,
            end: ip,
            fixed_size: child_count != 0,
            precedence,
            result,
        });
        id
    }

    pub fn get(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    pub fn get_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id]
    }

    pub fn kind(&self, id: NodeId) -> &NodeKind {
        &self.nodes[id].kind
    }

    pub fn child(&self, id: NodeId, slot: usize) -> Option<NodeId> {
        self.nodes[id].children.get(slot).copied().flatten()
    }

    pub fn set_child_slot(&mut self, id: NodeId, slot: usize, child: Option<NodeId>) {
        assert!(
            slot < self.nodes[id].children.len(),
            "child slot {} out of bounds for {:?} ({} slots)",
            slot,
            self.nodes[id].kind,
            self.nodes[id].children.len()
        );
        self.nodes[id].children[slot] = child;
    }

    /// `Base::operator<<` — append to a dynamic node (scope/params).
    pub fn push(&mut self, id: NodeId, child: NodeId) {
        debug_assert!(!self.nodes[id].fixed_size);
        if let Some(parent) = self.nodes[child].parent {
            self.remove_child(parent, child);
        }
        self.nodes[id].children.push(Some(child));
        self.nodes[child].parent = Some(id);
    }

    /// `push_front` on a dynamic node (used by `declareVariables`).
    pub fn push_front(&mut self, id: NodeId, child: NodeId) {
        debug_assert!(!self.nodes[id].fixed_size);
        if let Some(parent) = self.nodes[child].parent {
            self.remove_child(parent, child);
        }
        self.nodes[id].children.insert(0, Some(child));
        self.nodes[child].parent = Some(id);
    }

    /// `Base::setChild` — replace a fixed slot.
    pub fn set_child(&mut self, id: NodeId, slot: usize, child: NodeId) {
        if let Some(old) = self.nodes[id].children[slot] {
            self.nodes[old].parent = None;
        }
        if let Some(parent) = self.nodes[child].parent {
            self.remove_child(parent, child);
        }
        self.nodes[id].children[slot] = Some(child);
        self.nodes[child].parent = Some(id);
    }

    /// `Base::removeChild` — fixed slots become `None`, dynamic slots drop.
    pub fn remove_child(&mut self, id: NodeId, child: NodeId) {
        if let Some(pos) = self
            .nodes[id]
            .children
            .iter()
            .position(|c| *c == Some(child))
        {
            self.nodes[child].parent = None;
            if self.nodes[id].fixed_size {
                self.nodes[id].children[pos] = None;
            } else {
                self.nodes[id].children.remove(pos);
            }
        }
    }

    /// `Base::replaceChild`.
    pub fn replace_child(&mut self, id: NodeId, child: NodeId, new_child: NodeId) {
        if let Some(parent) = self.nodes[new_child].parent {
            if parent != id {
                self.remove_child(parent, new_child);
            }
        }
        let pos = self.nodes[id]
            .children
            .iter()
            .position(|c| *c == Some(child))
            .expect("replaceChild: child not found");
        self.nodes[child].parent = None;
        self.nodes[new_child].parent = Some(id);
        self.nodes[id].children[pos] = Some(new_child);
    }

    /// `Base::mergeChildren` — move all children of `source` onto `id`.
    pub fn merge_children(&mut self, id: NodeId, source: NodeId) {
        let children: Vec<Option<NodeId>> = std::mem::take(&mut self.nodes[source].children);
        for child in children.into_iter().flatten() {
            self.nodes[id].children.push(Some(child));
            self.nodes[child].parent = Some(id);
        }
    }

    /// `Base::isFinal` — a node is final when its result is unset or is not
    /// a `::temp*`/`::nonevar` temporary.
    pub fn is_final(&self, id: NodeId, table: &pex::StringTable) -> bool {
        let result = self.nodes[id].result;
        if result != Index::default() {
            let name = result.as_string(table);
            let prefix = if name.len() >= 6 { &name[..6] } else { name };
            prefix != "::temp" && !caseless_eq(name, "::nonevar")
        } else {
            true
        }
    }

    /// `Base::computeInstructionBounds` plus the `IfElse`/`While` overrides
    /// (the C++ classes override this to bound the statement by its
    /// condition's instruction range, not by the whole body).
    pub fn compute_instruction_bounds(&mut self, id: NodeId) {
        let children: Vec<NodeId> = self.nodes[id]
            .children
            .iter()
            .flatten()
            .copied()
            .collect();
        for child in children {
            self.compute_instruction_bounds(child);
            let (cb, ce) = (self.nodes[child].begin, self.nodes[child].end);
            let node = &mut self.nodes[id];
            if node.begin == -1 {
                node.begin = cb;
            } else if cb != -1 {
                node.begin = node.begin.min(cb);
            }
            if node.end == -1 {
                node.end = ce;
            } else if ce != -1 {
                node.end = node.end.max(ce);
            }
        }

        // IfElse::computeInstructionBounds / While::computeInstructionBounds
        match self.nodes[id].kind.clone() {
            NodeKind::IfElse => {
                let cond = self.child(id, slot::CONDITION);
                let body = self.child(id, slot::BODY);
                let (cb, bb) = (
                    cond.map(|c| self.nodes[c].begin).unwrap_or(-1),
                    body.map(|b| self.nodes[b].begin).unwrap_or(-1),
                );
                let ce = cond.map(|c| self.nodes[c].end).unwrap_or(-1);
                let node = &mut self.nodes[id];
                if cb == -1 {
                    node.begin = bb - 1;
                    node.end = node.begin;
                } else {
                    node.begin = cb;
                    node.end = ce + 1;
                }
            }
            NodeKind::While => {
                let cond = self.child(id, slot::CONDITION);
                let body = self.child(id, slot::BODY);
                let (cb, ce) = (
                    cond.map(|c| self.nodes[c].begin).unwrap_or(-1),
                    cond.map(|c| self.nodes[c].end).unwrap_or(-1),
                );
                let body_len = body.map(|b| self.children_len(b)).unwrap_or(0);
                let bb = body.map(|b| self.nodes[b].begin).unwrap_or(-1);
                let node = &mut self.nodes[id];
                if cb == -1 && ce == -1 && body_len != 0 {
                    node.begin = bb - 1;
                    node.end = node.begin;
                } else {
                    node.begin = cb;
                    node.end = ce + 1;
                }
            }
            _ => {}
        }
    }

    /// `Base::includeInstruction`.
    pub fn include_instruction(&mut self, id: NodeId, ip: usize) {
        let node = &mut self.nodes[id];
        if node.begin == -1 {
            node.end = ip as Ip;
            node.begin = ip as Ip;
        } else if (ip as Ip) < node.begin {
            node.begin = ip as Ip;
        } else if (ip as Ip) > node.end {
            node.end = ip as Ip;
        }
    }
}

/// Precedence constants used by the C++ node constructors.
pub mod prec {
    pub const CAST: u8 = 1;
    pub const NOT: u8 = 3;
    pub const MUL: u8 = 4;
    pub const ADD: u8 = 5;
    pub const CMP: u8 = 5;
    pub const AND_AND: u8 = 7;
    pub const OR_OR: u8 = 8;
    pub const STATEMENT: u8 = 10;
}

impl Arena {
    pub fn children_len(&self, id: NodeId) -> usize {
        self.nodes[id].children.iter().flatten().count()
    }

    pub fn children_first(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].children.iter().flatten().copied().next()
    }

    pub fn children_last(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].children.iter().flatten().copied().last()
    }
}
