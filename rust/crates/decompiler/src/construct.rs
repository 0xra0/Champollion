//! Node constructors mirroring each C++ node class, plus the `WithNode`
//! select/from/on traversal and the `NodeComparer` structural comparison.

use crate::node::{slot, Arena, Ip, NodeId, NodeKind};
use pex::string_table::Index;
use pex::Value;

/// Constructors (one fn per C++ node class).
impl Arena {
    pub fn new_scope(&mut self) -> NodeId {
        // Scope() : Base(0, -1, 10)
        self.alloc(NodeKind::Scope, 0, -1, 10, Index::default())
    }

    pub fn new_params(&mut self) -> NodeId {
        // Params() : Base(0, -1, 10)
        self.alloc(NodeKind::Params, 0, -1, 10, Index::default())
    }

    pub fn new_binary(
        &mut self,
        ip: Ip,
        precedence: u8,
        result: Index,
        left: NodeId,
        op: &str,
        right: NodeId,
    ) -> NodeId {
        let id = self.alloc(
            NodeKind::BinaryOperator { op: op.to_string() },
            2,
            ip,
            precedence,
            result,
        );
        self.set_child_slot(id, slot::LEFT, Some(left));
        self.set_child_slot(id, slot::RIGHT, Some(right));
        self.nodes[left].parent = Some(id);
        self.nodes[right].parent = Some(id);
        id
    }

    pub fn new_unary(
        &mut self,
        ip: Ip,
        precedence: u8,
        result: Index,
        op: &str,
        value: NodeId,
    ) -> NodeId {
        let id = self.alloc(
            NodeKind::UnaryOperator { op: op.to_string() },
            1,
            ip,
            precedence,
            result,
        );
        self.set_child_slot(id, slot::VALUE, Some(value));
        self.nodes[value].parent = Some(id);
        id
    }

    pub fn new_assign(&mut self, ip: Ip, destination: NodeId, value: NodeId) -> NodeId {
        let id = self.alloc(NodeKind::Assign, 2, ip, 10, Index::default());
        self.set_child_slot(id, slot::VALUE, Some(value));
        self.set_child_slot(id, slot::DESTINATION, Some(destination));
        self.nodes[value].parent = Some(id);
        self.nodes[destination].parent = Some(id);
        id
    }

    pub fn new_assign_operator(
        &mut self,
        ip: Ip,
        destination: NodeId,
        op: &str,
        expr: NodeId,
    ) -> NodeId {
        let id = self.alloc(
            NodeKind::AssignOperator { op: op.to_string() },
            2,
            ip,
            10,
            Index::default(),
        );
        self.set_child_slot(id, slot::VALUE, Some(expr));
        self.set_child_slot(id, slot::DESTINATION, Some(destination));
        self.nodes[expr].parent = Some(id);
        self.nodes[destination].parent = Some(id);
        id
    }

    pub fn new_copy(&mut self, ip: Ip, result: Index, value: NodeId) -> NodeId {
        let id = self.alloc(NodeKind::Copy, 1, ip, 10, result);
        self.set_child_slot(id, slot::VALUE, Some(value));
        self.nodes[value].parent = Some(id);
        id
    }

    pub fn new_cast(
        &mut self,
        ip: Ip,
        result: Index,
        value: NodeId,
        type_name: Index,
    ) -> NodeId {
        let id = self.alloc(NodeKind::Cast { type_name }, 1, ip, 1, result);
        self.set_child_slot(id, slot::VALUE, Some(value));
        self.nodes[value].parent = Some(id);
        id
    }

    pub fn new_call_method(
        &mut self,
        ip: Ip,
        result: Index,
        object: NodeId,
        method: &str,
        experimental: bool,
    ) -> NodeId {
        let id = self.alloc(
            NodeKind::CallMethod { method: method.to_string(), experimental },
            2,
            ip,
            0,
            result,
        );
        let params = self.new_params();
        self.set_child_slot(id, slot::OBJECT, Some(object));
        self.set_child_slot(id, slot::CALL_PARAMETERS, Some(params));
        self.nodes[object].parent = Some(id);
        self.nodes[params].parent = Some(id);
        id
    }

    pub fn new_return(&mut self, ip: Ip, expr: Option<NodeId>) -> NodeId {
        let id = self.alloc(NodeKind::Return, 1, ip, 10, Index::default());
        self.set_child_slot(id, slot::VALUE, expr);
        if let Some(e) = expr {
            self.nodes[e].parent = Some(id);
        }
        id
    }

    pub fn new_property_access(
        &mut self,
        ip: Ip,
        result: Index,
        object: NodeId,
        property: Index,
    ) -> NodeId {
        let id = self.alloc(NodeKind::PropertyAccess { property }, 1, ip, 0, result);
        self.set_child_slot(id, slot::OBJECT, Some(object));
        self.nodes[object].parent = Some(id);
        id
    }

    pub fn new_array_create(
        &mut self,
        ip: Ip,
        result: Index,
        type_name: Index,
        size: NodeId,
    ) -> NodeId {
        // C++ ArrayCreate uses FieldIndexNodeMixin<0> (single slot at 0).
        let id = self.alloc(NodeKind::ArrayCreate { type_name }, 1, ip, 0, result);
        self.set_child_slot(id, 0, Some(size));
        self.nodes[size].parent = Some(id);
        id
    }

    pub fn new_array_length(&mut self, ip: Ip, result: Index, object: NodeId) -> NodeId {
        let id = self.alloc(NodeKind::ArrayLength, 1, ip, 0, result);
        self.set_child_slot(id, slot::ARRAY, Some(object));
        self.nodes[object].parent = Some(id);
        id
    }

    pub fn new_array_access(
        &mut self,
        ip: Ip,
        result: Index,
        object: NodeId,
        index: NodeId,
    ) -> NodeId {
        let id = self.alloc(NodeKind::ArrayAccess, 2, ip, 0, result);
        self.set_child_slot(id, slot::ARRAY, Some(object));
        self.set_child_slot(id, slot::INDEX, Some(index));
        self.nodes[object].parent = Some(id);
        self.nodes[index].parent = Some(id);
        id
    }

    pub fn new_constant(&mut self, ip: Ip, constant: Value) -> NodeId {
        self.alloc(NodeKind::Constant { value: constant }, 0, ip, 0, Index::default())
    }

    /// `IdentifierString` replaces `#` with `:` in its constructor.
    pub fn new_identifier_string(&mut self, ip: Ip, identifier: &str) -> NodeId {
        let replaced = identifier.replace('#', ":");
        self.alloc(
            NodeKind::IdentifierString { identifier: replaced },
            0,
            ip,
            0,
            Index::default(),
        )
    }

    pub fn new_while(&mut self, ip: Ip, condition: NodeId, body: NodeId) -> NodeId {
        let id = self.alloc(NodeKind::While, 2, ip, 10, Index::default());
        self.set_child_slot(id, slot::CONDITION, Some(condition));
        self.set_child_slot(id, slot::BODY, Some(body));
        self.nodes[condition].parent = Some(id);
        self.nodes[body].parent = Some(id);
        id
    }

    pub fn new_if_else(
        &mut self,
        ip: Ip,
        condition: NodeId,
        body: NodeId,
        else_body: Option<NodeId>,
    ) -> NodeId {
        let id = self.alloc(NodeKind::IfElse, 4, ip, 10, Index::default());
        let else_node = else_body.unwrap_or_else(|| self.new_scope());
        let else_if = self.new_scope();
        self.set_child_slot(id, slot::CONDITION, Some(condition));
        self.set_child_slot(id, slot::BODY, Some(body));
        self.set_child_slot(id, slot::ELSE, Some(else_node));
        self.set_child_slot(id, slot::ELSE_IF, Some(else_if));
        self.nodes[condition].parent = Some(id);
        self.nodes[body].parent = Some(id);
        self.nodes[else_node].parent = Some(id);
        self.nodes[else_if].parent = Some(id);
        id
    }

    pub fn new_declare(&mut self, ip: Ip, identifier: NodeId, type_name: Index) -> NodeId {
        let id = self.alloc(NodeKind::Declare { type_name }, 1, ip, 0, Index::default());
        self.set_child_slot(id, slot::OBJECT, Some(identifier));
        self.nodes[identifier].parent = Some(id);
        id
    }

    pub fn new_struct_create(&mut self, ip: Ip, result: Index, type_name: Index) -> NodeId {
        self.alloc(NodeKind::StructCreate { type_name }, 0, ip, 0, result)
    }

    pub fn new_guard_statement(&mut self, ip: Ip, body: NodeId) -> NodeId {
        let id = self.alloc(NodeKind::GuardStatement, 2, ip, 10, Index::default());
        let params = self.new_params();
        self.set_child_slot(id, slot::PARAMETERS, Some(params));
        self.set_child_slot(id, slot::BODY, Some(body));
        self.nodes[params].parent = Some(id);
        self.nodes[body].parent = Some(id);
        id
    }

    pub fn new_try_guard(&mut self, ip: Ip, result: Index, body: NodeId) -> NodeId {
        let id = self.alloc(NodeKind::TryGuard, 2, ip, 10, result);
        let params = self.new_params();
        self.set_child_slot(id, slot::PARAMETERS, Some(params));
        self.set_child_slot(id, slot::BODY, Some(body));
        self.nodes[params].parent = Some(id);
        self.nodes[body].parent = Some(id);
        id
    }

    pub fn new_end_guard(&mut self, ip: Ip) -> NodeId {
        let id = self.alloc(NodeKind::EndGuard, 1, ip, 10, Index::default());
        let params = self.new_params();
        self.set_child_slot(id, slot::PARAMETERS, Some(params));
        self.nodes[params].parent = Some(id);
        id
    }
}

/// Collect nodes of a matching kind (pre-order), like `WithNode::from`.
pub fn collect_kind<'a, F>(arena: &Arena, tree: NodeId, pred: &mut F, out: &mut Vec<NodeId>)
where
    F: FnMut(&Arena, NodeId) -> bool,
{
    if pred(arena, tree) {
        out.push(tree);
    }
    let children: Vec<NodeId> = arena.nodes[tree].children.iter().flatten().copied().collect();
    for child in children {
        collect_kind(arena, child, pred, out);
    }
}

/// Transform matching nodes (post-order, like `WithNode::on`), returning the
/// number of replacements. `transform` returns the replacement node, or the
/// same id to keep the node.
pub fn transform_kind<F>(
    arena: &mut Arena,
    tree: NodeId,
    pred: &mut F,
    replace: &mut dyn FnMut(&mut Arena, NodeId) -> NodeId,
) -> usize
where
    F: FnMut(&Arena, NodeId) -> bool,
{
    let children: Vec<NodeId> = arena.nodes[tree].children.iter().flatten().copied().collect();
    let mut count = 0;
    for child in children {
        count += transform_kind(arena, child, pred, replace);
    }
    if pred(arena, tree) {
        let replacement = replace(arena, tree);
        if replacement != tree {
            let parent = arena.nodes[tree].parent.expect("transform: orphan node");
            arena.replace_child(parent, tree, replacement);
        }
        count += 1;
    }
    count
}
