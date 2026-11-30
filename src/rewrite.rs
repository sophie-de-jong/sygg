//! Loading human-readable rewrite rules and bridging them into egg.

use core::fmt;
use std::collections::{HashMap, HashSet};

use egg::{
    Applier, ConditionalApplier, EGraph, ENodeOrVar, Id, Language, Pattern, PatternAst, RecExpr,
    Rewrite, Subst, Symbol, Var,
};

use crate::analysis::{ConstantFolding, MathEGraph, MathRewrite};
use crate::condition::{Condition, WhereType, where_matches, where_var};
use crate::constant::Constant;
use crate::error::{AlgebraError, Result};
use crate::language::Math;
use crate::parser::pretty_recexpr_exact;

/// A parsed rewrite rule from a rule file.
#[derive(Clone, Debug)]
pub struct Rule {
    pub name: String,
    pub lhs: RecExpr<Math>,
    pub rhs: RecExpr<Math>,
    pub condition: Option<Condition>,
    pub where_clause: Vec<(Symbol, WhereType)>,
    pub origin: String,
    pub enabled: bool,
    pub anonymous: bool,
    pub atoms: HashSet<Symbol>,
}

impl Rule {
    pub fn to_rewrite(&self) -> Result<MathRewrite> {
        self.to_bounded_rewrite(usize::MAX)
    }

    pub fn to_bounded_rewrite(&self, max_depth: usize) -> Result<MathRewrite> {
        let mut variables = HashMap::new();
        let lhs = to_pattern_ast(&self.lhs, &mut variables, &self.atoms);
        let rhs = to_pattern_ast(&self.rhs, &mut variables, &self.atoms);

        let searcher = Pattern::new(lhs);
        let applier = SafePatternApplier { ast: rhs };
        let applier = ConditionalApplier {
            condition: RuleCondition {
                condition: self.condition.clone(),
                where_clause: self.where_clause.clone(),
            },
            applier,
        };
        let applier = DepthBoundedApplier {
            inner: applier,
            rhs: self.rhs.clone(),
            max_depth,
        };
        Rewrite::new(self.name.clone(), searcher, applier)
            .map_err(|message| AlgebraError::Rule(format!("{}: {message}", self.name)))
    }
}

#[derive(Clone, Debug)]
struct RuleCondition {
    condition: Option<Condition>,
    where_clause: Vec<(Symbol, WhereType)>,
}

impl egg::Condition<Math, ConstantFolding> for RuleCondition {
    fn check(&self, egraph: &mut MathEGraph, eclass: Id, subst: &Subst) -> bool {
        if !self
            .condition
            .as_ref()
            .is_none_or(|condition| condition.check(egraph, eclass, subst))
        {
            return false;
        }

        self.where_clause
            .iter()
            .all(|(name, ty)| where_matches(egraph, subst, name.as_str(), *ty))
    }

    fn vars(&self) -> Vec<Var> {
        let mut vars = self
            .condition
            .as_ref()
            .map_or_else(Vec::new, Condition::collect_vars);
        for (name, _) in &self.where_clause {
            let variable = where_var(name.as_str());
            if !vars.contains(&variable) {
                vars.push(variable);
            }
        }
        vars
    }
}

/// Instantiates a rule's right-hand side but refuses to merge two e-classes
/// that already contain different constants.
///
/// Equality saturation normally never puts two different constants in the
/// same e-class.  Floating-point rounding and underflow can nevertheless
/// produce near-equal constants (ultimately including zero) for expressions
/// that are mathematically equal.  If such a class is then used as a pattern
/// constant, every rule with a literal `0` or `1` can match unrelated terms.
/// Keeping the one-constant-per-class invariant makes literal patterns sound.
struct SafePatternApplier {
    ast: PatternAst<Math>,
}

impl Applier<Math, ConstantFolding> for SafePatternApplier {
    fn apply_one(
        &self,
        egraph: &mut EGraph<Math, ConstantFolding>,
        eclass: Id,
        subst: &Subst,
        _searcher_ast: Option<&PatternAst<Math>>,
        _rule_name: Symbol,
    ) -> Vec<Id> {
        let mut ids = vec![Id::from(0); self.ast.len()];
        for (index, node) in self.ast.as_ref().iter().enumerate() {
            let id = match node {
                ENodeOrVar::Var(variable) => subst[*variable],
                ENodeOrVar::ENode(enode) => {
                    let instantiated = enode.clone().map_children(|child| ids[usize::from(child)]);
                    egraph.add(instantiated)
                }
            };
            ids[index] = id;
        }

        let Some(rhs) = ids.last().copied() else {
            return Vec::new();
        };
        if constants_conflict(egraph, rhs, eclass) {
            return Vec::new();
        }

        if egraph.union(rhs, eclass) {
            vec![eclass]
        } else {
            Vec::new()
        }
    }

    fn vars(&self) -> Vec<Var> {
        self.ast
            .as_ref()
            .iter()
            .filter_map(|node| match node {
                ENodeOrVar::Var(variable) => Some(*variable),
                ENodeOrVar::ENode(_) => None,
            })
            .collect()
    }

    fn get_pattern_ast(&self) -> Option<&PatternAst<Math>> {
        Some(&self.ast)
    }
}

fn constants_conflict(egraph: &MathEGraph, left: Id, right: Id) -> bool {
    let left = egraph.find(left);
    let right = egraph.find(right);
    if left == right {
        return false;
    }

    let mut constants = class_constants(egraph, left);
    constants.extend(class_constants(egraph, right));
    let Some(first) = constants.first() else {
        return false;
    };
    constants.iter().any(|constant| constant != first)
}

fn class_constants(egraph: &MathEGraph, id: Id) -> Vec<Constant> {
    let class = &egraph[egraph.find(id)];
    let explicit = class
        .nodes
        .iter()
        .filter_map(|node| match node {
            Math::Const(value) => Some(value.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if explicit.is_empty() {
        class.data.constant.iter().cloned().collect()
    } else {
        explicit
    }
}

/// Enforces the depth-bounded equality saturation rule application strategy
/// described by Zhang and Flatt (EGRAPHS 2023).
struct DepthBoundedApplier<A> {
    inner: A,
    rhs: RecExpr<Math>,
    max_depth: usize,
}

impl<A> Applier<Math, ConstantFolding> for DepthBoundedApplier<A>
where
    A: Applier<Math, ConstantFolding>,
{
    fn apply_one(
        &self,
        egraph: &mut EGraph<Math, ConstantFolding>,
        eclass: Id,
        subst: &Subst,
        searcher_ast: Option<&PatternAst<Math>>,
        rule_name: Symbol,
    ) -> Vec<Id> {
        if self.max_depth != usize::MAX
            && rhs_depth(&self.rhs, self.rhs.root(), egraph, subst)
                .is_some_and(|depth| depth > self.max_depth)
        {
            return Vec::new();
        }
        self.inner
            .apply_one(egraph, eclass, subst, searcher_ast, rule_name)
    }

    fn vars(&self) -> Vec<Var> {
        self.inner.vars()
    }

    fn get_pattern_ast(&self) -> Option<&PatternAst<Math>> {
        self.inner.get_pattern_ast()
    }
}

fn rhs_depth(
    expression: &RecExpr<Math>,
    id: Id,
    egraph: &MathEGraph,
    subst: &Subst,
) -> Option<usize> {
    match &expression[id] {
        Math::Const(_) => Some(1),
        Math::Symbol(name) => {
            let name = name.as_str();
            let full = if name.starts_with('?') && name.len() > 1 {
                name.to_string()
            } else {
                format!("?{name}")
            };
            let variable: Var = full.parse().ok()?;
            let id = subst.get(variable)?;
            Some(egraph[*id].data.depth)
        }
        Math::Add([a, b])
        | Math::Sub([a, b])
        | Math::Mul([a, b])
        | Math::Div([a, b])
        | Math::Pow([a, b]) => Some(
            1 + rhs_depth(expression, *a, egraph, subst)?
                .max(rhs_depth(expression, *b, egraph, subst)?),
        ),
        Math::AddN(args) => {
            let depth = args
                .as_slice()
                .iter()
                .map(|child| rhs_depth(expression, *child, egraph, subst))
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .max()
                .unwrap_or(0);
            Some(1 + depth)
        }
        Math::Neg(inner) => Some(1 + rhs_depth(expression, *inner, egraph, subst)?),
        Math::Call(_, args) => {
            let depth = args
                .iter()
                .map(|arg| rhs_depth(expression, *arg, egraph, subst))
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .max()
                .unwrap_or(0);
            Some(1 + depth)
        }
        Math::VecLit(args) => {
            let depth = args
                .iter()
                .map(|arg| rhs_depth(expression, *arg, egraph, subst))
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .max()
                .unwrap_or(0);
            Some(1 + depth)
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}: {} => {}",
            self.name,
            pretty_recexpr_exact(&self.lhs),
            pretty_recexpr_exact(&self.rhs)
        )?;
        if let Some(condition) = &self.condition {
            write!(f, " if {condition}")?;
        }
        if !self.where_clause.is_empty() {
            write!(f, " where ")?;
            for (index, (name, ty)) in self.where_clause.iter().enumerate() {
                if index > 0 {
                    write!(f, ", ")?;
                }
                write!(f, "{name}: {ty}")?;
            }
        }
        Ok(())
    }
}

fn variable_for(name: &str, variables: &mut HashMap<String, Var>) -> Var {
    let full_name = if name.starts_with('?') && name.len() > 1 {
        name.to_string()
    } else {
        format!("?{name}")
    };
    *variables.entry(full_name.clone()).or_insert_with(|| {
        full_name
            .parse::<Var>()
            .expect("generated variable is valid")
    })
}

fn to_pattern_ast(
    expression: &RecExpr<Math>,
    variables: &mut HashMap<String, Var>,
    atoms: &HashSet<Symbol>,
) -> PatternAst<Math> {
    let mut pattern = PatternAst::default();
    add_pattern(
        expression,
        expression.root(),
        &mut pattern,
        variables,
        atoms,
    );
    pattern
}

fn add_pattern(
    expression: &RecExpr<Math>,
    id: Id,
    pattern: &mut PatternAst<Math>,
    variables: &mut HashMap<String, Var>,
    atoms: &HashSet<Symbol>,
) -> Id {
    match &expression[id] {
        Math::Symbol(name) if atoms.contains(name) => {
            pattern.add(ENodeOrVar::ENode(Math::Symbol(*name)))
        }
        Math::Symbol(name) => pattern.add(ENodeOrVar::Var(variable_for(name.as_str(), variables))),
        node => {
            let mapped = node
                .clone()
                .map_children(|child| add_pattern(expression, child, pattern, variables, atoms));
            pattern.add(ENodeOrVar::ENode(mapped))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Parser;

    #[test]
    fn identity_factor_does_not_trigger_repeat_combine() {
        use super::{ConstantFolding, Math};
        use crate::condition::where_var;
        use egg::{Condition as _, EGraph, Subst};

        let rules = Parser::new(
            "combine-repeat-left: (a * b) * a => (a ^ 2) * b if a != 1 and b != 1 where a: scalar, b: scalar",
        )
        .parse_rules()
        .unwrap();
        let rule = &rules[0];
        let condition = super::RuleCondition {
            condition: rule.condition.clone(),
            where_clause: rule.where_clause.clone(),
        };

        let mut egraph = EGraph::<Math, ConstantFolding>::default();
        let x = egraph.add(Math::Symbol("x".into()));
        let y = egraph.add(Math::Symbol("y".into()));
        let one = egraph.add(Math::Const(super::Constant::real(1.0).unwrap()));
        let product = egraph.add(Math::Mul([x, one]));
        let repeated = egraph.add(Math::Mul([product, x]));
        egraph.rebuild();

        let mut subst = Subst::default();
        subst.insert(where_var("a"), x);
        subst.insert(where_var("b"), one);
        assert!(!condition.check(&mut egraph, repeated, &subst));

        let mut subst = Subst::default();
        subst.insert(where_var("a"), x);
        subst.insert(where_var("b"), y);
        assert!(condition.check(&mut egraph, repeated, &subst));
    }

    #[test]
    fn parses_named_rules() {
        let rules = Parser::new("commute: x + y => y + x\nidentity: z => z\n")
            .parse_rules()
            .unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].name, "commute");
        assert_eq!(rules[1].name, "identity");
    }

    #[test]
    fn rejects_unnamed_rules() {
        let errors = Parser::new("x * 0 => 0").parse_rules().unwrap_err();
        assert!(errors.to_string().contains("rule files require a name"));
    }

    #[test]
    fn parses_bidirectional_rules() {
        let rules = Parser::new("flip: x + y <=> y + x").parse_rules().unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].name, "flip-rev");
    }

    #[test]
    fn parses_conditional_rules() {
        let rules = Parser::new("div: a / a => 1 if a != 0")
            .parse_rules()
            .unwrap();
        assert!(rules[0].condition.is_some());
        assert!(rules[0].to_rewrite().is_ok());
    }

    #[test]
    fn conditions_survive_bidirectional_rules() {
        let rules = Parser::new("flip: x + y <=> y + x if x != 0")
            .parse_rules()
            .unwrap();
        assert_eq!(rules.len(), 2);
        assert!(rules.iter().all(|rule| rule.condition.is_some()));
    }
}
