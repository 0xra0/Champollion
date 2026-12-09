//! Code block graph — port of `PscCodeBlock`.

use crate::node::{Arena, NodeId, BLOCK_END};
use pex::string_table::Index;

/// A direct sequence of instructions, ending at a jump.
#[derive(Debug, Clone)]
pub struct Block {
    pub begin: usize,
    pub end: usize,
    /// Next block for unconditional flow (`onTrue` for conditional blocks).
    pub next: usize,
    /// False-branch block for conditional blocks.
    pub on_false: usize,
    /// Condition variable (invalid when the block is unconditional).
    pub condition: Index,
    /// Scope node holding the block's statements.
    pub scope: NodeId,
}

impl Block {
    pub fn new(arena: &mut Arena, begin: usize, end: usize) -> Block {
        Block {
            begin,
            end,
            next: BLOCK_END,
            on_false: BLOCK_END,
            condition: Index::default(),
            scope: arena.new_scope(),
        }
    }

    pub fn is_conditional(&self) -> bool {
        self.condition != Index::default()
    }

    /// `PscCodeBlock::split` — cut this block at `split`; the new block
    /// `[split, end]` inherits flow targets, this one ends at `split - 1`.
    pub fn split(&mut self, arena: &mut Arena, split: usize) -> Block {
        let mut result = Block::new(arena, split, self.end);
        result.next = self.next;
        result.condition = self.condition;
        result.on_false = self.on_false;

        self.end = split - 1;
        self.next = split;
        self.condition = Index::default();
        self.on_false = BLOCK_END;
        result
    }
}
