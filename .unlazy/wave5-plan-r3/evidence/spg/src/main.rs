// Scratch probe: measures sqlparser 0.53.0 behaviour for the Wave 5 plan review (round 3).
// Not part of the repository.
use sqlparser::ast::{Expr, SetExpr, Statement, Value};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::Token;

// Replica of the plan's `parse_single_statement` (Task 5 Step 3), with the dialect bound to a local.
fn parse_single_statement(sql: &str) -> Result<Statement, String> {
    let dialect = PostgreSqlDialect {};
    let mut parser = Parser::new(&dialect)
        .try_with_sql(sql)
        .map_err(|e| e.to_string())?;
    let stmts = parser.parse_statements().map_err(|e| e.to_string())?;
    if parser.peek_token().token != Token::EOF {
        return Err(format!("trailing SQL after statement {}", stmts.len()));
    }
    if stmts.len() != 1 {
        return Err(format!("expected exactly one SQL statement, found {}", stmts.len()));
    }
    Ok(stmts.into_iter().next().unwrap())
}

// Candidate replacement for the hand-written `is_bare_pg_type` scanner:
// charset whitelist, then "the string must be exactly a data type": SELECT CAST(NULL AS <type>).
fn is_bare_pg_type_cast(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err("empty".into());
    }
    if !t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b" _(),[]".contains(&b)) {
        return Err("charset".into());
    }
    let stmt = parse_single_statement(&format!("SELECT CAST(NULL AS {t})")).map_err(|e| format!("parse: {e}"))?;
    let Statement::Query(q) = stmt else { return Err("shape: not a query".into()); };
    if q.with.is_some() || q.limit.is_some() || q.fetch.is_some() { return Err("shape: query clauses".into()); }
    let SetExpr::Select(sel) = q.body.as_ref() else { return Err("shape: body".into()); };
    if !sel.from.is_empty() || sel.selection.is_some() || sel.projection.len() != 1 { return Err("shape: select".into()); }
    let sqlparser::ast::SelectItem::UnnamedExpr(Expr::Cast { expr, data_type, .. }) = &sel.projection[0] else { return Err("shape: projection".into()); };
    if !matches!(*expr.as_ref(), Expr::Value(Value::Null)) { return Err("shape: cast operand".into()); }
    Ok(format!("{data_type:?}"))
}

// Compile-only check with the dialect passed as an inline temporary (expected: E0716).
#[cfg(probe_e0716)]
fn _inline_temporary(sql: &str) -> Result<(), String> {
    let mut parser = Parser::new(&PostgreSqlDialect {}).try_with_sql(sql).map_err(|e| e.to_string())?;
    let _ = parser.parse_statements().map_err(|e| e.to_string())?;
    Ok(())
}

// The plan's current scanner (Task 5 Step 3 text), for comparison.
fn is_bare_pg_type_scanner(s: &str) -> bool {
    let mut t = s.trim().to_string();
    if let Some(stripped) = t.strip_suffix("[]") { t = stripped.to_string(); }
    let ident = |w: &str| -> bool {
        let b = w.as_bytes();
        !b.is_empty() && (b[0] == b'_' || b[0].is_ascii_lowercase()) && b[1..].iter().all(|c| *c == b'_' || c.is_ascii_lowercase() || c.is_ascii_digit())
    };
    let group = |w: &str| -> bool {
        let Some(inner) = w.strip_prefix('(').and_then(|x| x.strip_suffix(')')) else { return false };
        let parts: Vec<&str> = inner.split(',').map(|p| p.trim_start_matches(' ')).collect();
        matches!(parts.as_slice(), [a] if !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()))
            || matches!(parts.as_slice(), [a, m] if !a.is_empty() && !m.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && m.bytes().all(|c| c.is_ascii_digit()))
    };
    let parts: Vec<&str> = t.split_ascii_whitespace().collect();
    if parts.is_empty() { return false; }
    let mut i = 0;
    while i < parts.len() {
        if group(parts[i]) && (i > 0 && group(parts[i - 1])) { return false; }
        if ident(parts[i]) { i += 1; continue; }
        if group(parts[i]) { i += 1; continue; }
        return false;
    }
    true
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match mode.as_str() {
        "gate" => {
            for (label, sql) in [
                ("lint_sql multi", "SELECT 1; SELECT 2"),
                ("breakout-1", "SELECT true; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --"),
                ("breakout-END", "SELECT true\nEND;\nALTER TABLE t DISABLE ROW LEVEL SECURITY"),
                ("breakout-paren", "SELECT true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --"),
                ("HOSTILE_SQL_BODY", "SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1"),
                ("dollar-no-opener", "SELECT VALUE ~ '^[0-9a-f]{64}$'"),
                ("trailing semicolon", "SELECT 1;"),
                ("plain", "SELECT 1"),
                ("INSERT", "INSERT INTO t VALUES (1)"),
                ("dml-cte", "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d"),
                ("dml-cte-insert", "WITH d AS (INSERT INTO t VALUES (1) RETURNING *) SELECT * FROM d"),
                ("dml-cte-update", "WITH d AS (UPDATE t SET a = 1 RETURNING *) SELECT * FROM d"),
                ("dml-cte-nested", "SELECT * FROM (WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d) x"),
                ("dml-in-subquery", "SELECT (SELECT 1 FROM (DELETE FROM t RETURNING *) y)"),
                ("dml-values", "SELECT * FROM (VALUES (1)) v"),
                ("select-into", "SELECT 1 INTO new_table"),
                ("select-func-call", "SELECT pg_sleep(10)"),
                ("select-lock", "SELECT 1 FROM t FOR UPDATE"),
                ("two-projections", "SELECT 1, 2"),
                ("select-copy", "COPY (SELECT 1) TO '/tmp/x'"),
            ] {
                match parse_single_statement(sql) {
                    Ok(stmt) => println!("{label:<22} Ok({})", stmt_name(&stmt)),
                    Err(e) => println!("{label:<22} Err({e})"),
                }
            }
        }
        "types" => {
            let cases: &[&str] = &[
                "text", "uuid", "numeric(12,2)", "character varying (160)", "timestamp with time zone", "text[]", "tstzrange",
                "bigint", "integer", "boolean", "jsonb", "json", "double precision", "varchar(255)", "smallint", "real", "date", "text []", "numeric (12, 2)",
                "integer[]", "timestamp(3) without time zone", "time with time zone", "bit varying", "interval",
                "text default now", "text unique", "text not null", "text primary key", "text references t(c)", "text check (pg_sleep(10))",
                "text collate \"C\"", "text; drop table x", "text[] default 'x'", "\"text\"", "text/*c*/", "text --x", "text generated always as identity",
                "text constraint c check (true)", "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --",
                "pg_catalog.text", "foo.bar", "foo('a\\'); drop table y; --')", "text[] array", "text[]]", "numeric(12,2)[]", "TEXT", "char", "\"char\"",
                "text[] collate \"C\"", "text array", "text [] []", "tstzrange null", "text null", "text default", "foo(bar baz)", "text foo",
            ];
            println!("{:<92} {:<10} {:<9} {}", "pg_type", "scanner", "cast", "cast reason");
            for c in cases {
                let sc = if is_bare_pg_type_scanner(c) { "accept" } else { "reject" };
                match is_bare_pg_type_cast(c) { Ok(dt) => println!("{c:<92} {sc:<10} {:<9} {dt}", "accept"), Err(e) => println!("{c:<92} {sc:<10} {:<9} {e}", "reject") }
            }
        }
        _ => println!("usage: spg gate|types"),
    }
}
fn stmt_name(s: &Statement) -> &'static str {
    match s { Statement::Query(_) => "Query", Statement::Insert { .. } => "Insert", Statement::Delete { .. } => "Delete", Statement::Update { .. } => "Update", Statement::CreateFunction { .. } => "CreateFunction", Statement::AlterTable { .. } => "AlterTable", _ => "other" }
}
