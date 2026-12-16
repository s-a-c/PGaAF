use sqlparser::ast::{
    ColumnOption, Expr, GroupByExpr, JoinOperator, Query, Select, SelectItem, SetExpr, Statement,
    TableFactor, TableWithJoins,
};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::Token;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LintViolationKind {
    NotInForbidden,
    OuterJoinForbidden,
    CaseWithoutElse,
    DynamicExecuteForbidden,
    RevertedBeta4Construct,
    NullableColumnForbidden,
    ParseError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintViolation {
    pub kind: LintViolationKind,
    pub context: String,
    pub detail: String,
}

impl fmt::Display for LintViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{:?}] ({}) {}", self.kind, self.context, self.detail)
    }
}

const REVERTED_BETA4_PATTERNS: &[(&str, &str)] = &[
    ("graph_table", "SQL/PGQ GRAPH_TABLE was reverted in PG 19 Beta 4"),
    (
        "create property graph",
        "SQL/PGQ CREATE PROPERTY GRAPH was reverted in PG 19 Beta 4",
    ),
    (
        "for portion of",
        "FOR PORTION OF temporal DML was reverted in PG 19 Beta 4",
    ),
    (
        "merge partitions",
        "ALTER TABLE ... MERGE PARTITIONS was reverted in PG 19 Beta 4",
    ),
    (
        "split partition",
        "ALTER TABLE ... SPLIT PARTITION was reverted in PG 19 Beta 4",
    ),
    (
        "pg_get_table_ddl",
        "pg_get_*_ddl() was reverted in PG 19 Beta 4",
    ),
    (
        "pg_get_index_ddl",
        "pg_get_*_ddl() was reverted in PG 19 Beta 4",
    ),
    (
        "pg_enable_data_checksums",
        "Online data checksum toggling was reverted in PG 19 Beta 4",
    ),
    (
        "pg_disable_data_checksums",
        "Online data checksum toggling was reverted in PG 19 Beta 4",
    ),
];

/// Parses SQL and requires that the entire input forms exactly one SQL statement.
pub(crate) fn parse_single_statement(sql: &str) -> Result<Statement, String> {
    let dialect = PostgreSqlDialect {};
    let mut parser = Parser::new(&dialect)
        .try_with_sql(sql)
        .map_err(|e| e.to_string())?;
    let mut stmts = parser.parse_statements().map_err(|e| e.to_string())?;
    if parser.peek_token().token != Token::EOF {
        return Err(format!("trailing SQL after statement {}", stmts.len()));
    }
    if stmts.len() != 1 {
        return Err(format!(
            "expected exactly one SQL statement, found {}",
            stmts.len()
        ));
    }
    Ok(stmts.remove(0))
}

fn has_dollar_quote_opener(sql: &str) -> bool {
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'$' {
                return true;
            }
            if j < bytes.len()
                && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_' || !bytes[j].is_ascii())
            {
                j += 1;
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric()
                        || bytes[j] == b'_'
                        || !bytes[j].is_ascii())
                {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'$' {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Runs `lint_sql` and additionally enforces that `sql` has no dollar-quote opener and parses as
/// exactly one fully-consumed SQL statement.
pub(crate) fn lint_single_statement(context: &str, sql: &str) -> Vec<LintViolation> {
    let mut violations = lint_sql(context, sql);
    let gate_detail = if has_dollar_quote_opener(sql) {
        Some("must be exactly one SQL statement: dollar-quote opener is forbidden".to_string())
    } else {
        match parse_single_statement(sql) {
            Ok(_) => None,
            Err(reason) => Some(format!("must be exactly one SQL statement: {reason}")),
        }
    };
    if let Some(detail) = gate_detail {
        violations.retain(|v| v.kind != LintViolationKind::ParseError);
        violations.push(LintViolation {
            kind: LintViolationKind::ParseError,
            context: context.to_string(),
            detail,
        });
    }
    violations
}

fn is_single_select_expr(stmt: &Statement) -> bool {
    let Statement::Query(q) = stmt else {
        return false;
    };
    if q.with.is_some()
        || q.order_by.is_some()
        || q.limit.is_some()
        || q.offset.is_some()
        || q.fetch.is_some()
        || !q.locks.is_empty()
    {
        return false;
    }
    let SetExpr::Select(sel) = q.body.as_ref() else {
        return false;
    };
    if sel.distinct.is_some()
        || sel.into.is_some()
        || sel.selection.is_some()
        || sel.having.is_some()
        || !sel.from.is_empty()
        || !sel.named_window.is_empty()
    {
        return false;
    }
    if !matches!(&sel.group_by, GroupByExpr::Expressions(v, _) if v.is_empty()) {
        return false;
    }
    sel.projection.len() == 1 && matches!(sel.projection[0], SelectItem::UnnamedExpr(_))
}

/// Lints a standalone SQL `CHECK` expression by wrapping it in `SELECT <expr>` and parsing the AST.
pub fn lint_check_expr(context: &str, expr_sql: &str) -> Vec<LintViolation> {
    if expr_sql.trim_end().ends_with(';') {
        return vec![LintViolation {
            kind: LintViolationKind::ParseError,
            context: context.to_string(),
            detail: "must be a single SQL expression".to_string(),
        }];
    }
    let wrapped = format!("SELECT {expr_sql}");
    let mut violations = lint_single_statement(context, &wrapped);
    if !violations
        .iter()
        .any(|v| v.kind == LintViolationKind::ParseError)
        && let Ok(stmt) = parse_single_statement(&wrapped)
        && !is_single_select_expr(&stmt)
    {
        violations.push(LintViolation {
            kind: LintViolationKind::ParseError,
            context: context.to_string(),
            detail: "must be a single SQL expression".to_string(),
        });
    }
    violations
}

/// Pure-Rust AST SQL 3VL + dynamic `EXECUTE` + reverted PG 19 Beta 4 linter (`0508` §6.3).
pub fn lint_sql(context: &str, sql: &str) -> Vec<LintViolation> {
    let mut violations = Vec::new();
    let lower = normalize_whitespace_lower(sql);

    for (needle, reason) in REVERTED_BETA4_PATTERNS {
        if lower.contains(needle) {
            violations.push(LintViolation {
                kind: LintViolationKind::RevertedBeta4Construct,
                context: context.to_string(),
                detail: (*reason).to_string(),
            });
        }
    }

    if contains_plpgsql_dynamic_execute(&lower) {
        violations.push(LintViolation {
            kind: LintViolationKind::DynamicExecuteForbidden,
            context: context.to_string(),
            detail: "Dynamic EXECUTE is forbidden in Forma domain SQL".to_string(),
        });
    }

    let dialect = PostgreSqlDialect {};
    match Parser::parse_sql(&dialect, sql) {
        Ok(stmts) => {
            for stmt in &stmts {
                walk_statement(context, stmt, &mut violations);
            }
        }
        Err(err) => {
            // If a reverted Beta 4 or dynamic EXECUTE pattern already matched, keep that specific violation.
            if violations.is_empty() {
                violations.push(LintViolation {
                    kind: LintViolationKind::ParseError,
                    context: context.to_string(),
                    detail: format!("sqlparser failed to parse SQL: {err}"),
                });
            }
        }
    }

    violations
}

fn normalize_whitespace_lower(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut prev_space = false;
    for ch in sql.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        }
    }
    out
}

fn contains_plpgsql_dynamic_execute(normalized_lower: &str) -> bool {
    let tokens: Vec<&str> = normalized_lower.split(' ').collect();
    for (i, tok) in tokens.iter().enumerate() {
        if *tok == "execute" {
            let next = tokens.get(i + 1).copied().unwrap_or("");
            // Allow `EXECUTE FUNCTION` / `EXECUTE PROCEDURE` inside CREATE TRIGGER DDL.
            if next != "function" && next != "procedure" {
                return true;
            }
        }
    }
    false
}

fn walk_statement(ctx: &str, stmt: &Statement, out: &mut Vec<LintViolation>) {
    match stmt {
        Statement::Query(q) => walk_query(ctx, q, out),
        Statement::Execute { .. } => out.push(LintViolation {
            kind: LintViolationKind::DynamicExecuteForbidden,
            context: ctx.to_string(),
            detail: "EXECUTE statement is forbidden in Forma SQL".to_string(),
        }),
        Statement::Insert(ins) => {
            if let Some(src) = &ins.source {
                walk_query(ctx, src, out);
            }
        }
        Statement::Update {
            table,
            assignments,
            from,
            selection,
            ..
        } => {
            walk_table_with_joins(ctx, table, out);
            for a in assignments {
                walk_expr(ctx, &a.value, out);
            }
            if let Some(from_table) = from {
                walk_table_with_joins(ctx, from_table, out);
            }
            if let Some(sel) = selection {
                walk_expr(ctx, sel, out);
            }
        }
        Statement::Delete(del) => {
            if let Some(sel) = &del.selection {
                walk_expr(ctx, sel, out);
            }
        }
        Statement::CreateTable(ct) => {
            for col in &ct.columns {
                for opt in &col.options {
                    if matches!(opt.option, ColumnOption::Null) {
                        out.push(LintViolation {
                            kind: LintViolationKind::NullableColumnForbidden,
                            context: ctx.to_string(),
                            detail: format!("Column `{}` explicitly allows NULL", col.name),
                        });
                    }
                    if let ColumnOption::Check(expr) = &opt.option {
                        walk_expr(ctx, expr, out);
                    }
                }
            }
        }
        Statement::CreateView { query, .. } => walk_query(ctx, query, out),
        _ => {}
    }
}

fn walk_query(ctx: &str, q: &Query, out: &mut Vec<LintViolation>) {
    if let Some(with) = &q.with {
        for cte in &with.cte_tables {
            walk_query(ctx, &cte.query, out);
        }
    }
    walk_set_expr(ctx, &q.body, out);
}

fn walk_set_expr(ctx: &str, body: &SetExpr, out: &mut Vec<LintViolation>) {
    match body {
        SetExpr::Select(sel) => walk_select(ctx, sel, out),
        SetExpr::Query(q) => walk_query(ctx, q, out),
        SetExpr::SetOperation { left, right, .. } => {
            walk_set_expr(ctx, left, out);
            walk_set_expr(ctx, right, out);
        }
        _ => {}
    }
}

fn walk_select(ctx: &str, sel: &Select, out: &mut Vec<LintViolation>) {
    for item in &sel.projection {
        match item {
            sqlparser::ast::SelectItem::UnnamedExpr(e)
            | sqlparser::ast::SelectItem::ExprWithAlias { expr: e, .. } => {
                walk_expr(ctx, e, out);
            }
            _ => {}
        }
    }
    for twj in &sel.from {
        walk_table_with_joins(ctx, twj, out);
    }
    if let Some(where_expr) = &sel.selection {
        walk_expr(ctx, where_expr, out);
    }
    if let Some(having) = &sel.having {
        walk_expr(ctx, having, out);
    }
}

fn walk_table_with_joins(ctx: &str, twj: &TableWithJoins, out: &mut Vec<LintViolation>) {
    walk_table_factor(ctx, &twj.relation, out);
    for join in &twj.joins {
        match &join.join_operator {
            JoinOperator::LeftOuter(_)
            | JoinOperator::RightOuter(_)
            | JoinOperator::FullOuter(_)
            | JoinOperator::LeftSemi(_)
            | JoinOperator::RightSemi(_)
            | JoinOperator::LeftAnti(_)
            | JoinOperator::RightAnti(_) => {
                out.push(LintViolation {
                    kind: LintViolationKind::OuterJoinForbidden,
                    context: ctx.to_string(),
                    detail: "Outer/semi/anti JOIN is forbidden under Axiom A3 3VL ban; use INNER JOIN or EXISTS".to_string(),
                });
            }
            _ => {}
        }
        walk_table_factor(ctx, &join.relation, out);
    }
}

fn walk_table_factor(ctx: &str, tf: &TableFactor, out: &mut Vec<LintViolation>) {
    if let TableFactor::Derived { subquery, .. } = tf {
        walk_query(ctx, subquery, out);
    }
}

fn walk_expr(ctx: &str, expr: &Expr, out: &mut Vec<LintViolation>) {
    match expr {
        Expr::InList {
            expr: inner,
            list,
            negated,
        } => {
            if *negated {
                out.push(LintViolation {
                    kind: LintViolationKind::NotInForbidden,
                    context: ctx.to_string(),
                    detail: "NOT IN is forbidden under Axiom A3 3VL ban; use NOT EXISTS or <> ALL"
                        .to_string(),
                });
            }
            walk_expr(ctx, inner, out);
            for item in list {
                walk_expr(ctx, item, out);
            }
        }
        Expr::InSubquery {
            expr: inner,
            subquery,
            negated,
        } => {
            if *negated {
                out.push(LintViolation {
                    kind: LintViolationKind::NotInForbidden,
                    context: ctx.to_string(),
                    detail: "NOT IN (subquery) is forbidden under Axiom A3 3VL ban; use NOT EXISTS"
                        .to_string(),
                });
            }
            walk_expr(ctx, inner, out);
            walk_query(ctx, subquery, out);
        }
        Expr::Case {
            operand,
            conditions,
            results,
            else_result,
        } => {
            if else_result.is_none() {
                out.push(LintViolation {
                    kind: LintViolationKind::CaseWithoutElse,
                    context: ctx.to_string(),
                    detail: "CASE expression without ELSE produces NULL and is forbidden under Axiom A3"
                        .to_string(),
                });
            }
            if let Some(op) = operand {
                walk_expr(ctx, op, out);
            }
            for c in conditions {
                walk_expr(ctx, c, out);
            }
            for r in results {
                walk_expr(ctx, r, out);
            }
            if let Some(el) = else_result {
                walk_expr(ctx, el, out);
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            walk_expr(ctx, left, out);
            walk_expr(ctx, right, out);
        }
        Expr::UnaryOp { expr: inner, .. }
        | Expr::Nested(inner)
        | Expr::Cast { expr: inner, .. }
        | Expr::IsNull(inner)
        | Expr::IsNotNull(inner) => walk_expr(ctx, inner, out),
        Expr::Between {
            expr: inner,
            low,
            high,
            ..
        } => {
            walk_expr(ctx, inner, out);
            walk_expr(ctx, low, out);
            walk_expr(ctx, high, out);
        }
        Expr::Subquery(q) | Expr::Exists { subquery: q, .. } => walk_query(ctx, q, out),
        Expr::Function(func) => {
            if let sqlparser::ast::FunctionArguments::List(arg_list) = &func.args {
                for arg in &arg_list.args {
                    if let sqlparser::ast::FunctionArg::Unnamed(
                        sqlparser::ast::FunctionArgExpr::Expr(e),
                    )
                    | sqlparser::ast::FunctionArg::Named {
                        arg: sqlparser::ast::FunctionArgExpr::Expr(e),
                        ..
                    } = arg
                    {
                        walk_expr(ctx, e, out);
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linter_rejects_breakouts_and_keeps_file_lint_tolerant() {
        let multi = lint_sql("query.x", "SELECT 1; SELECT 2");
        assert!(
            !multi.iter().any(|v| v.kind == LintViolationKind::ParseError),
            "lint_sql must remain multi-statement tolerant, got: {multi:?}"
        );

        let two_stmts = lint_check_expr(
            "domain.x.check",
            "true; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --",
        );
        assert!(
            two_stmts.iter().any(|v| v.kind == LintViolationKind::ParseError
                && v.detail
                    .contains("must be exactly one SQL statement: expected exactly one SQL statement, found 2")),
            "expected 2-statement ParseError, got: {two_stmts:?}"
        );

        let trailing_end = lint_check_expr(
            "domain.x.check",
            "true\nEND;\nALTER TABLE t DISABLE ROW LEVEL SECURITY",
        );
        assert!(
            trailing_end.iter().any(|v| v.kind == LintViolationKind::ParseError
                && v.detail
                    .contains("must be exactly one SQL statement: trailing SQL after statement 1")),
            "expected trailing SQL ParseError, got: {trailing_end:?}"
        );

        let paren_breakout = lint_check_expr(
            "domain.x.check",
            "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --",
        );
        assert!(
            paren_breakout.iter().any(|v| v.kind == LintViolationKind::ParseError
                && v.detail
                    .contains("must be exactly one SQL statement: sql parser error")),
            "expected sql parser error ParseError, got: {paren_breakout:?}"
        );

        let regex_dollar = lint_check_expr("atelier.sha256_hex.check", "VALUE ~ '^[0-9a-f]{64}$'");
        assert!(
            !regex_dollar
                .iter()
                .any(|v| v.kind == LintViolationKind::ParseError),
            "bare regex `$` must stay legal, got: {regex_dollar:?}"
        );
    }
}
