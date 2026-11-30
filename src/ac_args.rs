//! Argument list for associative-commutative e-nodes.
//!
//! The children are stored in a vector, but equality, ordering, and hashing are
//! multiset-based.  That lets egg's existing hash-consing and rebuild pass
//! recognize `a + b` and `b + a` as the same e-node without forking the e-graph.

use std::hash::{Hash, Hasher};

use egg::{Id, LanguageChildren};

/// Multiset children for an associative-commutative operator.
#[derive(Clone, Debug)]
pub struct AcArgs(Box<[Id]>);

impl AcArgs {
    pub fn new(ids: impl IntoIterator<Item = Id>) -> Self {
        Self(ids.into_iter().collect())
    }

    pub fn as_slice(&self) -> &[Id] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn sorted(&self) -> Vec<Id> {
        let mut ids = self.0.to_vec();
        ids.sort_unstable();
        ids
    }
}

impl PartialEq for AcArgs {
    fn eq(&self, other: &Self) -> bool {
        self.sorted() == other.sorted()
    }
}

impl Eq for AcArgs {}

impl PartialOrd for AcArgs {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AcArgs {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.sorted().cmp(&other.sorted())
    }
}

impl Hash for AcArgs {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.sorted().hash(state);
    }
}

impl LanguageChildren for AcArgs {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn can_be_length(_: usize) -> bool {
        true
    }

    fn from_vec(v: Vec<Id>) -> Self {
        Self(v.into())
    }

    fn as_slice(&self) -> &[Id] {
        &self.0
    }

    fn as_mut_slice(&mut self) -> &mut [Id] {
        &mut self.0
    }
}
