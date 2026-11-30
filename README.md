# sygg

A symbolic algebra REPL and simplifier written in Rust, powered by
[egg](https://github.com/egraphs-good/egg).

`sygg` does not insist on one canonical "simplified" answer.  Every rule is
loaded into the same e-graph, and strategies differ only in the extraction
cost used to choose an equivalent form.  For example:

```text
expr › x * (y + z)
  simplified  →  x * (y + z)  [size 8]
  expanded    →  x * y + x * z  [size 11]

expr › x + x
  simplified  →  2 * x  [size 4]

expr › x * x
  simplified  →  x^2  [size 3]
```

## Features

- **Pratt parser** with full operator precedence, right-associative `^`,
  unary minus, function calls, vectors and matrices.
- **Precedence-aware pretty printing** with the minimum necessary
  parentheses, including round-trippable complex and negative approximate
  constants.
- **Rewrite rules from files** using readable syntax such as
  `commute: x + y => y + x`, with bidirectional `<=>`, conditional
  `if ...`, and runtime `where v: vec, a: real` type constraints.
- **Rule lifecycle controls**: enable/disable loaded rules and add anonymous
  sandbox rules for the lifetime of the shell session.
- **Unified streaming parser** for expressions, conditions and rule files,
  with rustc-style diagnostics, source previews and file locations.  Input
  nesting is bounded so pathological expressions report an error instead of
  overflowing the stack.
- **Variables and functions**: `let pi = 3.14`, `let z = x + y`, and
  `let f(x) = x^2`, with cycle and shadowing checks.
- **Complex values** via the built-in `i`, exact rational results such as
  `1/3`, plus an `exact` strategy and `~`-marked approximate literals.
- **Builtin functions live in the environment**, so they appear in `:env`
  and can be removed with `:del` (and restored with `:reset`).
- **Constant folding** via egg's `Analysis` trait for reals, vectors and
  matrices: arithmetic, functions, matrix products, powers, determinants,
  transposes and more.  A built-in AC chain-collapse rewrite flattens
  repeated summands/factors (`x + x + ...`, `x * x * ...`) inside the
  e-graph.  It also materializes non-binary sums as hash-consed n-ary `AddN`
  nodes with multiset equality, so AC-equivalent sums share an e-class
  instead of being represented only as binary reassociations.
- **Cost-based strategies**: all rules run together in one e-graph; a
  size/depth cost kind, per-node weights and optional structural penalties
  decide which equivalent form each strategy displays.  The `exact`
  strategy preserves rational and non-approximate forms, while other
  strategies may display them as approximate decimals.
- **Preset rule file** `rules/core.rw` is loaded by default; use
  `--no-default-rules` to start with an empty rule set.
- **Modern crossterm REPL** with history, completion, multi-line input,
  Ctrl-C/Ctrl-D handling and word-wise editing.  Styling uses crossterm.

## Build and run

```bash
cargo build --release
./target/release/sygg
```

Or with Cargo:

```bash
cargo run
```

Colour is enabled only when standard output is a terminal.  Use `--no-color`
or the `NO_COLOR` environment variable to disable it explicitly.

Pass one or more rule files at startup:

```bash
cargo run -- examples/rules.rw
cargo run -- --no-default-rules -r my-rules.rw
```

## REPL

```text
sygg › let pi = 3.14
  pi = 3.14
sygg › 2 * pi
  simplified  →  6.28  [size 1]
sygg › :import examples/rules.rw
  loaded 5 rules from examples/rules.rw
sygg › (a * b) ^ 2
  simplified  →  a^2 * b^2  [size 8]
```

Useful commands:

| Command | Meaning |
| --- | --- |
| `:help` | Show help |
| `:import <file>` | Load rewrite rules (alias `:load`) |
| `:rules` | List all loaded rules |
| `:rule <lhs => rhs>` | Add an anonymous sandbox rule |
| `:enable <rule>` | Enable a loaded rule |
| `:disable <rule>` | Disable a loaded rule |
| `:strategies` | List strategies and their cost metric |
| `:env` | List environment bindings |
| `:var <name> = <expr>` | Define a variable |
| `:del <name>` | Remove a variable or function |
| `:reset` | Remove user bindings |
| `:quit`, `:q` | Exit |

Keys:

- `Ctrl-C` / `Ctrl-D` exits the REPL.
- `Up` / `Down` browse history (persisted between sessions).
- `Tab` or `Right` accepts the dimmed completion or Greek-symbol preview.
- Completions show one dimmed candidate at a time; there is no candidate list.
- `Escape` suppresses the current preview.
- `Ctrl-A`/`Home`, `Ctrl-E`/`End`, word movement with `Ctrl-Left/Right` or
  `Alt-B`/`Alt-F`.
- `Ctrl-U`, `Ctrl-K`, `Ctrl-W` edit the line; `Ctrl-L` clears the screen.
- Unclosed `(`, `[` or a trailing `\` continues on the next line.  Piped
  standard input supports the same continuation rules.

## Expression syntax

Precedence from lowest to highest:

| Operators | Associativity |
| --- | --- |
| `+`, `-` | left |
| `*`, `/` | left |
| unary `-` | prefix |
| `^` | right |

Examples:

```text
2 + 3 * 4        = 14
2 ^ 3 ^ 2        = 512      (right associative)
-2 ^ 2           = -4
(-2) ^ 2         = 4
a * (b + c)      keeps its parentheses
a * b + c        prints without extra parentheses
```

Vectors are written `[1, 2, 3]`.  Matrices can use semicolon-separated rows:

```text
[1, 2; 3, 4]
```

The older nested-list spelling `[[1, 2], [3, 4]]` is also accepted.

Function calls use `name(arg, ...)`.  User-defined functions use
`let f(x) = x^2`.  Expressions are limited to 128 nested delimiters; deeper
input reports a parser error rather than aborting.  Built-in functions are
constant-folded where possible:

`sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `sinh`, `cosh`, `tanh`,
`exp`, `ln`, `log` (base 10, or `log(x, base)`), `log2`, `log10`, `sqrt`,
`cbrt`, `abs`, `floor`, `ceil`, `round`, `sign`, `min`, `max`, `dot`, `cross`,
`det`, `transpose`, `norm`.

Unknown function names are kept symbolically.  The built-in `i` is the
imaginary unit; complex arithmetic uses `num-complex`.  Prefixing a numeric
literal with `~` marks it as approximate, for example `let pi = ~3.14`.

## Constants

Primitive constants are:

- real numbers, e.g. `3.14`, `-2`, `1e-6`
- approximate reals, e.g. `~3.14`
- complex scalars, e.g. `i`, `2 + 3 * i`
- vectors, e.g. `[1, 2, 3]`
- matrices, e.g. `[1, 2; 3, 4]`

Supported constant operations include:

- elementwise `+`, `-` for vectors and matrices
- scalar multiplication/division for vectors and matrices
- vector dot product for `u * v`
- matrix multiplication for `A * B`, `A * v`, `u * A`
- matrix power for integer exponents
- elementwise powers for vectors with a real exponent
- elementwise unary functions on vectors and matrices
- `det`, `transpose`, `norm`, `dot`, `cross`, `min`, `max`

Division by zero and out-of-domain values are left symbolic rather than
producing `NaN` or infinities.

## Rewrite rules

A rule file contains one rule per line.  Blank lines and `#` comments are
ignored.  Every rule must have a name.

```text
# A name, then `lhs => rhs`
commute: x + y => y + x
distribute: a * (b + c) => a * b + a * c

# Bidirectional rules are supported
idempotent: x + x <=> 2 * x

# Conditional rules are evaluated against egg's analysis data
div-self: a / a => 1 if a != 0 where a: scalar
pow-zero: a ^ 0 => 1 if a != 0 where a: scalar
add-self: a + a => 2 * a
```

Bare identifiers in a rule are pattern variables and must be bound on the
left-hand side.  A ticked identifier is a literal symbol rather than a
variable: `sin('π) => 0` matches `sin(π)` but not `sin(x)`.

Conditions are a small expression language with arithmetic, comparisons and
boolean operators.  A `where` clause adds runtime type constraints; it may
appear after `if` and may start on a new line:

```text
if a != 0
if a + 1 > b * 2
if a == 0 or b != 0
where v: vector, a: real
```

Supported `where` types are `const`, `scalar`, `real`, `integer`, `complex`,
`vector` (or `vec`), and `matrix` (or `mat`).  Comparisons are `==`, `!=`, `<`, `<=`, `>`, `>=`.  `!=` means "not known to
be equal", so symbolic values satisfy `a != 0`; only an e-class known to be
zero fails.  Boolean operators are `and`/`&&`, `or`/`||`, and `not`/`!`.

The preset rule set lives in [`rules/core.rw`](rules/core.rw) and is loaded
through the same parser as user rule files.  It is read from disk when present, with embedded
copies as a fallback so the binary remains self-contained.  Import rules at
startup:

```bash
sygg my-rules.rw
```

or inside the REPL:

```text
expr › :import my-rules.rw
```

See [`examples/rules.rw`](examples/rules.rw) for a complete example.

## Variables

```text
expr › let pi = 3.14
expr › let z = x + y
expr › z * 2
  simplified  →  2 * (x + y)  [size 8]
  expanded    →  2 * x + 2 * y  [size 11]
```

Variables are unioned with their defining expressions in the e-graph, so they
compose with rewrite rules. Definitions are checked for cycles and may refer to
names that are defined later. Exact division produces rational constants such
as `1/3`; the `exact` strategy displays them exactly while the other
strategies display their approximate decimal form.

Functions are stored in the same environment as variables:
`let f(x, y) = x + y`.  Builtin names cannot be shadowed.  `:del` removes a
variable or function, and `:reset` restores builtin variables such as `i`.

## Strategies

All strategies combine the enabled preset, user and function rules into one
rule set and run them over one e-graph.  When the preset rule file is
loaded, a dynamic AC chain-collapse rewrite flattens repeated summands and
factors inside the e-graph so long chains do not spend the saturation budget
on intermediate forms.  The `exact` strategy penalizes
approximate (`~`) constants; the other strategies prioritize compact forms.  The difference in output comes only from the
extraction cost used after saturation stops.  A strategy is a name,
description, cost kind (`size` or `depth`) and a profile.  The default
profile encodes canonical preferences: products and sums are weighted above
leaves so repeated terms become coefficients and repeated factors become
powers (`x + x -> 2*x`, `x*x -> x^2`), while sums of products are penalized
so factoring wins when node counts are tied.  Each strategy may then adjust
the weights or penalties that match its purpose.

| Strategy | Purpose | Cost |
| --- | --- | --- |
| `simplified` | canonical weighted form | size with canonical weights |
| `expanded` | distributed products and powers | size with sum-in-product/power penalties |
| `factored` | products preferred over sums | size with higher add/sub weights |
| `shallow` | lowest nesting depth | depth with canonical weights |

Identical output strings are shown only once.  A stop-reason marker such as
`~iteration limit` means the runner stopped before saturation; tune the limits
with `--max-iterations`, `--max-nodes`, `--max-depth` and `--time-limit`.
Iterations that discover no new equalities are treated as saturation, so
redundant e-nodes do not keep the runner busy until the time limit.

Saturation uses egg's backoff scheduler for expensive rules and uses
depth-bounded rule application to reject rewrites that would exceed the
configured expression depth.  The depth bound follows Zhang and Flatt's
depth-bounded equality saturation: the depth of an e-class is the minimum
depth among the terms it represents.  This keeps inverse rules such as
distribution and factoring from growing the e-graph without bound while
preserving a single, strategy-independent rule set.  The engine also keeps at
most one constant value in an e-class, so floating-point rounding or underflow
cannot make a literal `0`/`1` rule match an unrelated symbolic term.

## Logging

`sygg` writes to `sygg.log` in the same directory as its history file:

- with `XDG_STATE_HOME` set: `$XDG_STATE_HOME/sygg/sygg.log`
- otherwise: `$HOME/sygg.log`

Use `--log <FILE>` to write to a specific path instead of the default
location.  The log file is appended to on each run.  Its verbosity is
controlled by repeating `-v`:

| Flag | Level |
| --- | --- |
| none | `warn` |
| `-v` | `info` |
| `-vv` | `debug` |
| `-vvv` | `trace` |

Egg's internal logs use the same logger, so `-vv` and above also show e-graph
activity.

## Architecture

- `src/` contains the reusable library: parser, pretty printer, egg language,
  AC argument nodes (`ac_args.rs`), analysis, rewrite parser, condition
  language, AC chain collapse (`ac.rs`) and simplification engine.
- `bin/` contains the frontend: the clap CLI (`main.rs`), REPL command
  processing (`repl.rs`), line editing and history (`editor.rs`), terminal
  styling (`style.rs`), and coloured error rendering (`error.rs`).

## Development

```bash
cargo test
cargo clippy --all-targets
```


## Citing

If you use sygg, its depth-bounded simplification strategy, or its AC chain
collapse, please cite the following works.

### egg

```bibtex
@article{2021-egg,
  author    = {Willsey, Max and Nandi, Chandrakana and Wang, Yisu Remy and Flatt, Oliver and Tatlock, Zachary and Panchekha, Pavel},
  title     = {egg: Fast and Extensible Equality Saturation},
  journal   = {Proc. ACM Program. Lang.},
  volume    = {5},
  number    = {POPL},
  articleno = {23},
  numpages  = {29},
  year      = {2021},
  month     = jan,
  publisher = {Association for Computing Machinery},
  doi       = {10.1145/3434304},
  url       = {https://doi.org/10.1145/3434304}
}
```

### Depth-bounded equality saturation

```bibtex
@inproceedings{zhang2023termination,
  author    = {Yihong Zhang and Oliver Flatt},
  title     = {Ensuring the Termination of Equality Saturation for Terminating Term Rewriting Systems},
  booktitle = {E-Graph Research, Applications, Practices, and Human-factors Symposium (EGRAPHS@PLDI)},
  year      = {2023},
  url       = {https://effect.systems/doc/egraphs-2023-theory/paper.pdf}
}
```

### Associative-commutative equality saturation

```bibtex
@inproceedings{rosin2026ac,
  author    = {Tarik Rosin and Marcel Ullrich and Sebastian Hack},
  title     = {Associativity and Commutativity in Equality Saturation},
  booktitle = {E-Graph Research, Applications, Practices, and Human-factors Symposium (EGRAPHS@PLDI)},
  year      = {2026},
  url       = {https://arxiv.org/abs/2610.01198}
}
```
