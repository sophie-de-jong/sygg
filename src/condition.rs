//! A condition language and evaluator for rewrite rules.
//!
//! Values use the same `Math` nodes as ordinary expressions. Comparisons
//! and boolean combinators are condition-specific nodes; `where` constraints
//! are checked against the matched e-classes at rule application time.

use std::fmt;

use egg::{Condition as EggCondition, Id, RecExpr, Subst, Var};

use crate::analysis::{ConstantFolding, MathEGraph};
use crate::constant::Constant;
use crate::functions::Function;
use crate::language::{Cond, Math};

#[derive(Clone, Debug)]
pub struct Condition {
    pub expression: RecExpr<Cond>,
}

impl Condition {
    pub fn collect_vars(&self) -> Vec<Var> {
        let mut vars = Vec::new();
        for node in self.expression.as_ref() {
            if let Cond::Math(Math::Symbol(name)) = node {
                let variable = variable_for(name.as_str());
                if !vars.contains(&variable) {
                    vars.push(variable);
                }
            }
        }
        vars
    }

    fn evaluate(&self, egraph: &MathEGraph, subst: &Subst) -> bool {
        eval_bool(&self.expression, self.expression.root(), egraph, subst)
    }
}

impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_condition(&self.expression, self.expression.root(), 0, f)
    }
}

impl EggCondition<Math, ConstantFolding> for Condition {
    fn check(&self, egraph: &mut MathEGraph, _eclass: Id, subst: &Subst) -> bool {
        self.evaluate(egraph, subst)
    }

    fn vars(&self) -> Vec<Var> {
        self.collect_vars()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueType {
    Unknown,
    Scalar,
    Vector,
    Matrix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WhereType {
    Const,
    Scalar,
    Real,
    Integer,
    Complex,
    Vector,
    Matrix,
}

impl fmt::Display for WhereType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Const => "const",
            Self::Scalar => "scalar",
            Self::Real => "real",
            Self::Integer => "integer",
            Self::Complex => "complex",
            Self::Vector => "vector",
            Self::Matrix => "matrix",
        })
    }
}

impl std::str::FromStr for WhereType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(match value {
            "const" => Self::Const,
            "scalar" => Self::Scalar,
            "real" | "num" => Self::Real,
            "integer" => Self::Integer,
            "complex" => Self::Complex,
            "vec" | "vector" => Self::Vector,
            "mat" | "matrix" => Self::Matrix,
            _ => return Err(format!("unknown type `{value}`")),
        })
    }
}

fn eval_bool(expression: &RecExpr<Cond>, id: Id, egraph: &MathEGraph, subst: &Subst) -> bool {
    match &expression[id] {
        Cond::Eq([left, right]) => compare_eq(
            eval_value(expression, *left, egraph, subst),
            eval_value(expression, *right, egraph, subst),
        ),
        Cond::Ne([left, right]) => !compare_eq(
            eval_value(expression, *left, egraph, subst),
            eval_value(expression, *right, egraph, subst),
        ),
        Cond::Lt([left, right]) => compare_order(
            eval_value(expression, *left, egraph, subst),
            eval_value(expression, *right, egraph, subst),
            |left, right| left < right,
        ),
        Cond::Le([left, right]) => compare_order(
            eval_value(expression, *left, egraph, subst),
            eval_value(expression, *right, egraph, subst),
            |left, right| left <= right,
        ),
        Cond::Gt([left, right]) => compare_order(
            eval_value(expression, *left, egraph, subst),
            eval_value(expression, *right, egraph, subst),
            |left, right| left > right,
        ),
        Cond::Ge([left, right]) => compare_order(
            eval_value(expression, *left, egraph, subst),
            eval_value(expression, *right, egraph, subst),
            |left, right| left >= right,
        ),
        Cond::And([left, right]) => {
            eval_bool(expression, *left, egraph, subst)
                && eval_bool(expression, *right, egraph, subst)
        }
        Cond::Or([left, right]) => {
            eval_bool(expression, *left, egraph, subst)
                || eval_bool(expression, *right, egraph, subst)
        }
        Cond::Not(inner) => !eval_bool(expression, *inner, egraph, subst),
        Cond::Math(_) => false,
    }
}

fn eval_value(
    expression: &RecExpr<Cond>,
    id: Id,
    egraph: &MathEGraph,
    subst: &Subst,
) -> Option<Constant> {
    let Cond::Math(node) = &expression[id] else {
        return None;
    };

    match node {
        Math::Const(value) => Some(value.clone()),
        Math::Symbol(name) => {
            let variable = variable_for(name.as_str());
            let id = subst.get(variable)?;
            egraph[*id].data.constant.clone()
        }
        Math::Add([left, right]) => eval_value(expression, *left, egraph, subst)?
            .add(&eval_value(expression, *right, egraph, subst)?),
        Math::AddN(args) => {
            let mut children = args.as_slice().iter();
            let mut total = eval_value(expression, *children.next()?, egraph, subst)?;
            for child in children {
                total = total.add(&eval_value(expression, *child, egraph, subst)?)?;
            }
            Some(total)
        }
        Math::Sub([left, right]) => eval_value(expression, *left, egraph, subst)?
            .sub(&eval_value(expression, *right, egraph, subst)?),
        Math::Mul([left, right]) => eval_value(expression, *left, egraph, subst)?
            .mul(&eval_value(expression, *right, egraph, subst)?),
        Math::Div([left, right]) => eval_value(expression, *left, egraph, subst)?
            .div(&eval_value(expression, *right, egraph, subst)?),
        Math::Pow([left, right]) => eval_value(expression, *left, egraph, subst)?
            .pow(&eval_value(expression, *right, egraph, subst)?),
        Math::Neg(inner) => eval_value(expression, *inner, egraph, subst)?.neg(),
        Math::Call(name, arguments) => {
            let function: Function = name.as_str().parse().ok()?;
            let arguments = arguments
                .iter()
                .map(|argument| eval_value(expression, *argument, egraph, subst))
                .collect::<Option<Vec<_>>>()?;
            function.eval(&arguments)
        }
        Math::VecLit(items) => {
            let values = items
                .iter()
                .map(|item| eval_value(expression, *item, egraph, subst))
                .collect::<Option<Vec<_>>>()?;
            constant_from_values(values)
        }
    }
}

fn class_type(egraph: &MathEGraph, id: Id) -> ValueType {
    if let Some(value) = &egraph[id].data.constant {
        return constant_type(value);
    }

    for node in &egraph[id].nodes {
        if let Math::VecLit(items) = node {
            let nested = items
                .iter()
                .any(|child| class_type(egraph, *child) == ValueType::Vector);
            return if nested {
                ValueType::Matrix
            } else {
                ValueType::Vector
            };
        }
    }
    ValueType::Unknown
}

fn constant_type(value: &Constant) -> ValueType {
    match value {
        Constant::Real(_) | Constant::Rational(_) | Constant::Complex(_) => ValueType::Scalar,
        Constant::Vector(_) => ValueType::Vector,
        Constant::Matrix(_) => ValueType::Matrix,
    }
}

fn compare_eq(left: Option<Constant>, right: Option<Constant>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => {
            if let (Some(left), Some(right)) = (left.scalar_f64(), right.scalar_f64()) {
                left == right
            } else {
                left == right
            }
        }
        _ => false,
    }
}

fn compare_order(
    left: Option<Constant>,
    right: Option<Constant>,
    compare: impl FnOnce(f64, f64) -> bool,
) -> bool {
    let (Some(left), Some(right)) = (
        left.as_ref().and_then(constant_as_f64),
        right.as_ref().and_then(constant_as_f64),
    ) else {
        return false;
    };
    compare(left, right)
}

fn constant_as_f64(value: &Constant) -> Option<f64> {
    match value {
        Constant::Real(value) => Some(value.get()),
        Constant::Rational(value) => value.to_f64(),
        _ => None,
    }
}

fn constant_from_values(values: Vec<Constant>) -> Option<Constant> {
    if values.is_empty() {
        return Some(Constant::Vector(Vec::new()));
    }
    if values
        .iter()
        .all(|value| matches!(value, Constant::Real(_)))
    {
        return Some(Constant::Vector(
            values
                .into_iter()
                .map(|value| match value {
                    Constant::Real(value) => value,
                    _ => unreachable!(),
                })
                .collect(),
        ));
    }
    None
}

pub fn where_matches(egraph: &MathEGraph, subst: &Subst, name: &str, expected: WhereType) -> bool {
    let variable = variable_for(name);
    let Some(id) = subst.get(variable) else {
        return false;
    };
    let id = egraph.find(*id);
    let constant = egraph[id].data.constant.clone();
    let actual = class_type(egraph, id);

    match expected {
        WhereType::Const => constant.is_some(),
        WhereType::Scalar => matches!(actual, ValueType::Scalar | ValueType::Unknown),
        WhereType::Real => matches!(constant, Some(Constant::Real(_) | Constant::Rational(_))),
        WhereType::Integer => {
            matches!(
                constant,
                Some(Constant::Real(value))
                    if value.is_exact() && value.get().fract() == 0.0
            ) || matches!(constant, Some(Constant::Rational(value)) if value.is_integer())
        }
        WhereType::Complex => matches!(constant, Some(Constant::Complex(_))),
        WhereType::Vector => actual == ValueType::Vector,
        WhereType::Matrix => actual == ValueType::Matrix,
    }
}

pub fn where_var(name: &str) -> Var {
    variable_for(name)
}

fn variable_for(name: &str) -> Var {
    let name = if name.starts_with('?') && name.len() > 1 {
        name.to_string()
    } else {
        format!("?{name}")
    };
    name.parse::<Var>().expect("condition variable is valid")
}

fn fmt_condition(
    expression: &RecExpr<Cond>,
    id: Id,
    parent_precedence: u8,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let precedence = condition_precedence(&expression[id]);
    let parentheses = precedence < parent_precedence;
    if parentheses {
        f.write_str("(")?;
    }

    match &expression[id] {
        Cond::Math(math) => fmt_math(expression, math, 0, f)?,
        Cond::Eq([left, right]) => {
            fmt_value(expression, *left, 0, f)?;
            f.write_str(" == ")?;
            fmt_value(expression, *right, 0, f)?;
        }
        Cond::Ne([left, right]) => {
            fmt_value(expression, *left, 0, f)?;
            f.write_str(" != ")?;
            fmt_value(expression, *right, 0, f)?;
        }
        Cond::Lt([left, right]) => {
            fmt_value(expression, *left, 0, f)?;
            f.write_str(" < ")?;
            fmt_value(expression, *right, 0, f)?;
        }
        Cond::Le([left, right]) => {
            fmt_value(expression, *left, 0, f)?;
            f.write_str(" <= ")?;
            fmt_value(expression, *right, 0, f)?;
        }
        Cond::Gt([left, right]) => {
            fmt_value(expression, *left, 0, f)?;
            f.write_str(" > ")?;
            fmt_value(expression, *right, 0, f)?;
        }
        Cond::Ge([left, right]) => {
            fmt_value(expression, *left, 0, f)?;
            f.write_str(" >= ")?;
            fmt_value(expression, *right, 0, f)?;
        }
        Cond::And([left, right]) => {
            fmt_condition(expression, *left, 2, f)?;
            f.write_str(" and ")?;
            fmt_condition(expression, *right, 2, f)?;
        }
        Cond::Or([left, right]) => {
            fmt_condition(expression, *left, 1, f)?;
            f.write_str(" or ")?;
            fmt_condition(expression, *right, 1, f)?;
        }
        Cond::Not(inner) => {
            f.write_str("not ")?;
            fmt_condition(expression, *inner, 3, f)?;
        }
    }

    if parentheses {
        f.write_str(")")?;
    }
    Ok(())
}

fn fmt_value(
    expression: &RecExpr<Cond>,
    id: Id,
    parent_precedence: u8,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let Cond::Math(node) = &expression[id] else {
        return f.write_str("<condition>");
    };
    fmt_math(expression, node, parent_precedence, f)
}

fn fmt_math(
    expression: &RecExpr<Cond>,
    node: &Math,
    parent_precedence: u8,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let precedence = math_precedence(node);
    let parentheses = precedence < parent_precedence;
    if parentheses {
        f.write_str("(")?;
    }

    match node {
        Math::Const(value) => write!(f, "{value}")?,
        Math::Symbol(name) => f.write_str(name.as_str().trim_start_matches('?'))?,
        Math::Add([left, right]) => {
            fmt_value(expression, *left, 1, f)?;
            f.write_str(" + ")?;
            fmt_value(expression, *right, 1, f)?;
        }
        Math::AddN(args) => {
            for (index, child) in args.as_slice().iter().enumerate() {
                if index > 0 {
                    f.write_str(" + ")?;
                }
                fmt_value(expression, *child, 1, f)?;
            }
        }
        Math::Sub([left, right]) => {
            fmt_value(expression, *left, 1, f)?;
            f.write_str(" - ")?;
            fmt_value(expression, *right, 2, f)?;
        }
        Math::Mul([left, right]) => {
            fmt_value(expression, *left, 2, f)?;
            f.write_str(" * ")?;
            fmt_value(expression, *right, 2, f)?;
        }
        Math::Div([left, right]) => {
            fmt_value(expression, *left, 2, f)?;
            f.write_str(" / ")?;
            fmt_value(expression, *right, 3, f)?;
        }
        Math::Pow([left, right]) => {
            fmt_value(expression, *left, 4, f)?;
            f.write_str("^")?;
            fmt_value(expression, *right, 5, f)?;
        }
        Math::Neg(inner) => {
            f.write_str("-")?;
            fmt_value(expression, *inner, 3, f)?;
        }
        Math::Call(name, arguments) => {
            write!(f, "{name}(")?;
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                fmt_value(expression, *argument, 0, f)?;
            }
            f.write_str(")")?;
        }
        Math::VecLit(items) => {
            f.write_str("[")?;
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                fmt_value(expression, *item, 0, f)?;
            }
            f.write_str("]")?;
        }
    }

    if parentheses {
        f.write_str(")")?;
    }
    Ok(())
}

fn condition_precedence(node: &Cond) -> u8 {
    match node {
        Cond::Or(_) => 1,
        Cond::And(_) => 2,
        Cond::Not(_) => 3,
        Cond::Eq(_) | Cond::Ne(_) | Cond::Lt(_) | Cond::Le(_) | Cond::Gt(_) | Cond::Ge(_) => 4,
        Cond::Math(_) => 0,
    }
}

fn math_precedence(node: &Math) -> u8 {
    match node {
        Math::Const(_) | Math::Symbol(_) => 5,
        Math::Neg(_) => 3,
        Math::Add(_) | Math::AddN(_) | Math::Sub(_) => 1,
        Math::Mul(_) | Math::Div(_) => 2,
        Math::Pow(_) => 4,
        Math::Call(_, _) | Math::VecLit(_) => 5,
    }
}

#[cfg(test)]
mod tests {
    use egg::EGraph;

    use crate::Parser;

    use super::*;

    fn parse_condition(input: &str) -> Condition {
        Parser::new(input).parse_condition().expect("parse error")
    }

    #[test]
    fn parses_arithmetic_values() {
        let condition = parse_condition("a ^ 2 + b * 2 <= 10");
        assert_eq!(condition.collect_vars().len(), 2);
        assert_eq!(condition.to_string(), "a^2 + b * 2 <= 10");
    }

    #[test]
    fn parses_parenthesised_arithmetic_comparisons() {
        let condition = parse_condition("(a + 1) * 2 > 3");
        assert_eq!(condition.to_string(), "(a + 1) * 2 > 3");
    }

    #[test]
    fn parses_boolean_precedence() {
        let condition = parse_condition("a != 0 or b != 0 and c > 1");
        assert_eq!(condition.to_string(), "a != 0 or b != 0 and c > 1");
    }

    #[test]
    fn numeric_equality_matches_exact_rationals() {
        let mut egraph = MathEGraph::default();
        let real = egraph.add(Math::Const(Constant::real(0.5).unwrap()));
        egraph.rebuild();

        let condition = parse_condition("a == 1/2");
        let mut subst = Subst::default();
        subst.insert(variable_for("a"), real);
        assert!(condition.check(&mut egraph, real, &subst));
    }

    #[test]
    fn integer_rejects_approximate_reals() {
        let mut egraph = EGraph::<Math, ConstantFolding>::default();
        let approximate = egraph.add(Math::Const(Constant::approximate(2.0).unwrap()));
        let exact = egraph.add(Math::Const(Constant::real(2.0).unwrap()));
        egraph.rebuild();

        let mut subst = Subst::default();
        subst.insert(variable_for("a"), approximate);
        assert!(!where_matches(&egraph, &subst, "a", WhereType::Integer));

        let mut subst = Subst::default();
        subst.insert(variable_for("a"), exact);
        assert!(where_matches(&egraph, &subst, "a", WhereType::Integer));
    }

    #[test]
    fn parses_function_values_and_vector_comparisons() {
        let condition = parse_condition("sin(x) ^ 2 + cos(x) ^ 2 == 1");
        assert_eq!(condition.to_string(), "sin(x)^2 + cos(x)^2 == 1");

        let condition = parse_condition("[1, 2] == [1, 2]");
        assert_eq!(condition.to_string(), "[1, 2] == [1, 2]");
    }
}
