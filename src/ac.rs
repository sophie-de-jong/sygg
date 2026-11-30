//! Associative-commutative chain collapse as an egg dynamic rewrite.
//!
//! Equality saturation stores terms as binary e-nodes, so an addition chain
//! such as `x + x + ... + x` has to be reassociated and recombined by many
//! local rewrites.  That is the AC e-graph blow-up described by Rosin,
//! Ullrich, and Hack (EGRAPHS 2026): even simple repeated sums produce a
//! quadratic number of e-nodes before coefficient collection catches up.
//!
//! Rather than normalizing the input term outside the e-graph, this module
//! implements a small *dynamic rewrite* (in the sense of Section 4.2 of the
//! egg paper).  It flattens an associative chain inside the e-graph, groups
//! repeated operands, and unions the chain's e-class with a compact canonical
//! e-node such as `n * x` or `x^n`.  The original terms stay in the e-graph,
//! extraction remains cost-based, and the rewrite can be scheduled and
//! backoff-limited like every other rule.
//!
//! This is deliberately local: it handles repeated operands of one chain
//! rather than implementing a full AC e-graph.  Non-binary sums are
//! materialized as `Math::AddN(AcArgs)`, whose `AcArgs` equality and hashing
//! are multiset-based, so the e-graph can hash-cons AC-equivalent sums.
//! Binary addition remains the parser/rule representation so existing rule
//! patterns keep working while the canonical n-ary node is available to
//! extraction and analysis.  Adjacent factors are grouped in multiplication
//! order so symbols that may later be matrices are not reordered.

use std::collections::{HashMap, HashSet};

use egg::{
    Applier, Id, Language, PatternAst, Rewrite, SearchMatches, Searcher, Subst, Symbol, Var,
};

use crate::ac_args::AcArgs;
use crate::analysis::{ConstantFolding, MathEGraph, MathRewrite};
use crate::constant::Constant;
use crate::language::Math;

const RULE_NAME: &str = "ac-collapse";

/// Build the built-in dynamic rewrite that collapses repeated AC chains.
pub fn collapse_rewrite() -> Result<MathRewrite, String> {
    Rewrite::new(RULE_NAME, ChainSearcher, ChainApplier)
}

struct ChainSearcher;

impl Searcher<Math, ConstantFolding> for ChainSearcher {
    fn search_eclass_with_limit(
        &self,
        egraph: &MathEGraph,
        eclass: Id,
        limit: usize,
    ) -> Option<SearchMatches<'_, Math>> {
        if limit == 0 || find_collapse(egraph, eclass).is_none() {
            return None;
        }
        Some(SearchMatches {
            eclass,
            substs: vec![Subst::default()],
            ast: None,
        })
    }

    fn vars(&self) -> Vec<Var> {
        Vec::new()
    }
}

struct ChainApplier;

impl Applier<Math, ConstantFolding> for ChainApplier {
    fn apply_one(
        &self,
        egraph: &mut MathEGraph,
        eclass: Id,
        _subst: &Subst,
        _searcher_ast: Option<&PatternAst<Math>>,
        _rule_name: Symbol,
    ) -> Vec<Id> {
        let Some(collapse) = find_collapse(egraph, eclass) else {
            return Vec::new();
        };
        let canonical = materialize(egraph, &collapse);
        if egraph.union(canonical, egraph.find(eclass)) {
            vec![eclass]
        } else {
            Vec::new()
        }
    }

    fn vars(&self) -> Vec<Var> {
        Vec::new()
    }

    fn get_pattern_ast(&self) -> Option<&PatternAst<Math>> {
        None
    }
}

enum Collapse {
    Zero,
    Sum(Vec<(Id, usize)>),
    Product(Vec<(Id, Constant)>),
}

fn find_collapse(egraph: &MathEGraph, eclass: Id) -> Option<Collapse> {
    if add_node(egraph, eclass).is_some() {
        let mut terms = Vec::new();
        let mut visited = HashSet::new();
        flatten_add(egraph, eclass, &mut visited, &mut terms);
        let term_count = terms.len();
        if term_count > 1 {
            let mut groups: Vec<(Id, usize)> = Vec::new();
            let mut indices: HashMap<Id, usize> = HashMap::new();
            for term in terms {
                let term = egraph.find(term);
                if let Some(index) = indices.get(&term).copied() {
                    groups[index].1 += 1;
                } else {
                    indices.insert(term, groups.len());
                    groups.push((term, 1));
                }
            }
            if term_count > 2 || groups.iter().any(|(_, count)| *count > 1) {
                return Some(Collapse::Sum(groups));
            }
        }
    }

    if mul_node(egraph, eclass).is_some() {
        let mut factors = Vec::new();
        let mut visited = HashSet::new();
        flatten_mul(egraph, eclass, &mut visited, &mut factors);
        if factors.len() > 1 {
            let mut groups: Vec<(Id, Constant)> = Vec::new();
            let mut merged = false;
            let mut removed_identity = false;
            for factor in factors {
                let factor = egraph.find(factor);
                if !scalar_class(egraph, factor) {
                    return None;
                }
                if scalar_constant(egraph, factor, 0.0) {
                    return Some(Collapse::Zero);
                }
                if scalar_constant(egraph, factor, 1.0) {
                    removed_identity = true;
                    continue;
                }
                let (base, exponent) = match pow_constant(egraph, factor) {
                    Some((base, exponent)) => (base, exponent),
                    None => (factor, Constant::real(1.0).unwrap()),
                };
                if let Some((previous, total)) = groups.last_mut()
                    && *previous == base
                    && let Some(sum) = total.add(&exponent)
                {
                    *total = sum;
                    merged = true;
                    continue;
                }
                groups.push((base, exponent));
            }
            if merged || removed_identity {
                return Some(Collapse::Product(groups));
            }
        }
    }

    None
}

fn scalar_constant(egraph: &MathEGraph, eclass: Id, value: f64) -> bool {
    egraph[egraph.find(eclass)]
        .data
        .constant
        .as_ref()
        .is_some_and(|constant| constant.scalar_f64() == Some(value))
}

fn scalar_class(egraph: &MathEGraph, eclass: Id) -> bool {
    scalar_class_inner(egraph, eclass, &mut HashSet::new())
}

fn scalar_class_inner(egraph: &MathEGraph, eclass: Id, visited: &mut HashSet<Id>) -> bool {
    let eclass = egraph.find(eclass);
    if !visited.insert(eclass) {
        // A self-referential e-class through an identity rewrite is still
        // scalar if every other observation says so; avoid recursing forever.
        return true;
    }
    if let Some(value) = &egraph[eclass].data.constant {
        return matches!(
            value,
            Constant::Real(_) | Constant::Rational(_) | Constant::Complex(_)
        );
    }
    egraph[eclass].nodes.iter().all(|node| match node {
        Math::VecLit(_) | Math::Call(_, _) => false,
        _ => node
            .children()
            .iter()
            .all(|child| scalar_class_inner(egraph, *child, visited)),
    })
}

fn add_node(egraph: &MathEGraph, eclass: Id) -> Option<[Id; 2]> {
    egraph[egraph.find(eclass)]
        .nodes
        .iter()
        .find_map(|node| match node {
            Math::Add(children) => Some(*children),
            _ => None,
        })
}

fn mul_node(egraph: &MathEGraph, eclass: Id) -> Option<[Id; 2]> {
    egraph[egraph.find(eclass)]
        .nodes
        .iter()
        .find_map(|node| match node {
            Math::Mul(children) => Some(*children),
            _ => None,
        })
}

fn pow_constant(egraph: &MathEGraph, eclass: Id) -> Option<(Id, Constant)> {
    egraph[egraph.find(eclass)]
        .nodes
        .iter()
        .find_map(|node| match node {
            Math::Pow([base, exponent]) => {
                let exponent = egraph.find(*exponent);
                egraph[exponent].nodes.iter().find_map(|node| match node {
                    Math::Const(value) => Some((egraph.find(*base), value.clone())),
                    _ => None,
                })
            }
            _ => None,
        })
}

fn flatten_add(egraph: &MathEGraph, eclass: Id, visited: &mut HashSet<Id>, terms: &mut Vec<Id>) {
    let eclass = egraph.find(eclass);
    if !visited.insert(eclass) {
        terms.push(eclass);
        return;
    }
    match add_node(egraph, eclass) {
        Some([left, right]) => {
            flatten_add(egraph, left, visited, terms);
            flatten_add(egraph, right, visited, terms);
        }
        None => terms.push(eclass),
    }
}

fn flatten_mul(egraph: &MathEGraph, eclass: Id, visited: &mut HashSet<Id>, factors: &mut Vec<Id>) {
    let eclass = egraph.find(eclass);
    if !visited.insert(eclass) {
        factors.push(eclass);
        return;
    }
    match mul_node(egraph, eclass) {
        Some([left, right]) => {
            flatten_mul(egraph, left, visited, factors);
            flatten_mul(egraph, right, visited, factors);
        }
        None => factors.push(eclass),
    }
}

fn materialize(egraph: &mut MathEGraph, collapse: &Collapse) -> Id {
    match collapse {
        Collapse::Zero => egraph.add(Math::Const(Constant::real(0.0).unwrap())),
        Collapse::Sum(groups) => {
            let terms = groups
                .iter()
                .map(|(term, count)| {
                    if *count == 1 {
                        *term
                    } else {
                        let coefficient =
                            egraph.add(Math::Const(Constant::real(*count as f64).unwrap()));
                        egraph.add(Math::Mul([coefficient, *term]))
                    }
                })
                .collect::<Vec<_>>();
            if terms.len() == 1 {
                terms[0]
            } else {
                egraph.add(Math::AddN(AcArgs::new(terms)))
            }
        }
        Collapse::Product(groups) => {
            if groups.is_empty() {
                return egraph.add(Math::Const(Constant::real(1.0).unwrap()));
            }
            let factors = groups
                .iter()
                .map(|(base, exponent)| {
                    if *exponent == Constant::real(1.0).unwrap() {
                        *base
                    } else {
                        let exponent = egraph.add(Math::Const(exponent.clone()));
                        egraph.add(Math::Pow([*base, exponent]))
                    }
                })
                .collect::<Vec<_>>();
            fold_left(egraph, &factors, Math::Mul)
        }
    }
}

fn fold_left(egraph: &mut MathEGraph, ids: &[Id], make: impl Fn([Id; 2]) -> Math) -> Id {
    let mut ids = ids.iter().copied();
    let mut result = ids
        .next()
        .unwrap_or_else(|| egraph.add(Math::Const(Constant::real(0.0).unwrap())));
    for id in ids {
        result = egraph.add(make([result, id]));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Parser;

    #[test]
    fn materializes_an_nary_ac_sum_node() {
        let mut egraph = egg::EGraph::<Math, ConstantFolding>::default();
        let x = egraph.add(Math::Symbol("x".into()));
        let y = egraph.add(Math::Symbol("y".into()));
        let xx = egraph.add(Math::Add([x, x]));
        let xxx = egraph.add(Math::Add([xx, x]));
        let root = egraph.add(Math::Add([xxx, y]));
        egraph.rebuild();

        let collapse = find_collapse(&egraph, root).expect("repeated sum should collapse");
        let canonical = materialize(&mut egraph, &collapse);
        let class = egraph.find(canonical);
        assert!(
            egraph[class]
                .nodes
                .iter()
                .any(|node| matches!(node, Math::AddN(_))),
            "expected an AddN canonical node"
        );
    }

    #[test]
    fn collapses_repeated_sums_and_products() {
        let rules = vec![collapse_rewrite().unwrap()];
        for (input, expected) in [
            ("x + x + x", "3 * x"),
            ("x * x * x", "x^3"),
            ("x^2 * x^3", "x^5"),
        ] {
            let expression = Parser::new(input).parse_expression().unwrap();
            let runner = egg::Runner::<Math, ConstantFolding, ()>::default()
                .with_expr(&expression)
                .run(&rules);
            let root = runner.roots[0];
            let (_, best) = egg::Extractor::new(&runner.egraph, egg::AstSize).find_best(root);
            assert_eq!(crate::parser::pretty_recexpr(&best), expected, "{input}");
        }
    }
}
