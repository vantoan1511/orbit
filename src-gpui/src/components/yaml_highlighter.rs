use orbit_ui::{HighlightKind, HighlightSpan, SyntaxHighlighter};

/// Pure-Rust line-level YAML syntax highlighter for [`orbit_ui::CodeEditor`].
///
/// Highlights comments, document markers (`---` / `...`), mapping keys, list hyphens,
/// anchors/aliases (`&foo` / `*foo`), quoted strings, numbers, booleans, nulls, and flow
/// punctuation without adding any external parser crates.
#[derive(Debug, Default, Clone, Copy)]
pub struct YamlSyntaxHighlighter;

impl SyntaxHighlighter for YamlSyntaxHighlighter {
    fn highlight_line(&self, line: &str) -> Vec<HighlightSpan> {
        let mut spans = Vec::new();
        let bytes = line.as_bytes();
        let len = bytes.len();
        if len == 0 {
            return spans;
        }

        let indent = bytes.iter().take_while(|&&b| b == b' ' || b == b'\t').count();
        let trimmed = &line[indent..];

        // Full-line comment
        if trimmed.starts_with('#') {
            spans.push(HighlightSpan::new(indent..len, HighlightKind::Comment));
            return spans;
        }

        // Document start / end marker
        if trimmed == "---" || trimmed == "..." {
            spans.push(HighlightSpan::new(indent..len, HighlightKind::Keyword));
            return spans;
        }

        let mut pos = indent;

        // Leading sequence item `- `
        if trimmed.starts_with("- ") || trimmed == "-" {
            spans.push(HighlightSpan::new(pos..pos + 1, HighlightKind::Punctuation));
            pos += 1;
            while pos < len && bytes[pos] == b' ' {
                pos += 1;
            }
        }

        // Split trailing comment outside quotes
        let comment_start = find_unquoted_comment_start(line, pos);
        let code_end = comment_start.unwrap_or(len);

        // Check for mapping `key: value`
        if let Some(colon_idx) = find_mapping_colon(&line[..code_end], pos) {
            let key_slice = &line[pos..colon_idx];
            let key_end = pos + key_slice.trim_end().len();
            if key_end > pos {
                spans.push(HighlightSpan::new(pos..key_end, HighlightKind::Key));
            }
            spans.push(HighlightSpan::new(
                colon_idx..colon_idx + 1,
                HighlightKind::Punctuation,
            ));

            let mut val_start = colon_idx + 1;
            while val_start < code_end && bytes[val_start] == b' ' {
                val_start += 1;
            }
            if val_start < code_end {
                highlight_yaml_value(line, val_start, code_end, &mut spans);
            }
        } else if pos < code_end {
            highlight_yaml_value(line, pos, code_end, &mut spans);
        }

        if let Some(c_start) = comment_start {
            spans.push(HighlightSpan::new(c_start..len, HighlightKind::Comment));
        }

        spans
    }
}

fn find_unquoted_comment_start(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut i = start;

    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b'#' if i == start || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t' => {
                return Some(i);
            }
            _ => {}
        }
        i += 1;
    }

    None
}

fn find_mapping_colon(code: &str, start: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut i = start;

    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b':' if i + 1 == bytes.len() || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t' => {
                return Some(i);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn highlight_yaml_value(line: &str, start: usize, end: usize, spans: &mut Vec<HighlightSpan>) {
    let raw = &line[start..end];
    let trimmed = raw.trim_end();
    let trimmed_end = start + trimmed.len();
    if trimmed.is_empty() {
        return;
    }

    // Block scalar indicator `|`, `|-`, `|+`, `>`, `>-`, `>+`
    if matches!(trimmed, "|" | "|-" | "|+" | ">" | ">-" | ">+") {
        spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::Keyword));
        return;
    }

    // Anchor / alias
    if trimmed.starts_with('&') || trimmed.starts_with('*') {
        spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::Anchor));
        return;
    }

    // Quoted string
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::String));
        return;
    }

    // Flow collection empty brackets / braces
    if trimmed == "{}" || trimmed == "[]" {
        spans.push(HighlightSpan::new(
            start..trimmed_end,
            HighlightKind::Punctuation,
        ));
        return;
    }

    // Null literals
    if matches!(trimmed, "null" | "Null" | "NULL" | "~") {
        spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::Null));
        return;
    }

    // Boolean literals
    if matches!(
        trimmed,
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
    ) {
        spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::Boolean));
        return;
    }

    // Numeric literal (int / float / hex)
    if is_yaml_number(trimmed) {
        spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::Number));
        return;
    }

    // Plain scalar string value
    spans.push(HighlightSpan::new(start..trimmed_end, HighlightKind::String));
}

fn is_yaml_number(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    s.parse::<i64>().is_ok() || s.parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_yaml_highlighter_classifies_keys_values_comments_and_markers() {
        let hl = YamlSyntaxHighlighter;

        assert_eq!(
            hl.highlight_line("---"),
            vec![HighlightSpan::new(0..3, HighlightKind::Keyword)]
        );
        assert_eq!(
            hl.highlight_line("  # a comment"),
            vec![HighlightSpan::new(2..13, HighlightKind::Comment)]
        );

        let kv = hl.highlight_line("  replicas: 3 # desired");
        assert_eq!(
            kv,
            vec![
                HighlightSpan::new(2..10, HighlightKind::Key),
                HighlightSpan::new(10..11, HighlightKind::Punctuation),
                HighlightSpan::new(12..13, HighlightKind::Number),
                HighlightSpan::new(14..23, HighlightKind::Comment),
            ]
        );

        let bool_kv = hl.highlight_line("enabled: true");
        assert_eq!(bool_kv[2].kind, HighlightKind::Boolean);

        let null_kv = hl.highlight_line("nodeName: null");
        assert_eq!(null_kv[2].kind, HighlightKind::Null);

        let quoted = hl.highlight_line("  url: \"https://example.com:8443#frag\"");
        assert_eq!(quoted[0].kind, HighlightKind::Key);
        assert_eq!(quoted[2].kind, HighlightKind::String);
        assert_eq!(quoted.len(), 3);
    }
}
