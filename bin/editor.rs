use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use crate::style;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::terminal::{self, ClearType};
use crossterm::{cursor, execute, style::Print};
use unicode_width::UnicodeWidthStr;

use crate::CARGO_PKG_NAME;

pub struct LineEditor {
    pub history: History,
    pub primary_prompt: String,
    pub continuation_prompt: String,
}

impl LineEditor {
    pub fn new() -> Self {
        Self {
            history: History::load(),
            primary_prompt: format!("{} {} ", style::cyan("sygg"), style::dim("›")),
            continuation_prompt: format!("{} {} ", style::dim("...."), style::dim("›")),
        }
    }

    pub fn read_complete_line(&mut self, completions: &[String]) -> io::Result<String> {
        let mut full = String::new();

        loop {
            let prompt = if full.is_empty() {
                self.primary_prompt.to_string()
            } else {
                self.continuation_prompt.to_string()
            };

            let mut line = self.read_line(&prompt, completions)?;

            let explicit_continuation = line.trim_end().ends_with('\\');
            if explicit_continuation {
                let position = line.rfind('\\').unwrap();
                line.remove(position);
            }
            if !full.is_empty() {
                full.push('\n');
            }
            full.push_str(&line);

            if !explicit_continuation && is_complete(&full) {
                return Ok(full);
            }
        }
    }

    fn read_line(&mut self, prompt: &str, completions: &[String]) -> io::Result<String> {
        let _raw_mode = RawMode::enable()?;
        let mut stdout = io::stdout();
        let mut buffer = Vec::new();
        let mut cursor = 0usize;
        let mut history_index = self.history.len();
        let mut draft: Option<Vec<char>> = None;
        let mut suppressed_preview = false;

        render(
            &mut stdout,
            prompt,
            &buffer,
            cursor,
            completions,
            suppressed_preview,
        )?;

        loop {
            let Event::Key(KeyEvent {
                code,
                modifiers,
                kind,
                ..
            }) = event::read()?
            else {
                continue;
            };
            if kind == KeyEventKind::Release {
                continue;
            }

            if !matches!(
                code,
                KeyCode::Esc | KeyCode::Char(' ') | KeyCode::Right | KeyCode::Tab
            ) {
                suppressed_preview = false;
            }

            if modifiers.contains(KeyModifiers::CONTROL) {
                match code {
                    KeyCode::Char('c') => {
                        execute!(stdout, Print("^C\r\n"))?;
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "interrupted by user",
                        ));
                    }
                    KeyCode::Char('d') => {
                        if buffer.is_empty() {
                            execute!(stdout, Print("\r\n"))?;
                            return Err(io::Error::new(io::ErrorKind::Interrupted, "end of input"));
                        }
                        if cursor < buffer.len() {
                            buffer.remove(cursor);
                        }
                    }
                    KeyCode::Char('a') => cursor = 0,
                    KeyCode::Char('e') => cursor = buffer.len(),
                    KeyCode::Char('b') | KeyCode::Left => cursor = word_left(&buffer, cursor),
                    KeyCode::Char('f') | KeyCode::Right => cursor = word_right(&buffer, cursor),
                    KeyCode::Char('h') => {
                        if cursor > 0 {
                            cursor -= 1;
                            buffer.remove(cursor);
                        }
                    }
                    KeyCode::Char('k') => {
                        buffer.truncate(cursor);
                    }
                    KeyCode::Char('u') => {
                        buffer.clear();
                        cursor = 0;
                    }
                    KeyCode::Char('w') => {
                        let start = word_left(&buffer, cursor);
                        buffer.drain(start..cursor);
                        cursor = start;
                    }
                    KeyCode::Char('l') => {
                        execute!(
                            stdout,
                            terminal::Clear(ClearType::All),
                            cursor::MoveTo(0, 0)
                        )?;
                    }
                    KeyCode::Char('p') => {
                        if let Some(previous) =
                            history_up(&self.history, &mut history_index, &mut draft, &buffer)
                        {
                            buffer = previous;
                            cursor = buffer.len();
                        }
                    }
                    KeyCode::Char('n') => {
                        if let Some(next) =
                            history_down(&self.history, &mut history_index, &mut draft)
                        {
                            buffer = next;
                            cursor = buffer.len();
                        }
                    }
                    _ => {}
                }
                render(
                    &mut stdout,
                    prompt,
                    &buffer,
                    cursor,
                    completions,
                    suppressed_preview,
                )?;
                continue;
            }

            if modifiers.contains(KeyModifiers::ALT) {
                match code {
                    KeyCode::Char('b') => cursor = word_left(&buffer, cursor),
                    KeyCode::Char('f') => cursor = word_right(&buffer, cursor),
                    _ => {}
                }
                render(
                    &mut stdout,
                    prompt,
                    &buffer,
                    cursor,
                    completions,
                    suppressed_preview,
                )?;
                continue;
            }

            match code {
                KeyCode::Esc => {
                    if active_preview(&buffer, cursor, completions, false).is_some() {
                        suppressed_preview = true;
                    }
                }
                KeyCode::Enter => {
                    let line = buffer.iter().collect::<String>();
                    execute!(stdout, Print("\r\n"))?;
                    return Ok(line);
                }
                KeyCode::Backspace => {
                    if cursor > 0 {
                        cursor -= 1;
                        buffer.remove(cursor);
                    }
                }
                KeyCode::Delete => {
                    if cursor < buffer.len() {
                        buffer.remove(cursor);
                    }
                }
                KeyCode::Left => {
                    if modifiers.contains(KeyModifiers::CONTROL) {
                        cursor = word_left(&buffer, cursor);
                    } else {
                        cursor = cursor.saturating_sub(1);
                    }
                }
                KeyCode::Right => {
                    if modifiers.contains(KeyModifiers::CONTROL) {
                        cursor = word_right(&buffer, cursor);
                    } else if let Some(preview) =
                        active_preview(&buffer, cursor, completions, suppressed_preview)
                    {
                        accept_preview(&mut buffer, &mut cursor, &preview);
                    } else {
                        cursor = (cursor + 1).min(buffer.len());
                    }
                }
                KeyCode::Home => cursor = 0,
                KeyCode::End => cursor = buffer.len(),
                KeyCode::Up => {
                    if let Some(previous) =
                        history_up(&self.history, &mut history_index, &mut draft, &buffer)
                    {
                        buffer = previous;
                        cursor = buffer.len();
                    }
                }
                KeyCode::Down => {
                    if let Some(next) = history_down(&self.history, &mut history_index, &mut draft)
                    {
                        buffer = next;
                        cursor = buffer.len();
                    }
                }
                KeyCode::Tab => {
                    if let Some(preview) =
                        active_preview(&buffer, cursor, completions, suppressed_preview)
                    {
                        accept_preview(&mut buffer, &mut cursor, &preview);
                    }
                }
                KeyCode::Char(' ')
                    if !modifiers.contains(KeyModifiers::CONTROL)
                        && !modifiers.contains(KeyModifiers::ALT) =>
                {
                    buffer.insert(cursor, ' ');
                    cursor += 1;
                    suppressed_preview = false;
                }
                KeyCode::Char(character)
                    if !modifiers.contains(KeyModifiers::CONTROL)
                        && !modifiers.contains(KeyModifiers::ALT) =>
                {
                    buffer.insert(cursor, character);
                    cursor += 1;
                    suppressed_preview = false;
                }
                _ => {}
            }

            render(
                &mut stdout,
                prompt,
                &buffer,
                cursor,
                completions,
                suppressed_preview,
            )?;
        }
    }
}

fn render(
    stdout: &mut io::Stdout,
    prompt: &str,
    buffer: &[char],
    cursor: usize,
    completions: &[String],
    suppressed_preview: bool,
) -> io::Result<()> {
    let before = buffer[..cursor].iter().collect::<String>();
    let after = buffer[cursor..].iter().collect::<String>();
    let preview = active_preview(buffer, cursor, completions, suppressed_preview);

    execute!(
        stdout,
        cursor::MoveToColumn(0),
        terminal::Clear(ClearType::CurrentLine),
        Print(prompt),
        Print(before)
    )?;

    let preview_width = if let Some(preview) = preview {
        let text = format!(" → {}", preview.display);
        execute!(stdout, Print(style::dim(text.as_str())))?;
        UnicodeWidthStr::width(text.as_str())
    } else {
        0
    };

    let after_width = UnicodeWidthStr::width(after.as_str());
    execute!(stdout, Print(after))?;

    let move_left = after_width + preview_width;
    if move_left > 0 {
        execute!(stdout, cursor::MoveLeft(move_left as u16))?;
    }
    stdout.flush()
}

fn insertion_preview(buffer: &[char], cursor: usize) -> Option<(usize, &'static str)> {
    let start = word_start(buffer, cursor);
    if start == cursor {
        return None;
    }
    let word = buffer[start..cursor].iter().collect::<String>();
    symbol_insertion(&word).map(|symbol| (start, symbol))
}

fn symbol_insertion(word: &str) -> Option<&'static str> {
    Some(match word {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "omicron" => "ο",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        _ => return None,
    })
}

fn word_left(buffer: &[char], cursor: usize) -> usize {
    let mut index = cursor;
    while index > 0 && buffer[index - 1].is_whitespace() {
        index -= 1;
    }
    while index > 0 && !buffer[index - 1].is_whitespace() {
        index -= 1;
    }
    index
}

fn word_right(buffer: &[char], cursor: usize) -> usize {
    let mut index = cursor;
    while index < buffer.len() && !buffer[index].is_whitespace() {
        index += 1;
    }
    while index < buffer.len() && buffer[index].is_whitespace() {
        index += 1;
    }
    index
}

fn history_up(
    history: &History,
    index: &mut usize,
    draft: &mut Option<Vec<char>>,
    current: &[char],
) -> Option<Vec<char>> {
    if *index == history.len() {
        *draft = Some(current.to_vec());
    }
    if *index == 0 {
        return None;
    }
    *index -= 1;
    Some(history.entries[*index].chars().collect())
}

fn history_down(
    history: &History,
    index: &mut usize,
    draft: &mut Option<Vec<char>>,
) -> Option<Vec<char>> {
    if *index >= history.len() {
        return None;
    }
    *index += 1;
    if *index == history.len() {
        Some(draft.take().unwrap_or_default())
    } else {
        Some(history.entries[*index].chars().collect())
    }
}

#[derive(Clone, Debug)]
struct Preview {
    start: usize,
    replacement: String,
    display: String,
}

fn active_preview(
    buffer: &[char],
    cursor: usize,
    completions: &[String],
    suppressed: bool,
) -> Option<Preview> {
    if suppressed {
        return None;
    }

    let start = word_start(buffer, cursor);
    if start == cursor {
        return None;
    }
    let word = buffer[start..cursor].iter().collect::<String>();

    if let Some((start, symbol)) = insertion_preview(buffer, cursor) {
        return Some(Preview {
            start,
            replacement: symbol.to_string(),
            display: symbol.to_string(),
        });
    }

    let command_context = start == 0 && word.starts_with(':');
    let candidate = completions
        .iter()
        .filter(|candidate| {
            if command_context {
                candidate.starts_with(':')
            } else {
                !candidate.starts_with(':')
            }
        })
        .filter(|candidate| candidate.starts_with(&word))
        .min()?
        .to_string();

    if candidate == word {
        return None;
    }

    Some(Preview {
        start,
        replacement: candidate.clone(),
        display: candidate,
    })
}

fn accept_preview(buffer: &mut Vec<char>, cursor: &mut usize, preview: &Preview) {
    buffer.splice(preview.start..*cursor, preview.replacement.chars());
    *cursor = preview.start + preview.replacement.chars().count();
}

fn word_start(buffer: &[char], cursor: usize) -> usize {
    let mut start = cursor;
    while start > 0 && is_word_character(buffer[start - 1]) {
        start -= 1;
    }
    start
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '?' | ':')
}

pub(crate) fn is_complete(input: &str) -> bool {
    let mut parens = 0i32;
    let mut brackets = 0i32;
    let mut comment = false;

    for character in input.chars() {
        if comment {
            if character == '\n' {
                comment = false;
            }
            continue;
        }

        if character == '#' {
            comment = true;
            continue;
        }

        match character {
            '(' => parens += 1,
            ')' => parens -= 1,
            '[' => brackets += 1,
            ']' => brackets -= 1,
            _ => {}
        }
    }

    parens <= 0 && brackets <= 0
}

struct RawMode;

impl RawMode {
    fn enable() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

pub struct History {
    entries: Vec<String>,
    path: Option<PathBuf>,
}

impl History {
    fn load() -> Self {
        let path = default_history_path();
        if let Some(path) = &path {
            log::debug!("loading history from {}", path.display());
        }
        let entries = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|text| {
                text.lines()
                    .map(unescape_history)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        log::debug!("loaded {} history entries", entries.len());
        Self { entries, path }
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn remember(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() || self.entries.last().is_some_and(|last| last == line) {
            return;
        }
        self.entries.push(line.to_string());
        if self.entries.len() > 1000 {
            self.entries.remove(0);
        }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = self
            .entries
            .iter()
            .map(|line| escape_history(line))
            .collect::<Vec<_>>()
            .join("\n");
        if let Err(error) = std::fs::write(path, format!("{text}\n")) {
            log::warn!("failed to save history to {}: {error}", path.display());
        } else {
            log::debug!(
                "saved {} history entries to {}",
                self.entries.len(),
                path.display()
            );
        }
    }
}

fn state_path() -> Option<PathBuf> {
    if let Some(state) = env::var_os("XDG_STATE_HOME").filter(|s| !s.is_empty()) {
        Some(PathBuf::from(state).join(CARGO_PKG_NAME))
    } else {
        env::home_dir().map(|home| home.join(format!(".{CARGO_PKG_NAME}")))
    }
}

pub fn default_history_path() -> Option<PathBuf> {
    state_path().map(|state| state.join(format!("{CARGO_PKG_NAME}-repl-history")))
}

pub fn default_log_path() -> Option<PathBuf> {
    state_path().map(|state| state.join(format!("{CARGO_PKG_NAME}.log")))
}

fn escape_history(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    for character in line.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            _ => output.push(character),
        }
    }
    output
}

fn unescape_history(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match characters.next() {
            Some('n') => output.push('\n'),
            Some('\\') => output.push('\\'),
            Some(other) => {
                output.push('\\');
                output.push(other);
            }
            None => output.push('\\'),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_insertion_words() {
        assert_eq!(symbol_insertion("theta"), Some("θ"));
        assert_eq!(symbol_insertion("pi"), Some("π"));
        assert_eq!(symbol_insertion("not-a-symbol"), None);
    }

    #[test]
    fn previews_only_the_current_word() {
        let buffer = "sin(theta".chars().collect::<Vec<_>>();
        assert_eq!(insertion_preview(&buffer, buffer.len()), Some((4, "θ")));

        let buffer = "thetas".chars().collect::<Vec<_>>();
        assert_eq!(insertion_preview(&buffer, buffer.len()), None);
    }

    #[test]
    fn completion_preview_chooses_one_candidate_and_greek_wins() {
        let completions = ["sin".to_string(), "cos".to_string()];
        let buffer = "si".chars().collect::<Vec<_>>();
        let preview = active_preview(&buffer, buffer.len(), &completions, false).unwrap();
        assert_eq!(preview.replacement, "sin");
        assert_eq!(preview.start, 0);

        let buffer = "theta".chars().collect::<Vec<_>>();
        let preview = active_preview(&buffer, buffer.len(), &completions, false).unwrap();
        assert_eq!(preview.replacement, "θ");
        assert!(active_preview(&buffer, buffer.len(), &completions, true).is_none());
    }
}
