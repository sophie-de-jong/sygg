//! Streaming tokenizer shared by expressions, conditions and rule files.

use crate::error::Span;

/// Represents the different kinds of tokens recognized by the lexer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// `let`
    Let,
    /// `if`
    If,
    /// `where`
    Where,
    /// `not`
    Not,
    /// `and`
    And,
    /// `or`
    Or,
    /// A numeric literal.
    Number,
    /// An identifier.
    Ident,
    /// `'`
    Tick,
    /// `~`
    Tilde,
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `*`
    Star,
    /// `/`
    Slash,
    /// `^`
    Caret,
    /// `==`
    EqEq,
    /// `!=`
    NotEq,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `=`
    Eq,
    /// `<=>`
    Iff,
    /// `=>`
    Arrow,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `[`
    LBracket,
    /// `]`
    RBracket,
    /// `,`
    Comma,
    /// `:`
    Colon,
    /// `;`
    SemiColon,
    /// End of line.
    Eol,
    /// End of file.
    Eof,
    /// An unrecognized or invalid token.
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub lexeme: &'a str,
    pub span: Span,
}

#[derive(Clone)]
pub struct Tokenizer<'a> {
    source: &'a str,
    index: usize,
}

impl<'a> Tokenizer<'a> {
    pub fn new(source: &'a str) -> Self {
        assert!(
            source.len() <= u32::MAX as usize,
            "source is too large to tokenize"
        );
        Self { source, index: 0 }
    }

    pub fn source(&self) -> &'a str {
        self.source
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.source.get(self.index..)?.chars().next()?;
        self.index += c.len_utf8();
        Some(c)
    }

    fn peek_char(&self) -> Option<char> {
        self.source.get(self.index..)?.chars().next()
    }

    fn eat_char(&mut self, expected: char) -> bool {
        if self.peek_char() == Some(expected) {
            self.next_char();
            true
        } else {
            false
        }
    }

    pub fn next_token(&mut self) -> Token<'a> {
        // Skip whitespace and comments.
        loop {
            match self.peek_char() {
                Some(c) if c.is_whitespace() && c != '\n' => {
                    self.next_char();
                }
                Some('#') => self.skip_comment(),
                _ => break,
            }
        }

        let start = self.index;

        let Some(first) = self.next_char() else {
            return Token {
                kind: TokenKind::Eof,
                lexeme: "",
                span: Span::empty(self.index as u32),
            };
        };

        let mut kind = match first {
            // Newline
            '\n' => self.newline(),

            // Numbers
            '0'..='9' => self.number(first),
            '.' if self.peek_char().is_some_and(|c| c.is_ascii_digit()) => self.number(first),

            // Identifiers
            c if c.is_alphabetic() || c == '_' || c == '?' => self.identifier(),

            // Arithmetic operators
            '\'' => TokenKind::Tick,
            '~' => TokenKind::Tilde,
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '^' => TokenKind::Caret,

            // Comparison operators
            '=' if self.eat_char('=') => TokenKind::EqEq,
            '=' if self.eat_char('>') => TokenKind::Arrow,
            '=' => TokenKind::Eq,

            '!' if self.eat_char('=') => TokenKind::NotEq,
            '!' => TokenKind::Not,

            '<' if self.eat_char('=') => {
                if self.eat_char('>') {
                    TokenKind::Iff
                } else {
                    TokenKind::Le
                }
            }
            '<' => TokenKind::Lt,

            '>' if self.eat_char('=') => TokenKind::Ge,
            '>' => TokenKind::Gt,

            // Delimiters
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            ',' => TokenKind::Comma,
            ':' => TokenKind::Colon,
            ';' => TokenKind::SemiColon,

            _ => TokenKind::Unknown,
        };

        let span = Span::new(start as u32, self.index as u32);
        let lexeme = &self.source[start..self.index];

        if kind == TokenKind::Ident {
            kind = match lexeme {
                "if" => TokenKind::If,
                "where" => TokenKind::Where,
                "let" => TokenKind::Let,
                "and" => TokenKind::And,
                "or" => TokenKind::Or,
                "not" => TokenKind::Not,
                _ => TokenKind::Ident,
            };
        }

        Token { kind, lexeme, span }
    }

    fn skip_comment(&mut self) {
        while let Some(c) = self.peek_char() {
            if c == '\n' {
                break;
            }
            self.next_char();
        }
    }

    fn newline(&mut self) -> TokenKind {
        while let Some(c) = self.peek_char() {
            if c == '\n' {
                self.next_char();
            } else {
                break;
            }
        }

        TokenKind::Eol
    }

    fn number(&mut self, first: char) -> TokenKind {
        let mut has_dot = first == '.';

        while let Some(c) = self.peek_char() {
            match c {
                '0'..='9' => {
                    self.next_char();
                }
                '.' if !has_dot => {
                    has_dot = true;
                    self.next_char();
                }
                _ => break,
            }
        }

        if matches!(self.peek_char(), Some('e' | 'E')) {
            let remaining = &self.source[self.index..];
            let exponent = remaining
                .strip_prefix('e')
                .or_else(|| remaining.strip_prefix('E'))
                .unwrap();

            let digits = exponent
                .strip_prefix('+')
                .or_else(|| exponent.strip_prefix('-'))
                .unwrap_or(exponent);

            if digits.starts_with(|c: char| c.is_ascii_digit()) {
                self.next_char();

                if matches!(self.peek_char(), Some('+' | '-')) {
                    self.next_char();
                }

                while self.peek_char().is_some_and(|c| c.is_ascii_digit()) {
                    self.next_char();
                }
            }
        }

        TokenKind::Number
    }

    fn identifier(&mut self) -> TokenKind {
        while let Some(c) = self.peek_char() {
            if c.is_alphanumeric() || c == '_' || c == '\'' {
                self.next_char();
            } else {
                break;
            }
        }

        TokenKind::Ident
    }
}
