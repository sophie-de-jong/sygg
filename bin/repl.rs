//! Interactive crossterm REPL and shared line processing.

use std::io::{self, BufRead, IsTerminal};
use std::path::PathBuf;

use crate::error::pretty_error;
use crate::style;
use egg::StopReason;
use sygg::engine::{AlgebraEngine, EnvValue};
use sygg::parser::{Binding, pretty_recexpr};
use sygg::{Parser, StrategyResult, TokenKind, pretty_recexpr_exact};

use crate::editor::LineEditor;
use crate::{CARGO_PKG_NAME, VERSION_AND_GIT_HASH};

pub const COMMANDS: &[&str] = &[
    ":help",
    ":quit",
    ":q",
    ":exit",
    ":import",
    ":load",
    ":rules",
    ":rule",
    ":enable",
    ":disable",
    ":strategies",
    ":env",
    ":vars",
    ":var",
    ":del",
    ":delete",
    ":reset",
    ":version",
];

#[derive(Clone, Copy, Debug)]
pub struct ReplOptions {
    pub banner: bool,
}

/// Run the interactive REPL, or a plain line-oriented loop when stdin is not
/// a terminal.
pub fn run(engine: &mut AlgebraEngine, options: ReplOptions) -> io::Result<()> {
    let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();

    if !interactive {
        log::debug!("stdin is not a terminal; using plain input mode");
        let stdin = io::stdin();
        let mut pending = String::new();

        for line in stdin.lock().lines() {
            let mut line = line?;
            let explicit_continuation = line.trim_end().ends_with('\\');
            if explicit_continuation {
                let position = line.rfind('\\').unwrap();
                line.remove(position);
            }
            if !pending.is_empty() {
                pending.push('\n');
            }
            pending.push_str(&line);

            if !explicit_continuation && crate::editor::is_complete(&pending) {
                if !process_line(engine, &pending) {
                    return Ok(());
                }
                pending.clear();
            }
        }

        if !pending.trim().is_empty() {
            process_line(engine, &pending);
        }
        return Ok(());
    }

    if options.banner {
        print_banner(engine);
    }

    let mut editor = LineEditor::new();

    loop {
        let candidates = completion_candidates(engine);

        match editor.read_complete_line(&candidates) {
            Ok(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                editor.history.remember(&line);
                if !process_line(engine, &line) {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => break,
            Err(err) => return Err(err),
        }
    }

    editor.history.save();
    Ok(())
}

pub fn completion_candidates(engine: &AlgebraEngine) -> Vec<String> {
    let mut candidates = COMMANDS
        .iter()
        .map(|command| command.to_string())
        .collect::<Vec<_>>();
    candidates.extend(engine.env().map(|(name, _)| name.to_string()));
    candidates.sort();
    candidates.dedup();
    candidates
}

/// Process one input line. Returns `false` if the user quit the program.
pub fn process_line(engine: &mut AlgebraEngine, input: &str) -> bool {
    let input = input.replace('\n', " ");
    let input = input.trim();
    log::debug!("input: {input}");
    if input.is_empty() {
        return true;
    }

    if let Some(command) = input.strip_prefix(':') {
        return process_command(engine, command);
    }

    let mut parser = Parser::new(input);

    if parser.peek().kind == TokenKind::Let {
        match parser.parse_let() {
            Ok(binding) => apply_binding(engine, binding),
            Err(error) => print_error(error),
        }
        return true;
    }

    let expr = match parser.parse_expression() {
        Ok(expr) => expr,
        Err(err) => {
            print_error(err);
            return true;
        }
    };

    match engine.simplify(&expr) {
        Ok(results) => print_results(&results),
        Err(error) => print_error(error),
    }
    true
}

fn apply_binding(engine: &mut AlgebraEngine, binding: Binding) {
    match binding {
        Binding::Variable { name, value } => {
            let pretty = pretty_recexpr(&value);
            match engine.define_var(name.as_str(), value) {
                Ok(()) => println!(
                    "  {} {} {}",
                    style::cyan(name.as_str()),
                    style::dim("="),
                    style::green(pretty)
                ),
                Err(error) => print_error(error),
            }
        }
        Binding::Function { name, params, body } => {
            let pretty = pretty_recexpr(&body);
            let params = params
                .into_iter()
                .map(|param| egg::Symbol::from(param.as_str()))
                .collect::<Vec<_>>();
            let signature = params
                .iter()
                .map(|param| param.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            match engine.define_function(name.as_str(), params, body) {
                Ok(()) => println!(
                    "  {} {} {}",
                    style::cyan(format!("{name}({signature})")),
                    style::dim("="),
                    style::green(pretty)
                ),
                Err(error) => print_error(error),
            }
        }
    }
}

fn process_command(engine: &mut AlgebraEngine, command_line: &str) -> bool {
    let mut parts = command_line.splitn(2, char::is_whitespace);
    let command = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();

    match command {
        "quit" | "q" | "exit" => return false,
        "help" => print_help(),
        "import" | "load" => {
            if rest.is_empty() {
                print_error("usage: :import <file>");
            } else {
                let path = unquote(rest);
                match engine.load_rules_file(&path) {
                    Ok(count) => print_note(format!(
                        "loaded {count} rule{} from {}",
                        if count == 1 { "" } else { "s" },
                        path.display()
                    )),
                    Err(error) => print_error(error),
                }
            }
        }
        "rules" => print_rules(engine),
        "rule" => {
            if rest.is_empty() {
                print_error("usage: :rule <lhs => rhs>");
            } else {
                match Parser::new(rest).parse_anonymous_rule() {
                    Ok(rules) => match engine.add_rules(rules) {
                        Ok(count) => print_note(format!(
                            "added {count} sandbox rule{}",
                            if count == 1 { "" } else { "s" }
                        )),
                        Err(error) => print_error(error),
                    },
                    Err(error) => print_error(error),
                }
            }
        }
        "enable" | "disable" => {
            if rest.is_empty() {
                print_error(format!("usage: :{command} <rule>"));
            } else {
                match engine.set_rule_enabled(rest, command == "enable") {
                    Ok(()) => print_note(format!(
                        "{} `{rest}`",
                        if command == "enable" {
                            "enabled"
                        } else {
                            "disabled"
                        }
                    )),
                    Err(error) => print_error(error),
                }
            }
        }
        "strategies" => print_strategies(engine),
        "env" | "vars" => print_env(engine),
        "var" => {
            let input = format!("let {rest}");
            match Parser::new(&input).parse_let() {
                Ok(binding) => apply_binding(engine, binding),
                Err(error) => print_error(error),
            }
        }
        "del" | "delete" => {
            if rest.is_empty() {
                print_error("usage: :del <name>");
            } else if engine.remove_var(rest) {
                print_note(format!("removed `{rest}`"));
            } else {
                print_error(format!("no such variable `{rest}`"));
            }
        }
        "reset" => {
            engine.clear_vars();
            print_note("cleared user bindings");
        }
        "version" => print_version(),
        "" => {}
        other => print_error(format!("unknown command `:{other}`; try :help")),
    }

    true
}

fn unquote(text: &str) -> PathBuf {
    let text = text.trim();
    let unquoted = if text.len() >= 2
        && ((text.starts_with('"') && text.ends_with('"'))
            || (text.starts_with('\'') && text.ends_with('\'')))
    {
        &text[1..text.len() - 1]
    } else {
        text
    };
    PathBuf::from(unquoted)
}

pub fn print_help() {
    println!();
    println!("  {}", style::bold(style::cyan("Input")));
    help_entry("<expression>", "simplify using several strategies");
    help_entry("let <name> = <expr>", "define a variable");
    help_entry(":var <name> = <expr>", "same as above");
    help_entry(":import <file>", "load rewrite rules from a file");
    println!();

    println!("  {}", style::bold(style::cyan("Rewrite rules")));
    println!("    Each line in a rules file has the form:");
    println!(
        "        {}",
        style::green("name: left-hand side => right-hand side")
    );
    println!("    Identifiers are pattern variables:");
    println!("        {}", style::green("commute: x + y => y + x"));
    println!("    Rules are named, bidirectional with <=>, and conditional:");
    println!("        {}", style::green("div-self: a / a => 1 if a != 0"));
    println!(
        "        {}",
        style::green("factor: a * b + a * c => a * (b + c)")
    );
    println!(
        "    Conditions support arithmetic, comparisons ({}) and boolean operators (and / or / not).",
        style::yellow("==, !=, <, <=, >, >=")
    );
    println!("    Add runtime type constraints with `where x: real, v: vector`.");
    println!("    Define functions with `let f(x) = x^2`; `:del` removes bindings.");
    println!("    Comments start with {}.", style::yellow("#"));
    println!();

    println!("  {}", style::bold(style::cyan("Commands")));
    help_entry(":help", "show this help");
    help_entry(":rules", "list loaded rules");
    help_entry(":rule <lhs => rhs>", "add an anonymous sandbox rule");
    help_entry(":enable <rule>", "enable a rule");
    help_entry(":disable <rule>", "disable a rule");
    help_entry(":strategies", "list simplification strategies and costs");
    help_entry(":env, :vars", "list environment bindings");
    help_entry(":del <name>", "remove a variable or function");
    help_entry(":reset", "remove user bindings");
    help_entry(":version", "show version information");
    help_entry(":quit, :q", "exit");
    println!();
}

fn help_entry(syntax: &str, description: &str) {
    println!(
        "    {}  {}",
        style::cyan(format!("{syntax:<24}")),
        style::dim(description)
    );
}

pub fn print_version() {
    println!(
        "  {} {}",
        style::bold(style::cyan(CARGO_PKG_NAME)),
        VERSION_AND_GIT_HASH
    );
}

pub fn print_error(message: impl Into<sygg::error::AlgebraError>) {
    println!("{}", pretty_error(&message.into()));
}

pub fn print_note(message: impl std::fmt::Display) {
    println!("  {}", style::dim(message));
}

pub fn print_banner(engine: &AlgebraEngine) {
    println!(
        "{} {}",
        style::bold(style::cyan(CARGO_PKG_NAME)),
        style::dim(format!(
            "v{} · symbolic algebra powered by egg",
            VERSION_AND_GIT_HASH
        ))
    );
    println!(
        "{}",
        style::dim(format!(
            "{} rules · {} bindings",
            engine.rules().len(),
            engine.env().count()
        ))
    );
    println!("{}", style::dim("Type :help for commands"));
    println!();
}

pub fn print_results(results: &[StrategyResult]) {
    if results.is_empty() {
        println!("  {}", style::dim("(no result)"));
        return;
    }

    let label_width = results
        .iter()
        .map(|result| result.strategy.len())
        .max()
        .unwrap_or(0);

    for result in results {
        let label = format!("{:<label_width$}", result.strategy);
        let cost = format!("[{} {}]", result.cost_kind, result.cost);
        print!(
            "  {}  {}  {}  {}",
            style::cyan(label),
            style::dim("→"),
            style::green(result.expression.as_str()),
            style::dim(cost)
        );
        match &result.stop_reason {
            StopReason::Saturated => {}
            StopReason::IterationLimit(_) => print!("{}", style::dim(" ~iteration limit")),
            StopReason::NodeLimit(_) => print!("{}", style::dim(" ~node limit")),
            StopReason::TimeLimit(_) => print!("{}", style::dim(" ~time limit")),
            StopReason::Other(reason) => print!("{}", style::dim(format!(" ~{reason}"))),
        }
        println!();
    }
}

pub fn print_rules(engine: &AlgebraEngine) {
    if engine.rules().is_empty() {
        print_note("no rules loaded");
    } else {
        println!(
            "  {}",
            style::dim(format!(
                "{} rule{}",
                engine.rules().len(),
                if engine.rules().len() == 1 { "" } else { "s" }
            ))
        );
        let width = engine
            .rules()
            .iter()
            .map(|rule| rule.name.len())
            .max()
            .unwrap_or(0);
        for rule in engine.rules() {
            let name = format!("{:<width$}", rule.name);
            let name = if rule.enabled {
                style::cyan(name)
            } else {
                style::dim(name)
            };
            print!(
                "  {}  {} {} {}",
                name,
                pretty_recexpr_exact(&rule.lhs),
                style::dim("=>"),
                pretty_recexpr_exact(&rule.rhs)
            );
            if let Some(condition) = &rule.condition {
                print!(" {} {}", style::dim("if"), condition);
            }
            if !rule.where_clause.is_empty() {
                let types = rule
                    .where_clause
                    .iter()
                    .map(|(name, ty)| format!("{name}: {ty}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                print!(" {} {}", style::dim("where"), types);
            }
            println!();
            println!(
                "  {}  {}",
                " ".repeat(width),
                style::dim(rule.origin.as_str())
            );
        }
    }
}

pub fn print_strategies(engine: &AlgebraEngine) {
    println!("  {}", style::dim("strategies"));
    let width = engine
        .strategies()
        .map(|strategy| strategy.name().len())
        .max()
        .unwrap_or(0);
    for strategy in engine.strategies() {
        println!(
            "  {}  {}  {}",
            style::cyan(format!("{:<width$}", strategy.name())),
            strategy.description(),
            style::dim(format!("[{}]", strategy.cost_kind()))
        );
    }
}

pub fn print_env(engine: &AlgebraEngine) {
    if engine.env().len() == 0 {
        print_note("no bindings");
        return;
    }

    println!(
        "  {}",
        style::dim(format!(
            "{} binding{}",
            engine.env().len(),
            if engine.env().len() == 1 { "" } else { "s" }
        ))
    );
    for (name, value) in engine.env() {
        match value {
            EnvValue::Variable(value) => {
                println!(
                    "  {} {} {}",
                    style::cyan(name),
                    style::dim("="),
                    style::green(pretty_recexpr(value))
                );
            }
            EnvValue::Function(function) => {
                let params = function
                    .params
                    .iter()
                    .map(|param| param.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                println!(
                    "  {}{} = {}",
                    style::cyan(name),
                    style::cyan(format!("({params})")),
                    style::green(pretty_recexpr(&function.body))
                )
            }
            EnvValue::BuiltinVariable(_) => {
                println!(
                    "  {} {} {}",
                    style::cyan(name),
                    style::dim("="),
                    style::dim("<builtin>")
                );
            }
            EnvValue::BuiltinFunction(function) => {
                println!("  {} = {}", style::cyan(function), style::dim("<builtin>"))
            }
        }
    }
}
