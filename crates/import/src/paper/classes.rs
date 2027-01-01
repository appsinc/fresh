//! The class pass and the token merge: where the report gets its truth.
//!
//! Every class string that arrives, on a node or inside a `cva` table,
//! goes through `doc`'s own class parser against the merged theme, and the
//! parser's verdicts become report entries:
//!
//! - accepted and untouched → **mapped**;
//! - accepted through a v3 → v4 rename → **normalised** (the one rewrite
//!   D-055 permits; the rename table is `doc::scope::V3_RENAMES`, which is
//!   the spec's list; this crate deliberately has no second copy);
//! - refused → **preserved inert** on the node, exactly as written (D-055).
//!
//! Tokens merge before any class is read, because a conflict changes how a
//! class spells itself: when their `--color-accent` loses its name to ours,
//! every imported `bg-accent` must follow it to `bg-accent-paper`
//! (`doc::theme::follow_class`), or the import would silently repaint.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::jsx::{Cva, Node, Tree};
use doc::theme::{Namespace, Theme, follow_class};

use crate::report::{Disposition, Report};

/// What the token merge decided.
pub(crate) struct Tokens {
    /// Ours plus everything that arrived, under its final name. What every
    /// imported class is parsed against.
    pub merged: Theme,
    /// The tokens to write into the document: additions only, never an
    /// overwrite (0047: theirs arrives suffixed, never clobbers).
    pub additions: Vec<(Namespace, String, String)>,
    /// `(namespace, their name, final name)` for every conflict, so class
    /// strings can follow their token to where it actually landed.
    renames: Vec<(Namespace, String, String)>,
}

/// Merge an incoming `@theme` into ours.
pub(crate) fn merge(ours: &Theme, css: &str, report: &mut Report) -> Tokens {
    let theirs = Theme::parse(css);
    let mut tokens = Tokens {
        merged: ours.clone(),
        additions: Vec::new(),
        renames: Vec::new(),
    };

    for (ns, name, value) in theirs.tokens() {
        let item = format!("--{}-{name}", ns.prefix());
        match ours.get(ns, name) {
            None => {
                tokens.merged.set(ns, name, value);
                tokens
                    .additions
                    .push((ns, name.to_string(), value.to_string()));
                report.push("@theme", &item, Disposition::Mapped);
            }
            Some(existing) if existing == value => {
                // Same name, same value: already here, nothing to write.
                report.push("@theme", &item, Disposition::Mapped);
            }
            Some(existing) => {
                let arrived = free_name(&tokens.merged, ns, name);
                tokens.merged.set(ns, &arrived, value);
                tokens
                    .additions
                    .push((ns, arrived.clone(), value.to_string()));
                report.token_conflicts.push((
                    name.to_string(),
                    existing.to_string(),
                    value.to_string(),
                    arrived.clone(),
                ));
                tokens.renames.push((ns, name.to_string(), arrived));
            }
        }
    }

    for line in theirs.unknown() {
        report.push(
            "@theme",
            line,
            Disposition::Dropped {
                reason: "no namespace in the subset's @theme owns this prefix \
                         (0004-tailwind-subset.md)"
                    .to_string(),
            },
        );
    }

    tokens
}

/// The first free `name-paper`, `name-paper-2`, … under the namespace.
fn free_name(merged: &Theme, ns: Namespace, name: &str) -> String {
    let base = format!("{name}-paper");
    if merged.get(ns, &base).is_none() {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}-{n}");
        if merged.get(ns, &candidate).is_none() {
            return candidate;
        }
        n += 1;
    }
}

/// One class string: renames followed, classes parsed, entries reported.
/// Returns the canonical spelling (accepted in section order, inert last).
pub(crate) fn pass(class: &str, node: &str, tokens: &Tokens, report: &mut Report) -> String {
    let mut moved = class.to_string();
    for (ns, from, to) in &tokens.renames {
        moved = follow_class(&moved, *ns, from, to);
    }

    let (list, verdicts) = doc::parse_classes(&moved, &tokens.merged);

    for (from, to) in verdicts.renamed() {
        report.push(
            node,
            from,
            Disposition::Normalised {
                to: (*to).to_string(),
            },
        );
    }
    for reject in verdicts.rejects() {
        report.push(node, reject.class(), Disposition::Inert);
    }
    // Every accepted class that did not come through a rename arrived as-is.
    let mut renamed_to: Vec<&str> = verdicts.renamed().iter().map(|(_, to)| *to).collect();
    for accepted in list.accepted() {
        if let Some(at) = renamed_to.iter().position(|to| *to == accepted.utility) {
            renamed_to.swap_remove(at);
            continue;
        }
        report.push(node, &accepted.text(), Disposition::Mapped);
    }

    list.text()
}

/// A whole tree rewritten: every `class` canonicalised through [`pass`],
/// every `cva` table's strings too. Nothing else changes.
pub(crate) fn rewrite(tree: &Tree, tokens: &Tokens, report: &mut Report) -> Tree {
    let mut out = Tree::new(
        &tree.name,
        rewrite_node(&tree.root, &tree.name, tokens, report),
    );
    out.props = tree.props.clone();
    for (name, table) in &tree.cva {
        out.cva.insert(
            name.clone(),
            rewrite_cva(&tree.name, name, table, tokens, report),
        );
    }
    out
}

fn rewrite_node(node: &Node, path: &str, tokens: &Tokens, report: &mut Report) -> Node {
    let mut out = Node::default();
    for (key, value) in node.props() {
        if key == "class" {
            out.set(key, &pass(value, path, tokens, report));
        } else {
            out.set(key, value);
        }
    }
    for (index, child) in node.children().iter().enumerate() {
        let step = if child.is_text() {
            path.to_string()
        } else {
            format!("{path} › {}[{index}]", child.tag())
        };
        out.push(rewrite_node(child, &step, tokens, report));
    }
    out
}

fn rewrite_cva(
    component: &str,
    table: &str,
    cva: &Cva,
    tokens: &Tokens,
    report: &mut Report,
) -> Cva {
    let mut out = Cva {
        base: pass(
            &cva.base,
            &format!("{component} · cva {table}"),
            tokens,
            report,
        ),
        variants: BTreeMap::new(),
        defaults: cva.defaults.clone(),
        compound: Vec::new(),
    };
    for (variant, values) in &cva.variants {
        let mut rewritten = BTreeMap::new();
        for (value, classes) in values {
            rewritten.insert(
                value.clone(),
                pass(
                    classes,
                    &format!("{component} · cva {table}.{variant}={value}"),
                    tokens,
                    report,
                ),
            );
        }
        out.variants.insert(variant.clone(), rewritten);
    }
    for compound in &cva.compound {
        out.compound.push(doc::jsx::Compound {
            when: compound.when.clone(),
            class: pass(
                &compound.class,
                &format!("{component} · cva {table} compound"),
                tokens,
                report,
            ),
        });
    }
    out
}

/// Cut every top-level `@theme { ... }` block out of the text.
///
/// Returns `(css, rest)`: the blocks joined into one stylesheet for
/// [`Theme::parse`], and the text with the blocks removed, which is the JSX
/// module. Paper's token export is CSS custom properties, so a person
/// pasting "the whole file" pastes both at once and this is what accepts it.
///
/// Comments (`//`, `/* ... */`) and string literals (`"..."`, `'...'`,
/// `` `...` ``) are skipped verbatim so `@theme {` inside them is treated as
/// text, not a block. An unclosed `@theme {` is reported as dropped and
/// removed from `rest` rather than left as broken CSS in JSX text.
pub(crate) fn split_theme(source: &str, report: &mut Report) -> (String, String) {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut css_body = String::new();
    let mut rest = String::new();
    let mut seg_start = 0usize;
    let mut i = 0usize;

    while i < len {
        match bytes[i] {
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i = skip_block_comment(bytes, i + 2);
            }
            b'"' | b'\'' => {
                i = skip_quoted(bytes, i, false);
            }
            b'`' => {
                i = skip_quoted(bytes, i, true);
            }
            b'@' if source[i..].starts_with("@theme") && theme_boundary(source, i) => {
                let after = &source[i + "@theme".len()..];
                let ws = after.len() - after.trim_start().len();
                if !after[ws..].starts_with('{') {
                    i += "@theme".len();
                    continue;
                }
                let body_start = i + "@theme".len() + ws + 1;
                rest.push_str(&source[seg_start..i]);
                match find_theme_close(bytes, body_start) {
                    Some(close) => {
                        css_body.push_str(&source[body_start..close]);
                        css_body.push('\n');
                        i = close + 1;
                        seg_start = i;
                    }
                    None => {
                        let snippet: String = source[i..].chars().take(40).collect();
                        report.push(
                            "@theme",
                            &snippet,
                            Disposition::Dropped {
                                reason: "unclosed @theme block: missing closing `}`".to_string(),
                            },
                        );
                        seg_start = len;
                        break;
                    }
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    rest.push_str(&source[seg_start..]);

    if css_body.is_empty() {
        (String::new(), rest)
    } else {
        (format!("@theme {{\n{css_body}}}\n"), rest)
    }
}

/// True when `@theme` at `start` is not preceded by an identifier character.
fn theme_boundary(source: &str, start: usize) -> bool {
    source[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$'))
}

/// Advance past a `/* ... */` comment starting right after `/*`.
fn skip_block_comment(bytes: &[u8], mut i: usize) -> usize {
    let len = bytes.len();
    while i + 1 < len {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return i + 2;
        }
        i += 1;
    }
    len
}

/// Advance past a quoted or template string starting at its opening delimiter.
/// Single- and double-quoted strings stop at an unescaped newline so an
/// apostrophe in JSX text (e.g. `It's`) cannot swallow the rest of the file.
fn skip_quoted(bytes: &[u8], start: usize, allow_newline: bool) -> usize {
    let quote = bytes[start];
    let len = bytes.len();
    let mut i = start + 1;
    while i < len {
        let b = bytes[i];
        if b == b'\\' {
            i = (i + 2).min(len);
            continue;
        }
        if b == quote {
            return i + 1;
        }
        if !allow_newline && b == b'\n' {
            return i;
        }
        i += 1;
    }
    len
}

/// Find the closing `}` matching an already-opened `@theme {`, skipping
/// comments and strings inside the block.
fn find_theme_close(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    let mut depth = 1usize;
    let mut i = start;
    while i < len {
        match bytes[i] {
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i = skip_block_comment(bytes, i + 2);
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' | b'\'' => {
                i = skip_quoted(bytes, i, false);
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}
