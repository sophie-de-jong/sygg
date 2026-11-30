//! A small symbolic algebra system built on top of egg.
//!
//! The public API is intentionally thin: [`AlgebraEngine`] owns the loaded
//! rewrite rules and variable bindings, and [`AlgebraEngine::evaluate`] returns
//! several cost-based simplifications of an input expression.

pub mod ac;
pub mod ac_args;
pub mod analysis;
pub mod condition;
pub mod constant;
pub mod engine;
pub mod error;
pub mod functions;
pub mod language;
pub mod lexer;
pub mod parser;
pub mod rewrite;

pub use analysis::{ConstantFolding, MathEGraph, MathRewrite};
pub use condition::{Condition, WhereType};
pub use constant::{ComplexNumber, Constant, Matrix, Rational, Real};
pub use egg::StopReason;
pub use engine::{AlgebraEngine, CostKind, EngineConfig, EnvValue, StrategyResult, UserFunction};
pub use error::{AlgebraError, ParseError, ParseErrors, Result, Span, pretty_error};
pub use language::{Cond, Math};
pub use lexer::{Token, TokenKind, Tokenizer};
pub use parser::{
    Binding, Parser, expression_symbols, pretty_recexpr, pretty_recexpr_approximate,
    pretty_recexpr_exact,
};
pub use rewrite::Rule;
