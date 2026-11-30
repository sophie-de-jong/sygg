//! Crossterm-based styling helpers that respect `--no-color`.
//!
//! Crossterm's `force_color_output` only suppresses color *numbers*; its
//! `SetForegroundColor`/`ResetColor`/`SetAttribute` commands still write the
//! surrounding SGR escape sequences.  The `Styled` wrapper checks crossterm's
//! memoized flag at display time and either prints the content plainly or
//! applies a reusable `ContentStyle`.  No intermediate `String` is allocated
//! just to apply a style.

use std::fmt::{self, Display};

use crossterm::style::{Attribute, Color, Colored, ContentStyle, force_color_output};

/// Update crossterm's global color flag.
pub fn set_enabled(enabled: bool) {
    force_color_output(enabled);
}

/// Whether crossterm currently permits ANSI color sequences.
pub fn enabled() -> bool {
    !Colored::ansi_color_disabled_memoized()
}

/// A display wrapper that applies a style only when color is enabled.
pub struct Styled<T> {
    content: T,
    style: ContentStyle,
}

impl<T: Display> Display for Styled<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if enabled() {
            self.style.apply(&self.content).fmt(formatter)
        } else {
            self.content.fmt(formatter)
        }
    }
}

fn styled<T>(content: T, style: ContentStyle) -> Styled<T> {
    Styled { content, style }
}

fn color<T: Display>(content: T, color: Color) -> Styled<T> {
    styled(
        content,
        ContentStyle {
            foreground_color: Some(color),
            ..ContentStyle::default()
        },
    )
}

pub fn red<T: Display>(content: T) -> Styled<T> {
    color(content, Color::Red)
}

pub fn yellow<T: Display>(content: T) -> Styled<T> {
    color(content, Color::Yellow)
}

pub fn green<T: Display>(content: T) -> Styled<T> {
    color(content, Color::Green)
}

pub fn cyan<T: Display>(content: T) -> Styled<T> {
    color(content, Color::Cyan)
}

pub fn bold<T: Display>(content: T) -> Styled<T> {
    styled(
        content,
        ContentStyle {
            attributes: Attribute::Bold.into(),
            ..ContentStyle::default()
        },
    )
}

pub fn dim<T: Display>(content: T) -> Styled<T> {
    styled(
        content,
        ContentStyle {
            attributes: Attribute::Dim.into(),
            ..ContentStyle::default()
        },
    )
}
