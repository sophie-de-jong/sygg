//! Error types shared by the parser, rewrite loader and engine.

use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    pub const fn empty(position: u32) -> Self {
        Self {
            start: position,
            end: position,
        }
    }

    /// Returns a span that encloses both `self` and `end`.
    pub fn to(self, end: Self) -> Self {
        Self {
            start: self.start.min(end.start),
            end: self.end.max(end.end),
        }
    }

    /// Returns the span between the end of `self` and the beginning of `end`.
    pub fn between(self, end: Self) -> Self {
        Self {
            start: self.end.min(end.end),
            end: self.start.max(end.start),
        }
    }

    /// Returns the span from the beginning of `self` to the beginning of `end`.
    pub fn until(self, end: Self) -> Self {
        Self {
            start: self.start.min(end.start),
            end: self.start.max(end.start),
        }
    }

    /// Shifts the span by `offset`, saturating at zero.
    pub fn shift_by(self, offset: i32) -> Self {
        Self {
            start: self.start.saturating_add_signed(offset),
            end: self.end.saturating_add_signed(offset),
        }
    }

    pub fn start(self) -> u32 {
        self.start
    }

    pub fn end(self) -> u32 {
        self.end
    }

    pub fn len(self) -> usize {
        self.end as usize - self.start as usize
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

impl PartialOrd for Span {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Span {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.start.cmp(&other.start)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expected {
    Literal(&'static str),
    Description(&'static str),
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(literal) => write!(f, "`{literal}`"),
            Self::Description(description) => f.write_str(description),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub span: Span,
    pub source: String,
    pub path: Option<PathBuf>,
    pub expected: &'static [Expected],
    pub help: Option<String>,
}

impl ParseError {
    pub fn new(
        message: impl Into<String>,
        span: Span,
        source: impl Into<String>,
        path: Option<PathBuf>,
    ) -> Self {
        Self {
            message: message.into(),
            span,
            source: source.into(),
            path,
            expected: &[],
            help: None,
        }
    }

    pub fn with_expected(mut self, expected: &'static [Expected]) -> Self {
        self.expected = expected;
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

impl std::error::Error for ParseError {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParseErrors(pub Vec<ParseError>);

impl ParseErrors {
    pub fn new(errors: Vec<ParseError>) -> Self {
        Self(errors)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn into_inner(self) -> Vec<ParseError> {
        self.0
    }
}

impl fmt::Display for ParseErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, error) in self.0.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseErrors {}

impl From<ParseError> for ParseErrors {
    fn from(error: ParseError) -> Self {
        Self(vec![error])
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let start = self.span.start as usize;
        let end = self.span.end as usize;
        let line_start = self.source[..start.min(self.source.len())]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let line_end = self.source[start.min(self.source.len())..]
            .find('\n')
            .map_or(self.source.len(), |index| start + index);
        let line_text = self.source[line_start..line_end].trim_end_matches('\r');
        let local_line = self.source[..line_start].matches('\n').count() + 1;
        let line_number = local_line;
        let column = self.source[line_start..start.min(line_end)].chars().count() + 1;
        let underline_start = column.saturating_sub(1);
        let underline_end = self.source[line_start..end.min(line_end)]
            .chars()
            .count()
            .max(underline_start + 1);
        let underline_width = underline_end.saturating_sub(underline_start).max(1);

        writeln!(f, "{}", self.message)?;
        if !self.expected.is_empty() {
            write!(f, "  expected ")?;
            if self.expected.len() == 1 {
                writeln!(f, "{}", self.expected[0])?;
            } else {
                for (index, expected) in self.expected.iter().enumerate() {
                    if index + 1 == self.expected.len() {
                        writeln!(f, "or {expected}")?;
                    } else {
                        write!(f, "{expected}, ")?;
                    }
                }
            }
        }
        if let Some(path) = &self.path {
            writeln!(f, "  --> {}:{line_number}:{column}", path.display())?;
        }

        let gutter_width = line_number.to_string().len();
        writeln!(f, "{} |", " ".repeat(gutter_width))?;
        writeln!(f, "{line_number} | {line_text}")?;
        writeln!(
            f,
            "{} | {}{}",
            " ".repeat(gutter_width),
            " ".repeat(underline_start),
            "^".repeat(underline_width)
        )?;

        if let Some(help) = &self.help {
            write!(f, "{} = help: {help}", " ".repeat(gutter_width))?;
        }

        Ok(())
    }
}

/// Render a library error without terminal-specific styling.
///
/// The binary frontend layers colour and layout on top of this plain text.
pub fn pretty_error(error: &AlgebraError) -> String {
    format!("error: {error}")
}

#[derive(Debug, thiserror::Error)]
pub enum AlgebraError {
    #[error(transparent)]
    Parse(#[from] ParseError),

    #[error(transparent)]
    ParseMany(#[from] ParseErrors),

    #[error("{path}:{line}: {message}")]
    RuleFile {
        path: String,
        line: usize,
        message: String,
    },

    #[error("rewrite rule error: {0}")]
    Rule(String),

    #[error("{0}")]
    Message(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<String> for AlgebraError {
    fn from(value: String) -> Self {
        Self::Message(value)
    }
}

impl From<&str> for AlgebraError {
    fn from(value: &str) -> Self {
        Self::Message(value.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AlgebraError>;
