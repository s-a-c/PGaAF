use crate::ir::FORMA_IR_VERSION;
use serde_json::{Value, json};

pub(crate) fn validate_ident_msg(ident: &str, field: &str) -> Result<(), String> {
    let valid = !ident.is_empty()
        && ident.len() <= 63
        && ident
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && ident
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !valid {
        return Err(format!(
            "invalid SQL identifier `{ident}` for {field}; use lowercase ASCII snake_case (1..=63 bytes)"
        ));
    }
    Ok(())
}

pub(crate) fn is_bare_pg_type(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    if !trimmed.bytes().all(|b| {
        b.is_ascii_lowercase()
            || b.is_ascii_digit()
            || matches!(b, b'_' | b' ' | b',' | b'(' | b')' | b'[' | b']')
    }) {
        return false;
    }
    let Ok(sqlparser::ast::Statement::Query(q)) =
        crate::linter::parse_single_statement(&format!("SELECT CAST(NULL AS {trimmed})"))
    else {
        return false;
    };
    if q.with.is_some()
        || q.limit.is_some()
        || q.offset.is_some()
        || q.fetch.is_some()
        || q.order_by.is_some()
        || !q.locks.is_empty()
    {
        return false;
    }
    let sqlparser::ast::SetExpr::Select(sel) = q.body.as_ref() else {
        return false;
    };
    if sel.into.is_some()
        || !sel.from.is_empty()
        || sel.selection.is_some()
        || sel.having.is_some()
        || sel.distinct.is_some()
        || !sel.named_window.is_empty()
        || sel.projection.len() != 1
    {
        return false;
    }
    matches!(
        &sel.projection[0],
        sqlparser::ast::SelectItem::UnnamedExpr(sqlparser::ast::Expr::Cast { expr, .. })
            if matches!(expr.as_ref(), sqlparser::ast::Expr::Value(sqlparser::ast::Value::Null))
    )
}

pub(crate) fn validate_ascii_pattern_msg(pat: &str, field: &str) -> Result<(), String> {
    let bytes = pat.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'^' || bytes[bytes.len() - 1] != b'$' {
        return Err(format!(
            "invalid {field} `{pat}`: must be anchored with `^...$`"
        ));
    }
    if !bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') || bytes.contains(&b'\'') {
        return Err(format!(
            "invalid {field} `{pat}`: must contain printable ASCII only without single quotes"
        ));
    }
    scan_ascii_pattern_tokens(bytes, pat, field)
}

fn scan_ascii_pattern_tokens(bytes: &[u8], pat: &str, field: &str) -> Result<(), String> {
    let mut i = 1usize;
    let end = bytes.len() - 1;
    let mut in_class = false;
    let mut paren_depth: usize = 0;

    while i < end {
        let b = bytes[i];
        if in_class {
            if b == b'\\' {
                validate_pattern_escape(bytes, i, pat, field)?;
                i += 2;
                continue;
            }
            if b == b'[' && i + 1 < end && bytes[i + 1] == b':' {
                return Err(format!(
                    "invalid {field} `{pat}`: POSIX bracket class `[:...:]` is forbidden"
                ));
            }
            if b == b']' {
                in_class = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\\' => {
                validate_pattern_escape(bytes, i, pat, field)?;
                i += 2;
            }
            b'.' => {
                return Err(format!(
                    "invalid {field} `{pat}`: unescaped `.` is forbidden; use explicit ASCII class"
                ));
            }
            b'[' => {
                if i + 1 < end && bytes[i + 1] == b'^' {
                    return Err(format!(
                        "invalid {field} `{pat}`: negated character class `[^...]` is forbidden"
                    ));
                }
                in_class = true;
                i += 1;
            }
            b'(' => {
                if i + 1 < end && bytes[i + 1] == b'?' {
                    return Err(format!(
                        "invalid {field} `{pat}`: `(?...)` group/lookaround syntax is forbidden"
                    ));
                }
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                if paren_depth == 0 {
                    return Err(format!("invalid {field} `{pat}`: unbalanced `)`"));
                }
                paren_depth -= 1;
                i += 1;
            }
            b'{' => {
                i = consume_quantifier_braces(bytes, i, end, pat, field)?;
            }
            _ => {
                i += 1;
            }
        }
    }
    if in_class || paren_depth != 0 {
        return Err(format!(
            "invalid {field} `{pat}`: unbalanced `[...]` or `(...)`"
        ));
    }
    regex::Regex::new(pat)
        .map_err(|e| format!("invalid {field} `{pat}`: invalid regex syntax: {e}"))?;
    Ok(())
}

fn validate_pattern_escape(bytes: &[u8], idx: usize, pat: &str, field: &str) -> Result<(), String> {
    let Some(&next) = bytes.get(idx + 1) else {
        return Err(format!("invalid {field} `{pat}`: trailing backslash"));
    };
    if matches!(
        next,
        b'A' | b'z' | b'Z' | b'w' | b'W' | b'd' | b'D' | b's' | b'S' | b'b' | b'B' | b'1'..=b'9'
    ) {
        return Err(format!(
            "invalid {field} `{pat}`: escape `\\{}` is forbidden for PG/Rust regex parity",
            next as char
        ));
    }
    Ok(())
}

fn consume_quantifier_braces(
    bytes: &[u8],
    start: usize,
    end: usize,
    pat: &str,
    field: &str,
) -> Result<usize, String> {
    let mut j = start + 1;
    while j < end && bytes[j] != b'}' {
        if !bytes[j].is_ascii_digit() && bytes[j] != b',' {
            return Err(format!(
                "invalid {field} `{pat}`: invalid quantifier brace contents"
            ));
        }
        j += 1;
    }
    if j >= end || bytes[j] != b'}' || j == start + 1 {
        return Err(format!(
            "invalid {field} `{pat}`: unbalanced or empty quantifier `{{...}}`"
        ));
    }
    let inner = &pat[start + 1..j];
    let parts: Vec<&str> = inner.split(',').collect();
    if parts.len() > 2 {
        return Err(format!(
            "invalid {field} `{pat}`: quantifier `{{{inner}}}` has too many commas"
        ));
    }
    let min_val: u32 = parts[0].parse().map_err(|_| {
        format!("invalid {field} `{pat}`: quantifier `{{{inner}}}` requires a numeric lower bound")
    })?;
    if parts.len() == 2 && !parts[1].is_empty() {
        let max_val: u32 = parts[1].parse().map_err(|_| {
            format!("invalid {field} `{pat}`: quantifier `{{{inner}}}` has invalid upper bound")
        })?;
        if max_val < min_val {
            return Err(format!(
                "invalid {field} `{pat}`: quantifier `{{{inner}}}` has upper bound < lower bound"
            ));
        }
    }
    Ok(j + 1)
}

/// Exports Draft 2020-12 JSON Schema for `forma.toml` and `models/*.toml` editor completions (`0508` §4.1).
pub fn forma_ir_json_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("https://pgaaf.local/schemas/forma-ir-{FORMA_IR_VERSION}.schema.json"),
        "title": format!("PGaAF FormaIR TOML Schema (v{FORMA_IR_VERSION})"),
        "type": "object",
        "properties": {
            "package": {
                "type": "object",
                "required": ["name", "schema", "forma_ir_version", "rust_crate"],
                "properties": {
                    "name": { "type": "string", "pattern": "^[a-z_][a-z0-9_]*$" },
                    "schema": { "type": "string", "pattern": "^[a-z_][a-z0-9_]*$" },
                    "forma_ir_version": { "type": "string" },
                    "rust_crate": { "type": "string" }
                }
            },
            "domains": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "base": { "enum": ["text", "smallint", "integer", "bigint"] },
                        "trim": { "type": "boolean" },
                        "min_len": { "type": "integer", "minimum": 0 },
                        "max_len": { "type": "integer", "minimum": 0 },
                        "ascii_pattern": { "type": "string" },
                        "int_range": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2 },
                        "pg_type": { "type": "string" },
                        "check": { "type": "string" }
                    }
                }
            },
            "enums": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "required": ["labels"],
                    "properties": {
                        "labels": { "type": "array", "minItems": 1, "items": { "type": "string" } }
                    }
                }
            },
            "entities": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "aggregate_head": { "type": "boolean" },
                        "read_only_projection": { "type": "boolean" },
                        "temporal_key": {
                            "type": "object",
                            "required": ["key_columns", "range_column"],
                            "properties": {
                                "key_columns": { "type": "array", "items": { "type": "string" } },
                                "range_column": { "type": "string" }
                            }
                        },
                        "temporal_foreign_keys": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": [
                                    "columns",
                                    "range_column",
                                    "references_entity",
                                    "references_columns",
                                    "references_range_column"
                                ],
                                "properties": {
                                    "columns": { "type": "array", "items": { "type": "string" } },
                                    "range_column": { "type": "string" },
                                    "references_entity": { "type": "string" },
                                    "references_columns": { "type": "array", "items": { "type": "string" } },
                                    "references_range_column": { "type": "string" },
                                    "on_delete": { "type": "string" },
                                    "on_update": { "type": "string" }
                                }
                            }
                        },
                        "foreign_keys": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["columns", "references_entity", "references_columns"],
                                "properties": {
                                    "columns": { "type": "array", "items": { "type": "string" } },
                                    "references_entity": { "type": "string" },
                                    "references_columns": { "type": "array", "items": { "type": "string" } },
                                    "on_delete": { "enum": ["NO ACTION", "RESTRICT"] },
                                    "on_update": { "enum": ["NO ACTION", "RESTRICT"] }
                                }
                            }
                        },
                        "unique_constraints": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["columns"],
                                "properties": {
                                    "columns": { "type": "array", "items": { "type": "string" } },
                                    "name": { "type": "string" }
                                }
                            }
                        },
                        "check_constraints": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["name", "expr"],
                                "properties": {
                                    "name": { "type": "string" },
                                    "expr": { "type": "string" }
                                }
                            }
                        },
                        "indexes": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["name", "expressions"],
                                "properties": {
                                    "name": { "type": "string" },
                                    "method": { "enum": ["btree", "gin", "gist", "hash"] },
                                    "expressions": { "type": "array", "items": { "type": "string" } }
                                }
                            }
                        },
                        "columns": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["name"],
                                "properties": {
                                    "name": { "type": "string" },
                                    "type": { "type": "string" },
                                    "domain": { "type": "string" },
                                    "enum": { "type": "string" },
                                    "default": { "type": "string" },
                                    "check": { "type": "string" },
                                    "nullable": { "type": "boolean", "const": false }
                                }
                            }
                        },
                        "sidecars": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["attribute", "pg_type", "default"],
                                "properties": {
                                    "attribute": { "type": "string" },
                                    "pg_type": { "type": "string" },
                                    "default": { "type": "string" },
                                    "check": { "type": "string" },
                                    "convergence": { "enum": ["shadow_swap", "vertical_extension"] },
                                    "live_in_base": { "type": "boolean" }
                                }
                            }
                        }
                    }
                }
            },
            "queries": { "type": "object" },
            "commands": { "type": "object" },
            "events": { "type": "object" },
            "policies": { "type": "object" },
            "views": { "type": "object" },
            "projection_writers": { "type": "object" }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_ident_enforces_pg_63_byte_limit() {
        let max_ok = "a".repeat(63);
        let too_long = "a".repeat(64);
        assert!(validate_ident_msg(&max_ok, "entity").is_ok());
        assert!(validate_ident_msg(&too_long, "entity").is_err());
    }

    #[test]
    fn is_bare_pg_type_accepts_bare_types_only() {
        let valid = [
            "text",
            "uuid",
            "smallint",
            "numeric(12,2)",
            "character varying (160)",
            "timestamp with time zone",
            "text[]",
            "tstzrange",
        ];
        for ty in valid {
            assert!(is_bare_pg_type(ty), "expected valid bare pg_type: `{ty}`");
        }

        let invalid = [
            "text default now",
            "text unique",
            "text generated always as identity",
            "tstzrange null",
            "text[] default 'x'",
            "\"text\"",
            "pg_catalog.text",
            "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --",
        ];
        for ty in invalid {
            assert!(!is_bare_pg_type(ty), "expected invalid pg_type: `{ty}`");
        }
    }

    #[test]
    fn ascii_pattern_validator_enforces_pg_rust_parity_subset() {
        let valid = [
            "^[a-z][a-z0-9_-]{1,63}$",
            "^(alpha|beta|gamma)$",
            "^[0-9a-f]{64}$",
            "^[A-Za-z0-9]+(\\.[A-Za-z0-9]+)*$",
        ];
        for pat in valid {
            validate_ascii_pattern_msg(pat, "test")
                .unwrap_or_else(|e| panic!("expected valid pattern `{pat}`, got {e}"));
        }

        let invalid = [
            "[a-z]+",
            "^.*$",
            "^[^a-z]+$",
            "^[[:alpha:]]+$",
            "^(?:abc)$",
            "^\\w+$",
            "^\\d+$",
            "^\\Aabc\\z$",
            "^(a)\\1$",
            "^[a-z+$",
        ];
        for pat in invalid {
            assert!(
                validate_ascii_pattern_msg(pat, "test").is_err(),
                "expected invalid pattern `{pat}` to be rejected"
            );
        }
    }
}


#[cfg(test)]
mod quantifier_tests {
    use super::validate_ascii_pattern_msg;

    #[test]
    fn ascii_pattern_rejects_malformed_quantifiers_and_accepts_valid_ones() {
        for bad in [
            "^a{1,2,3}$",
            "^a{,2}$",
            "^a{5,2}$",
            "^a{}$",
            "^a{1,,2}$",
            "^[z-a]$",
            "^(*a)$",
            "^[]$",
        ] {
            assert!(
                validate_ascii_pattern_msg(bad, "ascii_pattern").is_err(),
                "expected malformed quantifier `{bad}` to be rejected"
            );
        }
        for good in ["^a{2}$", "^a{2,}$", "^a{2,5}$", "^[a-z]{1,64}$"] {
            assert!(
                validate_ascii_pattern_msg(good, "ascii_pattern").is_ok(),
                "expected valid quantifier `{good}` to pass"
            );
        }
    }
}
