//! The egg language used by the algebra engine.

use crate::ac_args::AcArgs;
use crate::constant::Constant;
use egg::{Id, Symbol, define_language};

define_language! {
    /// The expression language shared by expressions and rewrite rules.
    pub enum Math {
        Const(Constant),
        "+" = Add([Id; 2]),
        "+n" = AddN(AcArgs),
        "-" = Sub([Id; 2]),
        "*" = Mul([Id; 2]),
        "/" = Div([Id; 2]),
        "^" = Pow([Id; 2]),
        "neg" = Neg(Id),
        "vec" = VecLit(Box<[Id]>),
        Symbol(Symbol),
        Call(Symbol, Vec<Id>),
    }
}

impl std::str::FromStr for Math {
    type Err = String;

    fn from_str(_: &str) -> Result<Self, Self::Err> {
        Err("Math enodes cannot be parsed as a single condition value".to_string())
    }
}

define_language! {
    pub enum Cond {
        Math(Math),
        "==" = Eq([Id; 2]),
        "!=" = Ne([Id; 2]),
        "<" = Lt([Id; 2]),
        "<=" = Le([Id; 2]),
        ">" = Gt([Id; 2]),
        ">=" = Ge([Id; 2]),
        "and" = And([Id; 2]),
        "or" = Or([Id; 2]),
        "not" = Not(Id),
    }
}
