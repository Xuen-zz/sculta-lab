//! Script linter for game-asset recipes. Runs on the user's original source
//! before the prelude is prepended, so reported lines match that script.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LintWarning {
    pub code: String,
    pub line: u32,
    pub suggestion: String,
}

pub fn lint_script(source: &str) -> Vec<LintWarning> {
    lint_script_with_options(source, false)
}

/// When `game_ready` is true, the engine fills missing UVs, so `missing_uv_pipeline` is omitted.
pub fn lint_script_with_options(source: &str, game_ready: bool) -> Vec<LintWarning> {
    let mut warnings = Vec::new();
    let mut saw_uv = false;
    let mut last_code_line = 1u32;

    for (idx, raw) in source.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let code = strip_comment(raw);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        last_code_line = line_no;

        if contains_call(trimmed, "flat") {
            warnings.push(LintWarning {
                code: "excessive_flat_shading".into(),
                line: line_no,
                suggestion: "Replace flat() with part | smooth(35, weighted=true) so hard-surface edges stay sharp and faces shade smoothly.".into(),
            });
        }

        if has_negative_scale(trimmed) {
            warnings.push(LintWarning {
                code: "negative_scale_mirror".into(),
                line: line_no,
                suggestion: "Use mirror(x), mirror(y), or mirror(z) instead of a negative scale. Negative scale flips winding and is easy to miss in a later boolean.".into(),
            });
        }

        if contains_call(trimmed, "unwrap")
            || contains_call(trimmed, "uv")
            || contains_call(trimmed, "box_uv")
        {
            saw_uv = true;
        }

        if contains_call(trimmed, "loft") {
            warnings.push(LintWarning {
                code: "manual_loft_chamfer".into(),
                line: line_no,
                suggestion: "Keep loft for genuine multi-section forms. Cut edge chamfers with bevel(..., segs=) or inset, not extra loft rings.".into(),
            });
        }
    }

    if !saw_uv && !game_ready {
        warnings.push(LintWarning {
            code: "missing_uv_pipeline".into(),
            line: last_code_line,
            suggestion: "Call unwrap(), uv(), or box_uv() before export. The pinned engine does not write TEXCOORD_0 unless the mesh already has UVs.".into(),
        });
    }

    warnings
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut quote = '\0';
    for (i, c) in line.char_indices() {
        if in_str {
            if c == quote {
                in_str = false;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_str = true;
            quote = c;
            continue;
        }
        if c == '#' {
            return &line[..i];
        }
    }
    line
}

fn contains_call(line: &str, name: &str) -> bool {
    let bytes = line.as_bytes();
    let needle = name.as_bytes();
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if bytes[i..].starts_with(needle) {
            let before_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let after = i + needle.len();
            let mut j = after;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if before_ok && j < bytes.len() && bytes[j] == b'(' {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn has_negative_scale(line: &str) -> bool {
    let mut search = line;
    while let Some(idx) = find_call(search, "scale") {
        let after_name = &search[idx + "scale".len()..];
        let Some(open) = after_name.find('(') else {
            break;
        };
        let args = &after_name[open + 1..];
        if scale_args_have_negative(args) {
            return true;
        }
        search = &after_name[open + 1..];
    }
    false
}

fn find_call(line: &str, name: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let needle = name.as_bytes();
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if bytes[i..].starts_with(needle) {
            let before_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let after = i + needle.len();
            let mut j = after;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if before_ok && j < bytes.len() && bytes[j] == b'(' {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn scale_args_have_negative(args: &str) -> bool {
    let mut chars = args.chars().peekable();
    let mut depth = 1i32;
    let mut prev_non_space: Option<char> = Some('(');
    while let Some(c) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            '-' if depth >= 1 => {
                let next_is_digit = chars
                    .peek()
                    .map(|n| n.is_ascii_digit() || *n == '.')
                    .unwrap_or(false);
                let unary = matches!(
                    prev_non_space,
                    Some('(' | ',' | '=' | '+' | '*' | '/' | ':') | None
                );
                if next_is_digit && unary {
                    return true;
                }
            }
            _ => {}
        }
        if !c.is_whitespace() {
            prev_non_space = Some(c);
        }
    }
    false
}

pub fn format_warning(warning: &LintWarning) -> String {
    format!(
        "{} line {}: {}",
        warning.code, warning.line, warning.suggestion
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_flat_negative_scale_missing_uv_and_loft() {
        let src = "\
units(\"mm\")
flat()
body = box(10, 8, 4) | scale(-1, 1, 1)
cap = loft([(0, [(-2,-2),(2,-2),(2,2),(-2,2)]), (1, [(-1,-1),(1,-1),(1,1),(-1,1)])])
";
        let warnings = lint_script(src);
        let codes: Vec<&str> = warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(codes.contains(&"excessive_flat_shading"));
        assert!(codes.contains(&"negative_scale_mirror"));
        assert!(codes.contains(&"missing_uv_pipeline"));
        assert!(codes.contains(&"manual_loft_chamfer"));
        assert_eq!(
            warnings
                .iter()
                .find(|w| w.code == "excessive_flat_shading")
                .map(|w| w.line),
            Some(2)
        );
        assert_eq!(
            warnings
                .iter()
                .find(|w| w.code == "negative_scale_mirror")
                .map(|w| w.line),
            Some(3)
        );
        assert_eq!(
            warnings
                .iter()
                .find(|w| w.code == "manual_loft_chamfer")
                .map(|w| w.line),
            Some(4)
        );
    }

    #[test]
    fn ignores_comments_and_accepts_uv() {
        let src = "\
# flat()
part = box(4, 4, 4) | smooth(35, weighted=true) | unwrap()
";
        let warnings = lint_script(src);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn named_scale_negative_is_flagged() {
        let src = "body = box(2, 2, 2) | scale(sx=-1, sy=1, sz=1) | box_uv()\n";
        let warnings = lint_script(src);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "negative_scale_mirror");
    }
}
