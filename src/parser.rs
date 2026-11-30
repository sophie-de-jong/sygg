//! Unified streaming tokenizer and parser for expressions, conditions and rules.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use egg::{Id, Language, RecExpr, Symbol};

use crate::Cond;
use crate::condition::{Condition, WhereType};
use crate::constant::{Constant, Matrix, Real};
use crate::error::{Expected, ParseError, ParseErrors, Span};
use crate::functions::Function;
use crate::language::Math;
use crate::lexer::{Token, TokenKind, Tokenizer};
use crate::rewrite::Rule;

#[derive(Clone, Debug)]
pub enum Binding {
    Variable {
        name: String,
        value: RecExpr<Math>,
    },
    Function {
        name: String,
        params: Vec<String>,
        body: RecExpr<Math>,
    },
}

pub fn expression_symbols(expression: &RecExpr<Math>) -> HashSet<Symbol> {
    expression
        .as_ref()
        .iter()
        .filter_map(|node| match node {
            Math::Symbol(symbol) => Some(*symbol),
            _ => None,
        })
        .collect()
}

fn constant_from_items(expression: &RecExpr<Math>, items: &[Id]) -> Option<Constant> {
    if items.is_empty() {
        return Some(Constant::Vector(Vec::new()));
    }

    let values = items
        .iter()
        .map(|id| match &expression[*id] {
            Math::Const(value) => Some(value.clone()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;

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

    if values
        .iter()
        .all(|value| matches!(value, Constant::Vector(_)))
    {
        let rows = values
            .into_iter()
            .map(|value| match value {
                Constant::Vector(row) => row,
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        return Matrix::from_rows(rows).map(Constant::Matrix);
    }

    None
}

fn constant_matrix_from_rows(expression: &RecExpr<Math>, rows: &[Vec<Id>]) -> Option<Matrix> {
    let rows = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|id| match &expression[*id] {
                    Math::Const(Constant::Real(value)) => Some(*value),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()?;
    Matrix::from_rows(rows)
}

#[derive(Clone)]
pub struct Parser<'a> {
    tokenizer: Tokenizer<'a>,
    peeked: Option<Token<'a>>,
    path: Option<PathBuf>,
    vars: HashMap<String, Span>,
    visited: HashSet<String>,
    atoms: HashSet<Symbol>,
    nesting: usize,
}

impl<'a> Parser<'a> {
    pub fn new(source: &'a str) -> Self {
        let tokenizer = Tokenizer::new(source);
        Self {
            tokenizer,
            peeked: None,
            path: None,
            vars: HashMap::new(),
            visited: HashSet::new(),
            atoms: HashSet::new(),
            nesting: 0,
        }
    }

    pub fn with_path(source: &'a str, path: impl Into<PathBuf>) -> Self {
        let tokenizer = Tokenizer::new(source);
        Self {
            tokenizer,
            peeked: None,
            path: Some(path.into()),
            vars: HashMap::new(),
            visited: HashSet::new(),
            atoms: HashSet::new(),
            nesting: 0,
        }
    }

    pub fn parse_expression(&mut self) -> Result<RecExpr<Math>, ParseError> {
        let mut ast = RecExpr::default();
        self.vars.clear();
        self.visited.clear();
        self.atoms.clear();
        self.parse_expr(&mut ast, 0)?;
        self.expect_eof()?;
        Ok(ast)
    }

    pub fn parse_let(&mut self) -> Result<Binding, ParseError> {
        if self.peek().kind != TokenKind::Let {
            return Err(self.expected_error(&[Expected::Literal("let")]));
        }
        self.next();

        let token = self.next();
        if token.kind != TokenKind::Ident {
            return Err(self.error_token(token, "expected a variable name"));
        }
        let name = token.lexeme.to_string();

        if self.peek().kind == TokenKind::LParen {
            self.next();
            let mut params = Vec::new();
            if self.peek().kind != TokenKind::RParen {
                loop {
                    let parameter = self.next();
                    if parameter.kind != TokenKind::Ident {
                        return Err(self.error_token(parameter, "expected a parameter name"));
                    }
                    if params.iter().any(|existing| existing == parameter.lexeme) {
                        return Err(self.error_token(
                            parameter,
                            format!("duplicate parameter `{}`", parameter.lexeme),
                        ));
                    }
                    params.push(parameter.lexeme.to_string());

                    if self.peek().kind == TokenKind::Comma {
                        self.next();
                        continue;
                    }
                    break;
                }
            }
            self.expect(TokenKind::RParen, &[Expected::Literal(")")])?;

            let token = self.next();
            if token.kind != TokenKind::Eq {
                return Err(self.expected_error(&[Expected::Literal("=")]));
            }

            let body = self.parse_expression()?;
            if let Some((variable, span)) = self
                .vars
                .iter()
                .find(|(variable, _)| !params.contains(variable) && variable.as_str() != "i")
            {
                return Err(self
                    .error_span(*span, format!("unbound variable `{variable}`"))
                    .with_help("function bodies may only reference their parameters"));
            }

            return Ok(Binding::Function { name, params, body });
        }

        let token = self.next();
        if token.kind != TokenKind::Eq {
            return Err(self.expected_error(&[Expected::Literal("=")]));
        }
        let value = self.parse_expression()?;
        Ok(Binding::Variable { name, value })
    }

    pub fn parse_condition(&mut self) -> Result<Condition, ParseError> {
        let mut ast = RecExpr::default();
        let mut spans = Vec::new();
        self.vars.clear();
        self.visited.clear();
        self.parse_condition_expr(&mut ast, &mut spans, 0)?;
        self.validate_condition(&ast, &spans)?;
        self.expect_eof()?;
        Ok(Condition { expression: ast })
    }

    pub fn parse_rules(&mut self) -> Result<Vec<Rule>, ParseErrors> {
        let mut rules = Vec::new();
        let mut errors = Vec::new();

        loop {
            while self.peek().kind == TokenKind::Eol {
                self.next();
            }
            if self.peek().kind == TokenKind::Eof {
                break;
            }

            match self.parse_rule() {
                Ok(mut parsed) => rules.append(&mut parsed),
                Err(error) => {
                    errors.push(error);
                    self.skip_to_next_eol();
                }
            }
        }

        if errors.is_empty() {
            Ok(rules)
        } else {
            Err(ParseErrors::new(errors))
        }
    }

    pub fn parse_rule(&mut self) -> Result<Vec<Rule>, ParseError> {
        let name = self.parse_rule_name()?;
        self.parse_rule_body(name, false)
    }

    pub fn parse_anonymous_rule(&mut self) -> Result<Vec<Rule>, ParseError> {
        self.parse_rule_body(String::new(), true)
    }

    fn parse_rule_body(&mut self, name: String, anonymous: bool) -> Result<Vec<Rule>, ParseError> {
        self.vars.clear();
        self.visited.clear();
        let mut lhs = RecExpr::default();
        self.parse_expr(&mut lhs, 0)?;
        let lhs_vars = self.vars.clone();

        let token = self.next();
        let bidirectional = match token.kind {
            TokenKind::Arrow => false,
            TokenKind::Iff => true,
            _ => {
                return Err(self
                    .error_token(token, "unexpected token")
                    .with_expected(&[Expected::Literal("=>"), Expected::Literal("<=>")]));
            }
        };

        self.visited.clear();
        let mut rhs = RecExpr::default();
        self.parse_expr(&mut rhs, 0)?;

        // Check for variables introduced on the RHS.
        if let Some((variable, span)) = self
            .vars
            .iter()
            .find(|(variable, _)| !lhs_vars.contains_key(*variable))
        {
            return Err(self
                .error_span(*span, format!("unbound variable `{variable}`"))
                .with_help(format!(
                    "add `{variable}` to the left-hand side or remove it from the right-hand side"
                )));
        }

        // Check that all LHS variables are used on the RHS of bidirectional rules.
        if bidirectional && self.visited.len() < lhs_vars.len() {
            let (variable, span) = lhs_vars
                .iter()
                .find(|(variable, _)| !self.visited.contains(*variable))
                .unwrap();

            return Err(self
                .error_span(*span, format!("unbound variable `{variable}`"))
                .with_help(format!(
                    "add `{variable}` to the right-hand side of this bidirectional rule"
                )));
        }

        let mut saw_eol = false;
        while self.peek().kind == TokenKind::Eol {
            self.next();
            saw_eol = true;
        }

        // Parse the optional condition.
        let condition = if self.peek().kind == TokenKind::If {
            self.next();

            let mut condition_ast = RecExpr::default();
            let mut condition_spans = Vec::new();

            self.visited.clear();
            self.parse_condition_expr(&mut condition_ast, &mut condition_spans, 0)?;
            self.validate_condition(&condition_ast, &condition_spans)?;

            // Check for variables introduced in the condition.
            if let Some((variable, span)) = self
                .vars
                .iter()
                .find(|(variable, _)| !lhs_vars.contains_key(*variable))
            {
                return Err(self
                    .error_span(*span, format!("unbound variable `{variable}`"))
                    .with_help(format!(
                        "add `{variable}` to the left-hand side or remove it from the condition"
                    )));
            }

            Some(Condition {
                expression: condition_ast,
            })
        } else {
            None
        };

        let mut saw_eol_after_condition = false;
        if condition.is_some() {
            while self.peek().kind == TokenKind::Eol {
                self.next();
                saw_eol_after_condition = true;
            }
        }

        let where_clause = if self.peek().kind == TokenKind::Where {
            self.next();
            self.parse_where_clause(&lhs_vars)?
        } else {
            Vec::new()
        };

        if !where_clause.is_empty() {
            let token = self.peek();
            if token.kind != TokenKind::Eol && token.kind != TokenKind::Eof {
                return Err(self
                    .error_token(token, "unexpected token")
                    .with_expected(&[Expected::Description("end of line")]));
            }
        } else if condition.is_some() {
            let token = self.peek();
            if !saw_eol_after_condition
                && token.kind != TokenKind::Eol
                && token.kind != TokenKind::Eof
            {
                return Err(self
                    .error_token(token, "unexpected token")
                    .with_expected(&[Expected::Description("end of line")]));
            }
        } else {
            let token = self.peek();
            if !saw_eol && token.kind != TokenKind::Eol && token.kind != TokenKind::Eof {
                return Err(self
                    .error_token(token, "unexpected token")
                    .with_expected(&[Expected::Description("end of line")]));
            }
        }

        let origin = self.path.as_ref().map_or_else(
            || "sandbox".into(),
            |path| path.to_string_lossy().into_owned(),
        );

        let mut rules = Vec::new();

        if bidirectional {
            rules.push(Rule {
                name: format!("{name}-rev"),
                lhs: rhs.clone(),
                rhs: lhs.clone(),
                condition: condition.clone(),
                where_clause: where_clause.clone(),
                origin: origin.clone(),
                enabled: true,
                anonymous,
                atoms: self.atoms.clone(),
            });
        }

        rules.push(Rule {
            name,
            lhs,
            rhs,
            condition,
            where_clause,
            origin,
            enabled: true,
            anonymous,
            atoms: self.atoms.clone(),
        });

        Ok(rules)
    }

    fn parse_where_clause(
        &mut self,
        lhs_vars: &HashMap<String, Span>,
    ) -> Result<Vec<(Symbol, WhereType)>, ParseError> {
        let mut clauses = Vec::new();
        let mut seen = HashSet::new();

        loop {
            let name = self.next();
            if name.kind != TokenKind::Ident {
                return Err(self
                    .error_token(name, "expected a variable name in `where`")
                    .with_expected(&[Expected::Description("a variable name")]));
            }
            if !lhs_vars.contains_key(name.lexeme) {
                return Err(self
                    .error_token(
                        name,
                        format!("`{}` is not bound on the left-hand side", name.lexeme),
                    )
                    .with_help("where clauses may only mention LHS pattern variables"));
            }
            if !seen.insert(name.lexeme.to_string()) {
                return Err(self.error_token(
                    name,
                    format!("duplicate `where` binding for `{}`", name.lexeme),
                ));
            }

            self.expect(TokenKind::Colon, &[Expected::Literal(":")])?;

            let type_token = self.next();
            if type_token.kind != TokenKind::Ident {
                return Err(self
                    .error_token(type_token, "expected a type name")
                    .with_expected(&[Expected::Description("a type name")]));
            }
            let ty = type_token.lexeme.parse::<WhereType>().map_err(|message| {
                self.error_token(type_token, message)
                    .with_expected(&[Expected::Description(
                        "const, scalar, real, integer, complex, vector, or matrix",
                    )])
            })?;
            clauses.push((Symbol::from(name.lexeme), ty));

            if self.peek().kind == TokenKind::Comma {
                self.next();
                continue;
            }
            break;
        }

        Ok(clauses)
    }

    fn parse_rule_name(&mut self) -> Result<String, ParseError> {
        let first = self.next();
        if first.kind != TokenKind::Ident {
            return Err(self
                .error_token(first, "expected a rule name")
                .with_expected(&[Expected::Description("a rule name")]));
        }

        let mut name = first.lexeme.to_string();
        while self.peek().kind == TokenKind::Minus {
            self.next();
            let segment = self.next();
            if segment.kind != TokenKind::Ident {
                return Err(self
                    .error_token(segment, "expected a name segment after `-`")
                    .with_expected(&[Expected::Description("a rule name")]));
            }
            name.push('-');
            name.push_str(segment.lexeme);
        }

        if self.peek().kind != TokenKind::Colon {
            return Err(self
                .expected_error(&[Expected::Literal(":")])
                .with_help("rule files require a name, for example `my-rule: ...`"));
        }
        self.next();

        Ok(name)
    }

    fn skip_to_next_eol(&mut self) {
        while !matches!(self.peek().kind, TokenKind::Eol | TokenKind::Eof) {
            self.next();
        }
        if self.peek().kind == TokenKind::Eol {
            self.next();
        }
    }

    fn enter_nesting(&mut self) -> Result<(), ParseError> {
        const MAX_NESTING: usize = 128;
        if self.nesting >= MAX_NESTING {
            let token = self.peek();
            return Err(self
                .error_token(token, "expression nesting limit exceeded")
                .with_help("split the expression into smaller pieces"));
        }
        self.nesting += 1;
        Ok(())
    }

    fn parse_expr(
        &mut self,
        ast: &mut RecExpr<Math>,
        min_binding_power: u8,
    ) -> Result<Id, ParseError> {
        self.enter_nesting()?;
        let result = self.parse_expr_inner(ast, min_binding_power);
        self.nesting -= 1;
        result
    }

    fn parse_expr_inner(
        &mut self,
        ast: &mut RecExpr<Math>,
        min_binding_power: u8,
    ) -> Result<Id, ParseError> {
        let mut left = self.parse_prefix(ast)?;

        loop {
            let token = self.peek();
            let Some((left_power, right_power)) = infix_binding_power(token.kind) else {
                break;
            };
            if left_power < min_binding_power {
                break;
            }
            self.next();
            let right = self.parse_expr(ast, right_power)?;
            let node = match token.kind {
                TokenKind::Plus => Math::Add([left, right]),
                TokenKind::Minus => Math::Sub([left, right]),
                TokenKind::Star => Math::Mul([left, right]),
                TokenKind::Slash => Math::Div([left, right]),
                TokenKind::Caret => Math::Pow([left, right]),
                _ => unreachable!(),
            };
            left = ast.add(node);
        }

        Ok(left)
    }

    fn parse_prefix(&mut self, ast: &mut RecExpr<Math>) -> Result<Id, ParseError> {
        let token = self.next();
        match token.kind {
            TokenKind::Number => {
                let value = parse_number(self, token)?;
                Ok(ast.add(Math::Const(Constant::Real(value))))
            }
            TokenKind::Tilde => {
                let number = self.next();
                if number.kind != TokenKind::Number {
                    return Err(self
                        .error_token(number, "expected a number after `~`")
                        .with_expected(&[Expected::Description("a number")]));
                }
                let value = number
                    .lexeme
                    .parse::<f64>()
                    .ok()
                    .and_then(Real::approximate)
                    .ok_or_else(|| self.error_token(number, "invalid approximate number"))?;
                Ok(ast.add(Math::Const(Constant::Real(value))))
            }
            TokenKind::Tick => {
                let name = self.next();
                if name.kind != TokenKind::Ident {
                    return Err(self
                        .error_token(name, "expected a symbol after `'`")
                        .with_expected(&[Expected::Description("a symbol")]));
                }
                let symbol = Symbol::from(name.lexeme);
                self.atoms.insert(symbol);
                Ok(ast.add(Math::Symbol(symbol)))
            }
            TokenKind::Ident => {
                if self.peek().kind == TokenKind::LParen {
                    self.next();
                    let arguments = self.parse_comma_list(ast, TokenKind::RParen)?;
                    if let Ok(function) = token.lexeme.parse::<Function>()
                        && !function.accepts(arguments.len())
                    {
                        return Err(self.error_token(
                            token,
                            format!("`{}` expects {}", function.name(), function.arity_text()),
                        ));
                    }
                    Ok(ast.add(Math::Call(token.lexeme.into(), arguments)))
                } else {
                    self.record_symbol(token);
                    Ok(ast.add(Math::Symbol(token.lexeme.into())))
                }
            }
            TokenKind::LParen => {
                let inner = self.parse_expr(ast, 0)?;
                self.expect(TokenKind::RParen, &[Expected::Literal(")")])?;
                Ok(inner)
            }
            TokenKind::LBracket => self.parse_bracket(ast),
            TokenKind::Minus => {
                let operand = self.parse_expr(ast, 25)?;
                Ok(ast.add(Math::Neg(operand)))
            }
            TokenKind::Eof => Err(self
                .error_token(token, "unexpected end of input")
                .with_expected(&[Expected::Description("an expression")])),
            _ => Err(self
                .error_token(token, "unexpected token")
                .with_expected(&[Expected::Description("an expression")])),
        }
    }

    fn parse_bracket(&mut self, ast: &mut RecExpr<Math>) -> Result<Id, ParseError> {
        if self.peek().kind == TokenKind::RBracket {
            self.next();
            return Ok(self.vec_literal(ast, Vec::new()));
        }

        let mut rows = Vec::new();
        loop {
            let mut row = Vec::new();
            loop {
                row.push(self.parse_expr(ast, 0)?);
                match self.peek().kind {
                    TokenKind::Comma => {
                        self.next();
                    }
                    TokenKind::SemiColon | TokenKind::RBracket => break,
                    _ => {
                        return Err(self.expected_error(&[
                            Expected::Literal(","),
                            Expected::Literal(";"),
                            Expected::Literal("]"),
                        ]));
                    }
                }
            }
            rows.push(row);

            match self.peek().kind {
                TokenKind::SemiColon => {
                    self.next();
                }
                TokenKind::RBracket => {
                    self.next();
                    break;
                }
                _ => {
                    return Err(
                        self.expected_error(&[Expected::Literal(";"), Expected::Literal("]")])
                    );
                }
            }
        }

        if rows.len() == 1 {
            return Ok(self.vec_literal(ast, rows.pop().unwrap()));
        }

        let width = rows[0].len();
        if rows.iter().any(|row| row.len() != width) {
            let start = self.peek().span.start();
            return Err(self
                .error_span(
                    Span::empty(start),
                    "matrix rows must all have the same length",
                )
                .with_help("use commas within a row and semicolons between rows"));
        }

        if let Some(matrix) = constant_matrix_from_rows(ast, &rows) {
            return Ok(ast.add(Math::Const(Constant::Matrix(matrix))));
        }

        let rows = rows
            .into_iter()
            .map(|row| ast.add(Math::VecLit(row.into_boxed_slice())))
            .collect::<Vec<_>>();
        Ok(ast.add(Math::VecLit(rows.into_boxed_slice())))
    }

    fn parse_comma_list(
        &mut self,
        ast: &mut RecExpr<Math>,
        closing: TokenKind,
    ) -> Result<Vec<Id>, ParseError> {
        let mut items = Vec::new();
        if self.peek().kind == closing {
            self.next();
            return Ok(items);
        }
        loop {
            items.push(self.parse_expr(ast, 0)?);
            let token = self.peek();
            if token.kind == closing {
                self.next();
                break;
            }
            if token.kind != TokenKind::Comma {
                let expected: &'static [Expected] = if closing == TokenKind::RParen {
                    &[Expected::Literal(","), Expected::Literal(")")]
                } else {
                    &[Expected::Literal(","), Expected::Literal("]")]
                };
                return Err(self.expected_error(expected));
            }
            self.next();
        }
        Ok(items)
    }

    fn vec_literal(&mut self, ast: &mut RecExpr<Math>, items: Vec<Id>) -> Id {
        if let Some(value) = constant_from_items(ast, &items) {
            ast.add(Math::Const(value))
        } else {
            ast.add(Math::VecLit(items.into_boxed_slice()))
        }
    }

    fn parse_condition_expr(
        &mut self,
        ast: &mut RecExpr<Cond>,
        spans: &mut Vec<Span>,
        min_binding_power: u8,
    ) -> Result<Id, ParseError> {
        self.enter_nesting()?;
        let result = self.parse_condition_expr_inner(ast, spans, min_binding_power);
        self.nesting -= 1;
        result
    }

    fn parse_condition_expr_inner(
        &mut self,
        ast: &mut RecExpr<Cond>,
        spans: &mut Vec<Span>,
        min_binding_power: u8,
    ) -> Result<Id, ParseError> {
        let mut left = self.parse_condition_prefix(ast, spans)?;

        loop {
            let token = self.peek();
            let Some((left_power, right_power)) = condition_binding_power(token.kind) else {
                break;
            };
            if left_power < min_binding_power {
                break;
            }
            self.next();
            let right = self.parse_condition_expr(ast, spans, right_power)?;
            let span = spans[usize::from(left)].to(spans[usize::from(right)]);
            let node = match token.kind {
                TokenKind::Plus => Cond::Math(Math::Add([left, right])),
                TokenKind::Minus => Cond::Math(Math::Sub([left, right])),
                TokenKind::Star => Cond::Math(Math::Mul([left, right])),
                TokenKind::Slash => Cond::Math(Math::Div([left, right])),
                TokenKind::Caret => Cond::Math(Math::Pow([left, right])),
                TokenKind::EqEq => Cond::Eq([left, right]),
                TokenKind::NotEq => Cond::Ne([left, right]),
                TokenKind::Lt => Cond::Lt([left, right]),
                TokenKind::Le => Cond::Le([left, right]),
                TokenKind::Gt => Cond::Gt([left, right]),
                TokenKind::Ge => Cond::Ge([left, right]),
                TokenKind::And => Cond::And([left, right]),
                TokenKind::Or => Cond::Or([left, right]),
                _ => unreachable!(),
            };
            spans.push(span);
            left = ast.add(node);
        }

        Ok(left)
    }

    fn parse_condition_prefix(
        &mut self,
        ast: &mut RecExpr<Cond>,
        spans: &mut Vec<Span>,
    ) -> Result<Id, ParseError> {
        let token = self.next();
        match token.kind {
            TokenKind::Number => {
                let value = parse_number(self, token)?;
                spans.push(token.span);
                Ok(ast.add(Cond::Math(Math::Const(Constant::Real(value)))))
            }
            TokenKind::Tilde => {
                let number = self.next();
                if number.kind != TokenKind::Number {
                    return Err(self
                        .error_token(number, "expected a number after `~`")
                        .with_expected(&[Expected::Description("a number")]));
                }
                let value = number
                    .lexeme
                    .parse::<f64>()
                    .ok()
                    .and_then(Real::approximate)
                    .ok_or_else(|| self.error_token(number, "invalid approximate number"))?;
                spans.push(token.span.to(number.span));
                Ok(ast.add(Cond::Math(Math::Const(Constant::Real(value)))))
            }
            TokenKind::Ident => {
                if self.peek().kind == TokenKind::LParen {
                    let name = token.lexeme;
                    self.next();
                    let (arguments, end) =
                        self.parse_condition_list(ast, spans, TokenKind::RParen)?;
                    if let Ok(function) = name.parse::<Function>()
                        && !function.accepts(arguments.len())
                    {
                        return Err(self.error_token(
                            token,
                            format!("`{}` expects {}", function.name(), function.arity_text()),
                        ));
                    }
                    spans.push(token.span.to(end));
                    Ok(ast.add(Cond::Math(Math::Call(name.into(), arguments))))
                } else {
                    self.record_symbol(token);
                    spans.push(token.span);
                    Ok(ast.add(Cond::Math(Math::Symbol(token.lexeme.into()))))
                }
            }
            TokenKind::LParen => {
                let inner = self.parse_condition_expr(ast, spans, 0)?;
                self.expect(TokenKind::RParen, &[Expected::Literal(")")])?;
                Ok(inner)
            }
            TokenKind::LBracket => {
                let (items, end) = self.parse_condition_list(ast, spans, TokenKind::RBracket)?;
                spans.push(token.span.to(end));
                Ok(ast.add(Cond::Math(Math::VecLit(items.into_boxed_slice()))))
            }
            TokenKind::Not => {
                let inner = self.parse_condition_expr(ast, spans, 3)?;
                spans.push(token.span.to(spans[usize::from(inner)]));
                Ok(ast.add(Cond::Not(inner)))
            }
            TokenKind::Minus => {
                let inner = self.parse_condition_expr(ast, spans, 6)?;
                spans.push(token.span.to(spans[usize::from(inner)]));
                Ok(ast.add(Cond::Math(Math::Neg(inner))))
            }
            TokenKind::Eof => Err(self.error_token(token, "unexpected end of condition")),
            _ => Err(self
                .error_token(token, "unexpected token")
                .with_expected(&[Expected::Description("a condition")])),
        }
    }

    fn parse_condition_list(
        &mut self,
        ast: &mut RecExpr<Cond>,
        spans: &mut Vec<Span>,
        closing: TokenKind,
    ) -> Result<(Vec<Id>, Span), ParseError> {
        let mut items = Vec::new();
        if self.peek().kind == closing {
            let token = self.next();
            return Ok((items, token.span));
        }
        loop {
            items.push(self.parse_condition_expr(ast, spans, 0)?);
            let token = self.peek();
            if token.kind == closing {
                let token = self.next();
                return Ok((items, token.span));
            }
            if token.kind != TokenKind::Comma {
                let expected: &'static [Expected] = if closing == TokenKind::RParen {
                    &[Expected::Literal(","), Expected::Literal(")")]
                } else {
                    &[Expected::Literal(","), Expected::Literal("]")]
                };
                return Err(self.expected_error(expected));
            }
            self.next();
        }
    }

    fn validate_condition(&self, ast: &RecExpr<Cond>, spans: &[Span]) -> Result<(), ParseError> {
        let mut stack = vec![(ast.root(), ConditionType::Bool)];

        while let Some((id, expected)) = stack.pop() {
            let span = spans[usize::from(id)];

            match &ast[id] {
                Cond::Math(node) => {
                    if expected != ConditionType::Value {
                        return Err(self
                            .error_span(
                                span,
                                "expected a condition, found an arithmetic expression",
                            )
                            .with_help(
                                "conditions compare values or use a where type constraint",
                            ));
                    }

                    stack.extend(
                        node.children()
                            .iter()
                            .map(|child| (*child, ConditionType::Value)),
                    );
                }

                Cond::Eq([left, right])
                | Cond::Ne([left, right])
                | Cond::Lt([left, right])
                | Cond::Le([left, right])
                | Cond::Gt([left, right])
                | Cond::Ge([left, right]) => {
                    if expected != ConditionType::Bool {
                        return Err(self.error_span(span, "expected a value, found a comparison"));
                    }

                    stack.push((*left, ConditionType::Value));
                    stack.push((*right, ConditionType::Value));
                }

                Cond::And([left, right]) | Cond::Or([left, right]) => {
                    if expected != ConditionType::Bool {
                        return Err(
                            self.error_span(span, "expected a value, found a boolean condition")
                        );
                    }

                    stack.push((*left, ConditionType::Bool));
                    stack.push((*right, ConditionType::Bool));
                }

                Cond::Not(inner) => {
                    if expected != ConditionType::Bool {
                        return Err(
                            self.error_span(span, "expected a value, found a boolean condition")
                        );
                    }

                    stack.push((*inner, ConditionType::Bool));
                }
            }
        }

        Ok(())
    }

    fn record_symbol(&mut self, token: Token<'a>) {
        self.vars
            .entry(token.lexeme.to_string())
            .or_insert(token.span);
        self.visited.insert(token.lexeme.to_string());
    }

    pub fn peek(&mut self) -> Token<'a> {
        if self.peeked.is_none() {
            self.peeked = Some(self.tokenizer.next_token());
        }
        self.peeked.expect("peeked token is present")
    }

    fn next(&mut self) -> Token<'a> {
        self.peeked
            .take()
            .unwrap_or_else(|| self.tokenizer.next_token())
    }

    fn expect(
        &mut self,
        kind: TokenKind,
        expected: &'static [Expected],
    ) -> Result<Token<'a>, ParseError> {
        let token = self.peek();
        if token.kind == kind {
            Ok(self.next())
        } else {
            Err(self.expected_error(expected))
        }
    }

    fn expect_eof(&mut self) -> Result<(), ParseError> {
        let token = self.peek();
        if token.kind == TokenKind::Eof {
            Ok(())
        } else {
            Err(self.expected_error(&[Expected::Description("end of input")]))
        }
    }

    fn expected_error(&self, expected: &'static [Expected]) -> ParseError {
        let token = self.peeked.unwrap_or(Token {
            kind: TokenKind::Eof,
            lexeme: "",
            span: Span::empty(self.tokenizer.source().len() as u32),
        });
        self.error_token(token, "unexpected token")
            .with_expected(expected)
    }

    fn error_token(&self, token: Token<'a>, message: impl Into<String>) -> ParseError {
        self.error_span(token.span, message)
    }

    fn error_span(&self, span: Span, message: impl Into<String>) -> ParseError {
        ParseError::new(message, span, self.tokenizer.source(), self.path.clone())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConditionType {
    Value,
    Bool,
}

fn parse_number(parser: &Parser<'_>, token: Token<'_>) -> Result<Real, ParseError> {
    token
        .lexeme
        .parse::<f64>()
        .ok()
        .and_then(Real::new)
        .ok_or_else(|| {
            parser
                .error_token(token, format!("invalid number `{}`", token.lexeme))
                .with_help("numbers must be finite")
        })
}

fn infix_binding_power(kind: TokenKind) -> Option<(u8, u8)> {
    match kind {
        TokenKind::Plus | TokenKind::Minus => Some((10, 11)),
        TokenKind::Star | TokenKind::Slash => Some((20, 21)),
        TokenKind::Caret => Some((30, 30)),
        _ => None,
    }
}

fn condition_binding_power(kind: TokenKind) -> Option<(u8, u8)> {
    match kind {
        TokenKind::Or => Some((1, 2)),
        TokenKind::And => Some((2, 3)),
        TokenKind::EqEq
        | TokenKind::NotEq
        | TokenKind::Lt
        | TokenKind::Le
        | TokenKind::Gt
        | TokenKind::Ge => Some((3, 4)),
        TokenKind::Plus | TokenKind::Minus => Some((4, 5)),
        TokenKind::Star | TokenKind::Slash => Some((5, 6)),
        TokenKind::Caret => Some((6, 6)),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RationalDisplay {
    Exact,
    Approximate,
}

fn format_constant(value: &Constant, display: RationalDisplay) -> String {
    match (value, display) {
        (Constant::Rational(value), RationalDisplay::Approximate) if !value.is_integer() => value
            .to_f64()
            .and_then(Real::approximate)
            .map_or_else(|| value.to_string(), |value| value.to_string()),
        _ => value.to_string(),
    }
}

/// Pretty print a recursive expression with minimal parentheses.
pub fn pretty_recexpr(expression: &RecExpr<Math>) -> String {
    let mut output = String::new();
    write_node(
        expression,
        expression.root(),
        &mut output,
        RationalDisplay::Exact,
    );
    output
}

/// Pretty print a recursive expression, rendering fractional rational
/// constants as approximate decimals.
pub fn pretty_recexpr_approximate(expression: &RecExpr<Math>) -> String {
    let mut output = String::new();
    write_node(
        expression,
        expression.root(),
        &mut output,
        RationalDisplay::Approximate,
    );
    output
}

/// Pretty print a recursive expression while preserving the exact tree
/// grouping.  This is used for rule listings, where `(a + b) + c` and
/// `a + (b + c)` are different patterns even though they print identically
/// with minimal parentheses.
pub fn pretty_recexpr_exact(expression: &RecExpr<Math>) -> String {
    let mut output = String::new();
    write_node_exact(expression, expression.root(), &mut output);
    output
}

fn write_node_exact(expression: &RecExpr<Math>, id: Id, output: &mut String) {
    let node = &expression[id];
    match node {
        Math::Const(value) => output.push_str(&value.to_string()),
        Math::Symbol(name) => output.push_str(name.as_str()),
        Math::Add([a, b]) => {
            write_child_exact(expression, *a, output);
            output.push_str(" + ");
            write_child_exact(expression, *b, output);
        }
        Math::AddN(args) => {
            for (index, child) in args.as_slice().iter().enumerate() {
                if index > 0 {
                    output.push_str(" + ");
                }
                write_child_exact(expression, *child, output);
            }
        }
        Math::Sub([a, b]) => {
            write_child_exact(expression, *a, output);
            output.push_str(" - ");
            write_child_exact(expression, *b, output);
        }
        Math::Mul([a, b]) => {
            write_child_exact(expression, *a, output);
            output.push_str(" * ");
            write_child_exact(expression, *b, output);
        }
        Math::Div([a, b]) => {
            write_child_exact(expression, *a, output);
            output.push_str(" / ");
            write_child_exact(expression, *b, output);
        }
        Math::Pow([a, b]) => {
            write_child_exact(expression, *a, output);
            output.push('^');
            write_child_exact(expression, *b, output);
        }
        Math::Neg(inner) => {
            output.push('-');
            write_child_exact(expression, *inner, output);
        }
        Math::VecLit(items) => {
            let rows = items
                .iter()
                .map(|item| match &expression[*item] {
                    Math::VecLit(row) => Some(row.as_ref()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>();
            if let Some(rows) = rows
                && rows.len() > 1
                && rows.iter().all(|row| row.len() == rows[0].len())
            {
                output.push('[');
                for (row_index, row) in rows.iter().enumerate() {
                    if row_index > 0 {
                        output.push_str("; ");
                    }
                    for (item_index, item) in row.iter().enumerate() {
                        if item_index > 0 {
                            output.push_str(", ");
                        }
                        write_node_exact(expression, *item, output);
                    }
                }
                output.push(']');
            } else {
                output.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        output.push_str(", ");
                    }
                    write_node_exact(expression, *item, output);
                }
                output.push(']');
            }
        }
        Math::Call(name, arguments) => {
            output.push_str(name.as_str());
            output.push('(');
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    output.push_str(", ");
                }
                write_node_exact(expression, *argument, output);
            }
            output.push(')');
        }
    }
}

fn write_child_exact(expression: &RecExpr<Math>, id: Id, output: &mut String) {
    let compound = !matches!(
        &expression[id],
        Math::Const(_) | Math::Symbol(_) | Math::Call(_, _) | Math::VecLit(_)
    );
    if compound {
        output.push('(');
    }
    write_node_exact(expression, id, output);
    if compound {
        output.push(')');
    }
}

#[derive(Clone, Copy)]
enum Context {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Neg,
}

fn node_precedence(node: &Math) -> u8 {
    match node {
        Math::Add(_) | Math::AddN(_) | Math::Sub(_) => 1,
        Math::Mul(_) | Math::Div(_) => 2,
        Math::Neg(_) => 3,
        Math::Pow(_) => 4,
        Math::Const(Constant::Real(value)) if value.get() < 0.0 => 3,
        Math::Const(Constant::Rational(_)) => 1,
        Math::Const(Constant::Complex(_)) => 1,
        _ => 10,
    }
}

fn needs_parentheses(parent: Context, child: &Math, right: bool) -> bool {
    let child_precedence = node_precedence(child);
    match parent {
        Context::Add => false,
        Context::Sub => right && child_precedence <= 1,
        Context::Mul => {
            if right {
                child_precedence < 2 || matches!(child, Math::Div(_))
            } else {
                child_precedence < 2
            }
        }
        Context::Div => {
            if right {
                child_precedence <= 2
            } else {
                child_precedence < 2
            }
        }
        Context::Pow => {
            if right {
                child_precedence < 4
            } else {
                child_precedence < 4 || matches!(child, Math::Pow(_))
            }
        }
        Context::Neg => child_precedence <= 3,
    }
}

fn write_node(expression: &RecExpr<Math>, id: Id, output: &mut String, display: RationalDisplay) {
    let node = &expression[id];
    match node {
        Math::Const(value) => output.push_str(&format_constant(value, display)),
        Math::Symbol(name) => output.push_str(name.as_str()),
        Math::Add([a, b]) => {
            if let Some(magnitude) = negative_real_magnitude(&expression[*b], display) {
                write_child(expression, *a, Context::Add, false, output, display);
                output.push_str(" - ");
                output.push_str(&magnitude);
            } else if let Math::Neg(inner) = &expression[*b] {
                write_child(expression, *a, Context::Add, false, output, display);
                output.push_str(" - ");
                write_child(expression, *inner, Context::Sub, true, output, display);
            } else {
                write_child(expression, *a, Context::Add, false, output, display);
                output.push_str(" + ");
                write_child(expression, *b, Context::Add, true, output, display);
            }
        }
        Math::AddN(args) => {
            for (index, child) in args.as_slice().iter().enumerate() {
                if index > 0 {
                    if let Some(magnitude) = negative_real_magnitude(&expression[*child], display) {
                        output.push_str(" - ");
                        output.push_str(&magnitude);
                    } else if let Math::Neg(inner) = &expression[*child] {
                        output.push_str(" - ");
                        write_child(expression, *inner, Context::Sub, true, output, display);
                    } else {
                        output.push_str(" + ");
                        write_child(expression, *child, Context::Add, true, output, display);
                    }
                } else {
                    write_child(expression, *child, Context::Add, false, output, display);
                }
            }
        }
        Math::Sub([a, b]) => {
            if let Some(magnitude) = negative_real_magnitude(&expression[*b], display) {
                write_child(expression, *a, Context::Sub, false, output, display);
                output.push_str(" + ");
                output.push_str(&magnitude);
            } else if let Math::Neg(inner) = &expression[*b] {
                write_child(expression, *a, Context::Sub, false, output, display);
                output.push_str(" + ");
                write_child(expression, *inner, Context::Add, true, output, display);
            } else {
                write_child(expression, *a, Context::Sub, false, output, display);
                output.push_str(" - ");
                write_child(expression, *b, Context::Sub, true, output, display);
            }
        }
        Math::Mul(_) => {
            let mut factors = Vec::new();
            collect_mul_factors(expression, id, &mut factors);

            // Put constant factors first for the conventional `2 * x`
            // spelling.  The relative order of the remaining factors is
            // preserved.
            let (constants, others): (Vec<Id>, Vec<Id>) = factors
                .into_iter()
                .partition(|factor| matches!(expression[*factor], Math::Const(_)));
            for (index, factor) in constants.into_iter().chain(others).enumerate() {
                if index > 0 {
                    output.push_str(" * ");
                }
                write_child(expression, factor, Context::Mul, index > 0, output, display);
            }
        }
        Math::Div([a, b]) => {
            write_child(expression, *a, Context::Div, false, output, display);
            output.push_str(" / ");
            write_child(expression, *b, Context::Div, true, output, display);
        }
        Math::Pow([a, b]) => {
            write_child(expression, *a, Context::Pow, false, output, display);
            output.push('^');
            write_child(expression, *b, Context::Pow, true, output, display);
        }
        Math::Neg(inner) => {
            output.push('-');
            write_child(expression, *inner, Context::Neg, false, output, display);
        }
        Math::VecLit(items) => {
            let rows = items
                .iter()
                .map(|item| match &expression[*item] {
                    Math::VecLit(row) => Some(row.as_ref()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>();
            if let Some(rows) = rows
                && rows.len() > 1
                && rows.iter().all(|row| row.len() == rows[0].len())
            {
                output.push('[');
                for (row_index, row) in rows.iter().enumerate() {
                    if row_index > 0 {
                        output.push_str("; ");
                    }
                    for (item_index, item) in row.iter().enumerate() {
                        if item_index > 0 {
                            output.push_str(", ");
                        }
                        write_node(expression, *item, output, display);
                    }
                }
                output.push(']');
                return;
            }

            output.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    output.push_str(", ");
                }
                write_node(expression, *item, output, display);
            }
            output.push(']');
        }
        Math::Call(name, args) => {
            output.push_str(name.as_str());
            output.push('(');
            for (index, argument) in args.iter().enumerate() {
                if index > 0 {
                    output.push_str(", ");
                }
                write_node(expression, *argument, output, display);
            }
            output.push(')');
        }
    }
}

fn collect_mul_factors(expression: &RecExpr<Math>, id: Id, factors: &mut Vec<Id>) {
    match &expression[id] {
        Math::Mul([a, b]) => {
            collect_mul_factors(expression, *a, factors);
            collect_mul_factors(expression, *b, factors);
        }
        _ => factors.push(id),
    }
}

fn write_child(
    expression: &RecExpr<Math>,
    id: Id,
    parent: Context,
    right: bool,
    output: &mut String,
    display: RationalDisplay,
) {
    let child = &expression[id];
    let parentheses = needs_parentheses(parent, child, right);
    if parentheses {
        output.push('(');
    }
    write_node(expression, id, output, display);
    if parentheses {
        output.push(')');
    }
}

fn negative_real_magnitude(node: &Math, display: RationalDisplay) -> Option<String> {
    match node {
        Math::Const(Constant::Real(value)) if value.get() < 0.0 => {
            let magnitude = Real::with_exact(-value.get(), value.is_exact())?;
            Some(magnitude.to_string())
        }
        Math::Const(Constant::Rational(value))
            if value.to_f64().is_some_and(|value| value < 0.0) =>
        {
            Some(format_constant(&Constant::Rational(value.neg()), display))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pretty(input: &str) -> String {
        let expr = Parser::new(input).parse_expression().unwrap();
        pretty_recexpr(&expr)
    }

    #[test]
    fn respects_precedence() {
        assert_eq!(pretty("1+2*3"), "1 + 2 * 3");
        assert_eq!(pretty("(1+2)*3"), "3 * (1 + 2)");
        assert_eq!(pretty("1-(2+3)"), "1 - (2 + 3)");
        assert_eq!(pretty("a/(b*c)"), "a / (b * c)");
        assert_eq!(pretty("a^(b^c)"), "a^b^c");
        assert_eq!(pretty("(a^b)^c"), "(a^b)^c");
        assert_eq!(pretty("-a^2"), "-a^2");
        assert_eq!(pretty("(-a)^2"), "(-a)^2");
    }

    #[test]
    fn exact_printing_preserves_rule_grouping() {
        assert_eq!(
            pretty_recexpr_exact(&Parser::new("(a + b) + c").parse_expression().unwrap()),
            "(a + b) + c"
        );
        assert_eq!(
            pretty_recexpr_exact(&Parser::new("a + (b + c)").parse_expression().unwrap()),
            "a + (b + c)"
        );
        assert_eq!(
            pretty_recexpr_exact(&Parser::new("(a * b) * c").parse_expression().unwrap()),
            "(a * b) * c"
        );
        assert_eq!(
            pretty_recexpr_exact(&Parser::new("a * (b * c)").parse_expression().unwrap()),
            "a * (b * c)"
        );
    }

    #[test]
    fn parses_vectors_and_matrices() {
        assert_eq!(pretty("[1, 2, 3]"), "[1, 2, 3]");
        assert_eq!(pretty("[[1, 2], [3, 4]]"), "[1, 2; 3, 4]");
        assert_eq!(pretty("[x, y+1]"), "[x, y + 1]");
        assert_eq!(pretty("[1, 2; 3, 4]"), "[1, 2; 3, 4]");
        assert_eq!(pretty("[a, b; c, d]"), "[a, b; c, d]");
        assert!(Parser::new("[1, 2; 3]").parse_expression().is_err());
    }

    #[test]
    fn parses_functions() {
        assert_eq!(pretty("sin(x)^2 + cos(x)^2"), "sin(x)^2 + cos(x)^2");
        assert_eq!(pretty("log(8, 2)"), "log(8, 2)");
    }

    #[test]
    fn reports_arity_errors() {
        let error = Parser::new("sin(1, 2)").parse_expression().unwrap_err();
        assert!(error.message.contains("expects 1 argument"));
    }

    #[test]
    fn parses_let() {
        let Binding::Variable { name, value } = Parser::new("let z = x + y").parse_let().unwrap()
        else {
            panic!("expected a variable binding");
        };
        assert_eq!(name, "z");
        assert_eq!(pretty_recexpr(&value), "x + y");
    }

    #[test]
    fn unary_minus_binds_below_exponent() {
        let expression = Parser::new("-2^2").parse_expression().unwrap();
        let root = expression.root();
        match &expression[root] {
            Math::Neg(inner) => assert!(matches!(&expression[*inner], Math::Pow(_))),
            _ => panic!("expected a negated power"),
        }
    }

    #[test]
    fn tokenizer_provides_lexemes_and_spans() {
        let mut tokenizer = Tokenizer::new("x + 42");
        let x = tokenizer.next_token();
        let plus = tokenizer.next_token();
        let number = tokenizer.next_token();
        let eof = tokenizer.next_token();

        assert_eq!(
            (x.kind, x.lexeme, x.span),
            (TokenKind::Ident, "x", Span::new(0, 1))
        );
        assert_eq!(
            (plus.kind, plus.lexeme, plus.span),
            (TokenKind::Plus, "+", Span::new(2, 3))
        );
        assert_eq!(
            (number.kind, number.lexeme, number.span),
            (TokenKind::Number, "42", Span::new(4, 6))
        );
        assert_eq!(eof.kind, TokenKind::Eof);
    }

    #[test]
    fn expression_errors_have_preview_without_file_origin() {
        let error = Parser::new("1 + (2").parse_expression().unwrap_err();
        let rendered = error.to_string();

        assert_eq!(error.span, Span::new(6, 6));
        assert!(!rendered.contains("-->"), "{rendered}");
        assert!(rendered.contains("1 | 1 + (2"), "{rendered}");
        assert!(rendered.contains('^'), "{rendered}");
    }

    #[test]
    fn rule_errors_include_expected() {
        let errors = Parser::new("bad: x => y").parse_rules().unwrap_err();
        let error = &errors.0[0];
        let rendered = errors.to_string();

        assert_eq!(error.path, None);
        assert!(rendered.contains("unbound variable `y`"), "{rendered}");
        assert!(rendered.contains("= help:"), "{rendered}");
    }

    #[test]
    fn comments_are_ignored() {
        assert_eq!(pretty("x + 1 # comment"), "x + 1");

        let rules = Parser::new("# leading\nok: x => x # trailing\n")
            .parse_rules()
            .expect("rule should parse");
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "ok");
    }

    #[test]
    fn newlines_are_not_whitespace_in_expressions() {
        assert!(Parser::new("x +\ny").parse_expression().is_err());
    }

    #[test]
    fn rules_are_one_line() {
        assert!(Parser::new("bad: x +\ny => y").parse_rules().is_err());
        assert!(Parser::new("a: x => x\nb: y => y").parse_rules().is_ok());
    }

    #[test]
    fn unnamed_rules_are_rejected() {
        let errors = Parser::new("x => x").parse_rules().unwrap_err();
        assert!(errors.to_string().contains("rule files require a name"));
    }

    #[test]
    fn newlines_before_if_are_allowed() {
        let rules = Parser::new("div: a / a => 1\n  # comment\n  if a != 0\n")
            .parse_rules()
            .expect("conditional rule should parse");

        assert_eq!(rules.len(), 1);
        assert!(rules[0].condition.is_some());
    }

    #[test]
    fn semicolons_do_not_end_rules() {
        let errors = Parser::new("bad: x => x;").parse_rules().unwrap_err();
        assert!(errors.to_string().contains("end of line"));
    }

    #[test]
    fn rule_errors_are_collected_per_line() {
        let errors = Parser::new("bad: x => y\nworse: a => b\n")
            .parse_rules()
            .expect_err("both rules should fail validation");

        assert_eq!(errors.len(), 2);
        assert!(errors.0[0].message.contains("unbound variable `y`"));
        assert!(errors.0[1].message.contains("unbound variable `b`"));
    }

    #[test]
    fn rule_names_can_contain_hyphens() {
        let rules = Parser::new("left-right: x => x").parse_rules().unwrap();
        assert_eq!(rules[0].name, "left-right");
    }

    #[test]
    fn parses_where_clauses() {
        let rules = Parser::new("typed: a + b => b + a\n  if a > 0\n  where a: real, b: scalar\n")
            .parse_rules()
            .expect("rule should parse");

        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].where_clause.len(), 2);
        assert!(rules[0].condition.is_some());
    }

    #[test]
    fn parses_function_bindings() {
        let Binding::Function { name, params, body } =
            Parser::new("let f(x, y) = x + y").parse_let().unwrap()
        else {
            panic!("expected a function binding");
        };

        assert_eq!(name, "f");
        assert_eq!(params, vec!["x", "y"]);
        assert_eq!(pretty_recexpr(&body), "x + y");
    }

    #[test]
    fn atom_symbols_are_recorded_in_rules() {
        let rules = Parser::new("sin-atom: sin('π) => 0").parse_rules().unwrap();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].atoms.contains(&Symbol::from("π")));
        assert_eq!(pretty_recexpr_exact(&rules[0].lhs), "sin(π)");
    }

    #[test]
    fn prefix_plus_is_rejected() {
        let error = Parser::new("+1").parse_expression().unwrap_err();
        assert_eq!(error.span, Span::new(0, 1));
        assert_eq!(error.message, "unexpected token");

        let error = Parser::new("+x").parse_expression().unwrap_err();
        assert_eq!(error.span, Span::new(0, 1));
    }

    #[test]
    fn anonymous_rules_parse_without_names() {
        let rules = Parser::new("x + 0 => x").parse_anonymous_rule().unwrap();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].anonymous);
        assert_eq!(rules[0].origin, "sandbox");
    }

    #[test]
    fn expected_errors_are_structured() {
        let error = Parser::new("1 +").parse_expression().unwrap_err();
        assert!(!error.expected.is_empty());
    }
}
