//! Coloured rendering of library errors for the terminal frontend.

use std::fmt::Write;

use sygg::error::{AlgebraError, ParseError};

use crate::style;

fn pretty_parse_error(error: &ParseError) -> String {
    let plain = error.to_string();
    let mut output = String::new();
    for (index, line) in plain.lines().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        if index == 0 {
            let _ = write!(
                output,
                "{} {}",
                style::bold(style::red("error:")),
                style::bold(line)
            );
        } else if line.trim_start().starts_with("-->") {
            let _ = write!(output, "{}", style::dim(line));
        } else if line.contains('^') {
            let _ = write!(output, "{}", style::yellow(line));
        } else if line.trim_start().starts_with("= help:") {
            let _ = write!(output, "{}", style::cyan(line));
        } else {
            output.push_str(line);
        }
    }
    output
}

pub fn pretty_error(error: &AlgebraError) -> String {
    match error {
        AlgebraError::Parse(error) => pretty_parse_error(error),
        AlgebraError::ParseMany(errors) => errors
            .0
            .iter()
            .map(pretty_parse_error)
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => format!(
            "{} {}",
            style::bold(style::red("error:")),
            style::bold(error)
        ),
    }
}
