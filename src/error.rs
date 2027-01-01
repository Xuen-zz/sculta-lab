use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct BuildError {
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub reason: String,
}

pub fn parse_engine_error(text: &str) -> BuildError {
    let trimmed = text.trim();
    let stripped = trimmed
        .strip_prefix("ERR:")
        .or_else(|| trimmed.strip_prefix("error:"))
        .unwrap_or(trimmed)
        .trim();

    if let Some(err) = parse_line_column(stripped) {
        return err;
    }
    BuildError {
        line: None,
        column: None,
        reason: stripped.to_string(),
    }
}

fn parse_line_column(text: &str) -> Option<BuildError> {
    // Engine 0.6.0 reports `line N: reason`. Column is used only when the text
    // actually contains a column. Do not invent locations.
    let lower = text.to_ascii_lowercase();
    let line = extract_prefixed_number(&lower, "line ")?;
    let column = extract_prefixed_number(&lower, "column ")
        .or_else(|| extract_prefixed_number(&lower, "col "));
    let reason = text
        .split_once(':')
        .map(|(_, rest)| rest.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| text.to_string());
    Some(BuildError {
        line: Some(line),
        column,
        reason,
    })
}

fn extract_prefixed_number(lower: &str, prefix: &str) -> Option<u32> {
    let idx = lower.find(prefix)?;
    let rest = &lower[idx + prefix.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

pub fn collect_engine_errors(
    stdout: &str,
    stderr: &str,
    json: Option<&serde_json::Value>,
) -> Vec<BuildError> {
    let mut errors = Vec::new();
    if let Some(value) = json {
        if let Some(err) = value.get("error").and_then(|v| v.as_str()) {
            errors.push(parse_engine_error(err));
        }
        if let Some(arr) = value.get("errors").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    errors.push(parse_engine_error(s));
                } else if let Some(reason) = item.get("reason").and_then(|v| v.as_str()) {
                    errors.push(BuildError {
                        line: item.get("line").and_then(|v| v.as_u64()).map(|n| n as u32),
                        column: item
                            .get("column")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u32),
                        reason: reason.to_string(),
                    });
                }
            }
        }
    }
    for blob in [stderr, stdout] {
        for line in blob.lines() {
            let t = line.trim();
            if t.starts_with("ERR:")
                || t.to_ascii_lowercase().starts_with("line ")
                || t.contains("SCULTA_BOOLEAN")
            {
                let parsed = parse_engine_error(t);
                if !errors
                    .iter()
                    .any(|e| e.reason == parsed.reason && e.line == parsed.line)
                {
                    errors.push(parsed);
                }
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_engine_line_without_inventing_column() {
        let err = parse_engine_error("ERR: line 4: box(): expected number");
        assert_eq!(err.line, Some(4));
        assert_eq!(err.column, None);
        assert!(err.reason.contains("box()"));
    }

    #[test]
    fn keeps_column_when_engine_provides_it() {
        let err = parse_engine_error("line 2, column 7: unexpected character");
        assert_eq!(err.line, Some(2));
        assert_eq!(err.column, Some(7));
    }

    #[test]
    fn leaves_location_empty_when_engine_omits_it() {
        let err = parse_engine_error("cannot read missing.sculta");
        assert_eq!(err.line, None);
        assert_eq!(err.column, None);
    }
}
