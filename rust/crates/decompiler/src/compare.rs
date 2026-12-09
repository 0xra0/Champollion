//! Structural tree comparison — port of `NodeComparer`.

use crate::node::{Arena, NodeId, NodeKind};

/// `isSameTree(left, right)`.
pub fn is_same_tree(arena: &Arena, left: NodeId, right: NodeId) -> bool {
    if left == right {
        return true;
    }
    let right_kind = arena.kind(right);
    let left_kind = arena.kind(left);
    match (left_kind, right_kind) {
        // Same-kind cases; the C++ version leaves m_Result false for any type
        // mismatch, which is exactly the fall-through here.
        (NodeKind::Scope, NodeKind::Scope) => is_same_children(arena, left, right),
        (NodeKind::BinaryOperator { op: lo }, NodeKind::BinaryOperator { op: ro }) => {
            lo == ro && is_same_children(arena, left, right)
        }
        (NodeKind::UnaryOperator { op: lo }, NodeKind::UnaryOperator { op: ro }) => {
            lo == ro && is_same_children(arena, left, right)
        }
        (NodeKind::Assign, NodeKind::Assign) => is_same_children(arena, left, right),
        (NodeKind::AssignOperator { op: lo }, NodeKind::AssignOperator { op: ro }) => {
            lo == ro && is_same_children(arena, left, right)
        }
        (NodeKind::Copy, NodeKind::Copy) => is_same_children(arena, left, right),
        (NodeKind::Cast { type_name: lt }, NodeKind::Cast { type_name: rt }) => {
            lt == rt && is_same_children(arena, left, right)
        }
        (NodeKind::CallMethod { method: lm, .. }, NodeKind::CallMethod { method: rm, .. }) => {
            lm == rm && is_same_children(arena, left, right)
        }
        (NodeKind::Params, NodeKind::Params) => is_same_children(arena, left, right),
        (NodeKind::Return, NodeKind::Return) => is_same_children(arena, left, right),
        (
            NodeKind::PropertyAccess { property: lp },
            NodeKind::PropertyAccess { property: rp },
        ) => lp == rp && is_same_children(arena, left, right),
        // The C++ comparer compares a StructCreate against an ArrayCreate
        // lambda that can never match; the result is always false.
        (NodeKind::StructCreate { .. }, _) => false,
        (_, NodeKind::StructCreate { .. }) => false,
        (NodeKind::ArrayCreate { type_name: lt }, NodeKind::ArrayCreate { type_name: rt }) => {
            lt == rt && is_same_children(arena, left, right)
        }
        (NodeKind::ArrayLength, NodeKind::ArrayLength) => is_same_children(arena, left, right),
        (NodeKind::ArrayAccess, NodeKind::ArrayAccess) => is_same_children(arena, left, right),
        (NodeKind::Constant { value: lv }, NodeKind::Constant { value: rv }) => lv == rv,
        (
            NodeKind::IdentifierString { identifier: li },
            NodeKind::IdentifierString { identifier: ri },
        ) => li == ri,
        (NodeKind::While, NodeKind::While) => is_same_children(arena, left, right),
        (NodeKind::IfElse, NodeKind::IfElse) => is_same_children(arena, left, right),
        (NodeKind::Declare { type_name: lt }, NodeKind::Declare { type_name: rt }) => {
            lt == rt && is_same_children(arena, left, right)
        }
        (NodeKind::GuardStatement, NodeKind::GuardStatement) => {
            is_same_children(arena, left, right)
        }
        (NodeKind::TryGuard, NodeKind::TryGuard) => is_same_children(arena, left, right),
        (NodeKind::EndGuard, NodeKind::EndGuard) => is_same_children(arena, left, right),
        _ => false,
    }
}

fn is_same_children(arena: &Arena, left: NodeId, right: NodeId) -> bool {
    let lc = &arena.nodes[left].children;
    let rc = &arena.nodes[right].children;
    if lc.len() != rc.len() {
        return false;
    }
    for (a, b) in lc.iter().zip(rc.iter()) {
        match (*a, *b) {
            (None, None) => continue,
            (Some(a), Some(b)) => {
                if a != b && !is_same_tree(arena, a, b) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}
