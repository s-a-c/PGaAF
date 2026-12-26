use sqlparser::ast::{
    ColumnOption, Distinct, Expr, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr,
    JoinConstraint, JoinOperator, Query, Select, SelectItem, SetExpr, Statement, TableFactor,
    TableWithJoins, WindowType,
};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::Token;
use std::collections::BTreeSet;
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
    lint_single_statement_with_extensions(context, sql, &BTreeSet::new())
}

/// Runs single-statement 3VL linting while permitting `LEFT JOIN` strictly for declared
/// `OptionalExtensionDef` tables whose right-side columns appear only as bare `SELECT` projections (`0526 §7.3`).
pub fn lint_single_statement_with_extensions(
    context: &str,
    sql: &str,
    allowed_ext_tables: &BTreeSet<String>,
) -> Vec<LintViolation> {
    let mut violations = lint_sql_with_extensions(context, sql, allowed_ext_tables);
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
    lint_sql_with_extensions(context, sql, &BTreeSet::new())
}

fn lint_sql_with_extensions(
    context: &str,
    sql: &str,
    allowed_ext_tables: &BTreeSet<String>,
) -> Vec<LintViolation> {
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
                walk_statement(context, stmt, allowed_ext_tables, &mut violations);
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
            let prev = i.checked_sub(1).and_then(|j| tokens.get(j)).copied().unwrap_or("");
            let next = tokens.get(i + 1).copied().unwrap_or("");
            // Allow `EXECUTE FUNCTION` / `EXECUTE PROCEDURE` inside CREATE TRIGGER DDL,
            // and `GRANT|REVOKE EXECUTE ON` privilege DDL.
            let is_trigger_ddl = next == "function" || next == "procedure";
            let is_privilege_ddl = (prev == "grant" || prev == "revoke") && next == "on";
            if !is_trigger_ddl && !is_privilege_ddl {
                return true;
            }
        }
    }
    false
}

fn walk_statement(
    ctx: &str,
    stmt: &Statement,
    allowed_ext: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    match stmt {
        Statement::Query(q) => walk_query(ctx, q, allowed_ext, out),
        Statement::Execute { .. } => out.push(LintViolation {
            kind: LintViolationKind::DynamicExecuteForbidden,
            context: ctx.to_string(),
            detail: "EXECUTE statement is forbidden in Forma SQL".to_string(),
        }),
        Statement::Insert(ins) => {
            if let Some(src) = &ins.source {
                walk_query(ctx, src, allowed_ext, out);
            }
        }
        Statement::Update {
            table,
            assignments,
            from,
            selection,
            ..
        } => {
            let mut ignored = BTreeSet::new();
            walk_table_with_joins(ctx, table, allowed_ext, &mut ignored, out);
            for a in assignments {
                walk_expr(ctx, &a.value, allowed_ext, out);
            }
            if let Some(from_table) = from {
                walk_table_with_joins(ctx, from_table, allowed_ext, &mut ignored, out);
            }
            if let Some(sel) = selection {
                walk_expr(ctx, sel, allowed_ext, out);
            }
        }
        Statement::Delete(del) => {
            if let Some(sel) = &del.selection {
                walk_expr(ctx, sel, allowed_ext, out);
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
                        walk_expr(ctx, expr, allowed_ext, out);
                    }
                }
            }
        }
        Statement::CreateView { query, .. } => walk_query(ctx, query, allowed_ext, out),
        _ => {}
    }
}

fn walk_query(
    ctx: &str,
    q: &Query,
    allowed_ext: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    if let Some(with) = &q.with {
        for cte in &with.cte_tables {
            walk_query(ctx, &cte.query, allowed_ext, out);
        }
    }
    let left_ext_aliases = walk_set_expr(ctx, &q.body, allowed_ext, out);
    if let Some(order_by) = &q.order_by {
        for oe in &order_by.exprs {
            walk_expr(ctx, &oe.expr, allowed_ext, out);
            if !left_ext_aliases.is_empty() && expr_references_aliases(&oe.expr, &left_ext_aliases)
            {
                out.push(LintViolation {
                    kind: LintViolationKind::OuterJoinForbidden,
                    context: ctx.to_string(),
                    detail: "LEFT JOIN extension column is forbidden in ORDER BY".to_string(),
                });
            }
        }
    }
}

fn walk_set_expr(
    ctx: &str,
    body: &SetExpr,
    allowed_ext: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) -> BTreeSet<String> {
    match body {
        SetExpr::Select(sel) => walk_select(ctx, sel, allowed_ext, out),
        SetExpr::Query(q) => {
            walk_query(ctx, q, allowed_ext, out);
            BTreeSet::new()
        }
        SetExpr::SetOperation { left, right, .. } => {
            let mut aliases = walk_set_expr(ctx, left, allowed_ext, out);
            aliases.extend(walk_set_expr(ctx, right, allowed_ext, out));
            aliases
        }
        _ => BTreeSet::new(),
    }
}

fn walk_select(
    ctx: &str,
    sel: &Select,
    allowed_ext: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) -> BTreeSet<String> {
    let mut left_ext_aliases = BTreeSet::new();
    for twj in &sel.from {
        walk_table_with_joins(ctx, twj, allowed_ext, &mut left_ext_aliases, out);
    }

    for item in &sel.projection {
        check_select_item(ctx, item, allowed_ext, &left_ext_aliases, out);
    }
    if let Some(where_expr) = &sel.selection {
        walk_expr(ctx, where_expr, allowed_ext, out);
        reject_ext_alias_in_clause(ctx, where_expr, &left_ext_aliases, "WHERE", out);
    }
    if let GroupByExpr::Expressions(exprs, _) = &sel.group_by {
        for g in exprs {
            walk_expr(ctx, g, allowed_ext, out);
            reject_ext_alias_in_clause(ctx, g, &left_ext_aliases, "GROUP BY", out);
        }
    }
    if let Some(having) = &sel.having {
        walk_expr(ctx, having, allowed_ext, out);
        reject_ext_alias_in_clause(ctx, having, &left_ext_aliases, "HAVING", out);
    }
    if let Some(Distinct::On(exprs)) = &sel.distinct {
        for d in exprs {
            walk_expr(ctx, d, allowed_ext, out);
            reject_ext_alias_in_clause(ctx, d, &left_ext_aliases, "DISTINCT ON", out);
        }
    }
    if let Some(qualify) = &sel.qualify {
        walk_expr(ctx, qualify, allowed_ext, out);
        reject_ext_alias_in_clause(ctx, qualify, &left_ext_aliases, "QUALIFY", out);
    }
    for win in &sel.named_window {
        if let sqlparser::ast::NamedWindowExpr::WindowSpec(spec) = &win.1 {
            for p in &spec.partition_by {
                reject_ext_alias_in_clause(ctx, p, &left_ext_aliases, "WINDOW", out);
            }
            for o in &spec.order_by {
                reject_ext_alias_in_clause(ctx, &o.expr, &left_ext_aliases, "WINDOW", out);
            }
        }
    }
    left_ext_aliases
}

fn check_select_item(
    ctx: &str,
    item: &SelectItem,
    allowed_ext: &BTreeSet<String>,
    left_ext_aliases: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    match item {
        SelectItem::UnnamedExpr(e) | SelectItem::ExprWithAlias { expr: e, .. } => {
            walk_expr(ctx, e, allowed_ext, out);
            if !left_ext_aliases.is_empty()
                && !is_bare_ext_column(e, left_ext_aliases)
                && expr_references_aliases(e, left_ext_aliases)
            {
                out.push(LintViolation {
                    kind: LintViolationKind::OuterJoinForbidden,
                    context: ctx.to_string(),
                    detail: "LEFT JOIN extension column may appear only as a bare SELECT projection"
                        .to_string(),
                });
            }
        }
        SelectItem::Wildcard(_) => {
            if !left_ext_aliases.is_empty() {
                out.push(LintViolation {
                    kind: LintViolationKind::OuterJoinForbidden,
                    context: ctx.to_string(),
                    detail: "Wildcard SELECT * is forbidden with LEFT JOIN extension tables"
                        .to_string(),
                });
            }
        }
        SelectItem::QualifiedWildcard(obj, _) => {
            let qual = obj.to_string().to_ascii_lowercase();
            if left_ext_aliases.contains(&qual) {
                out.push(LintViolation {
                    kind: LintViolationKind::OuterJoinForbidden,
                    context: ctx.to_string(),
                    detail: "Qualified wildcard on LEFT JOIN extension table is forbidden"
                        .to_string(),
                });
            }
        }
    }
}

fn reject_ext_alias_in_clause(
    ctx: &str,
    expr: &Expr,
    left_ext_aliases: &BTreeSet<String>,
    clause: &str,
    out: &mut Vec<LintViolation>,
) {
    if !left_ext_aliases.is_empty() && expr_references_aliases(expr, left_ext_aliases) {
        out.push(LintViolation {
            kind: LintViolationKind::OuterJoinForbidden,
            context: ctx.to_string(),
            detail: format!("LEFT JOIN extension column is forbidden in {clause}"),
        });
    }
}

fn is_bare_ext_column(expr: &Expr, aliases: &BTreeSet<String>) -> bool {
    let Expr::CompoundIdentifier(idents) = expr else {
        return false;
    };
    if idents.len() == 2 {
        return aliases.contains(&idents[0].value.to_ascii_lowercase());
    }
    if idents.len() == 3 {
        let qual = format!(
            "{}.{}",
            idents[0].value.to_ascii_lowercase(),
            idents[1].value.to_ascii_lowercase()
        );
        return aliases.contains(&qual);
    }
    false
}

fn expr_references_aliases(expr: &Expr, aliases: &BTreeSet<String>) -> bool {
    match expr {
        Expr::Identifier(ident) => {
            // Unqualified non-parameter identifiers in a SELECT with a LEFT JOIN optional
            // extension could resolve to a nullable extension column (e.g., `WHERE assignee = 'bob'`).
            !ident.value.to_ascii_lowercase().starts_with("p_")
        }
        Expr::CompoundIdentifier(idents) => {
            if idents.len() >= 2 && aliases.contains(&idents[0].value.to_ascii_lowercase()) {
                return true;
            }
            if idents.len() >= 3 {
                let qual = format!(
                    "{}.{}",
                    idents[0].value.to_ascii_lowercase(),
                    idents[1].value.to_ascii_lowercase()
                );
                return aliases.contains(&qual);
            }
            false
        }
        Expr::BinaryOp { left, right, .. }
        | Expr::AnyOp { left, right, .. }
        | Expr::AllOp { left, right, .. }
        | Expr::IsDistinctFrom(left, right)
        | Expr::IsNotDistinctFrom(left, right)
        | Expr::Like {
            expr: left,
            pattern: right,
            ..
        }
        | Expr::ILike {
            expr: left,
            pattern: right,
            ..
        }
        | Expr::SimilarTo {
            expr: left,
            pattern: right,
            ..
        }
        | Expr::RLike {
            expr: left,
            pattern: right,
            ..
        }
        | Expr::AtTimeZone {
            timestamp: left,
            time_zone: right,
        }
        | Expr::Position {
            expr: left,
            r#in: right,
        }
        | Expr::InUnnest {
            expr: left,
            array_expr: right,
            ..
        } => expr_references_aliases(left, aliases) || expr_references_aliases(right, aliases),
        Expr::UnaryOp { expr: inner, .. }
        | Expr::Nested(inner)
        | Expr::Cast { expr: inner, .. }
        | Expr::IsNull(inner)
        | Expr::IsNotNull(inner)
        | Expr::IsTrue(inner)
        | Expr::IsNotTrue(inner)
        | Expr::IsFalse(inner)
        | Expr::IsNotFalse(inner)
        | Expr::IsUnknown(inner)
        | Expr::IsNotUnknown(inner)
        | Expr::Extract { expr: inner, .. }
        | Expr::Collate { expr: inner, .. }
        | Expr::Ceil { expr: inner, .. }
        | Expr::Floor { expr: inner, .. }
        | Expr::InSubquery { expr: inner, .. }
        | Expr::CompositeAccess { expr: inner, .. }
        | Expr::JsonAccess { value: inner, .. } => expr_references_aliases(inner, aliases),
        Expr::Function(func) => function_references_aliases(func, aliases),
        other => expr_compound_children_reference_aliases(other, aliases),
    }
}

fn any_expr_references_aliases<'a>(
    exprs: impl IntoIterator<Item = &'a Expr>,
    aliases: &BTreeSet<String>,
) -> bool {
    exprs
        .into_iter()
        .any(|e| expr_references_aliases(e, aliases))
}

fn expr_compound_children_reference_aliases(expr: &Expr, aliases: &BTreeSet<String>) -> bool {
    match expr {
        Expr::Between {
            expr: inner,
            low,
            high,
            ..
        } => any_expr_references_aliases([inner.as_ref(), low.as_ref(), high.as_ref()], aliases),
        Expr::InList {
            expr: inner, list, ..
        } => expr_references_aliases(inner, aliases) || any_expr_references_aliases(list, aliases),
        Expr::Case {
            operand,
            conditions,
            results,
            else_result,
        } => {
            any_expr_references_aliases(operand.as_deref(), aliases)
                || any_expr_references_aliases(conditions, aliases)
                || any_expr_references_aliases(results, aliases)
                || any_expr_references_aliases(else_result.as_deref(), aliases)
        }
        Expr::Substring {
            expr: inner,
            substring_from,
            substring_for,
            ..
        } => {
            expr_references_aliases(inner, aliases)
                || any_expr_references_aliases(substring_from.as_deref(), aliases)
                || any_expr_references_aliases(substring_for.as_deref(), aliases)
        }
        Expr::Trim {
            expr: inner,
            trim_what,
            trim_characters,
            ..
        } => {
            expr_references_aliases(inner, aliases)
                || any_expr_references_aliases(trim_what.as_deref(), aliases)
                || trim_characters
                    .as_deref()
                    .is_some_and(|cs| any_expr_references_aliases(cs, aliases))
        }
        Expr::Overlay {
            expr: inner,
            overlay_what,
            overlay_from,
            overlay_for,
        } => {
            any_expr_references_aliases(
                [inner.as_ref(), overlay_what.as_ref(), overlay_from.as_ref()],
                aliases,
            ) || any_expr_references_aliases(overlay_for.as_deref(), aliases)
        }
        Expr::Tuple(elems) => any_expr_references_aliases(elems, aliases),
        Expr::Array(arr) => any_expr_references_aliases(&arr.elem, aliases),
        _ => false,
    }
}

fn function_references_aliases(func: &sqlparser::ast::Function, aliases: &BTreeSet<String>) -> bool {
    let args_hit = match &func.args {
        FunctionArguments::List(arg_list) => arg_list.args.iter().any(|arg| match arg {
            FunctionArg::Unnamed(FunctionArgExpr::Expr(e))
            | FunctionArg::Named {
                arg: FunctionArgExpr::Expr(e),
                ..
            } => expr_references_aliases(e, aliases),
            _ => false,
        }),
        _ => false,
    };
    if args_hit {
        return true;
    }
    if let Some(filter) = &func.filter
        && expr_references_aliases(filter, aliases)
    {
        return true;
    }
    if let Some(WindowType::WindowSpec(spec)) = &func.over
        && (spec
            .partition_by
            .iter()
            .any(|e| expr_references_aliases(e, aliases))
            || spec
                .order_by
                .iter()
                .any(|o| expr_references_aliases(&o.expr, aliases)))
    {
        return true;
    }
    false
}

fn walk_table_with_joins(
    ctx: &str,
    twj: &TableWithJoins,
    allowed_ext: &BTreeSet<String>,
    left_ext_aliases: &mut BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    walk_table_factor(ctx, &twj.relation, allowed_ext, out);
    for join in &twj.joins {
        match &join.join_operator {
            JoinOperator::LeftOuter(constraint) => {
                if let Some(ext_aliases) =
                    match_allowed_extension_table(&join.relation, allowed_ext)
                {
                    if let JoinConstraint::On(on_expr) = constraint {
                        walk_expr(ctx, on_expr, allowed_ext, out);
                        reject_ext_alias_in_clause(ctx, on_expr, left_ext_aliases, "JOIN ON", out);
                    }
                    left_ext_aliases.extend(ext_aliases);
                } else {
                    out.push(LintViolation {
                        kind: LintViolationKind::OuterJoinForbidden,
                        context: ctx.to_string(),
                        detail: "Outer/semi/anti JOIN is forbidden under Axiom A3 3VL ban; use INNER JOIN or EXISTS".to_string(),
                    });
                }
            }
            JoinOperator::Inner(JoinConstraint::On(on_expr)) => {
                walk_expr(ctx, on_expr, allowed_ext, out);
                reject_ext_alias_in_clause(ctx, on_expr, left_ext_aliases, "JOIN ON", out);
            }
            JoinOperator::RightOuter(_)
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
        walk_table_factor(ctx, &join.relation, allowed_ext, out);
    }
}

fn match_allowed_extension_table(
    tf: &TableFactor,
    allowed_ext: &BTreeSet<String>,
) -> Option<Vec<String>> {
    let TableFactor::Table { name, alias, .. } = tf else {
        return None;
    };
    let parts: Vec<String> = name
        .0
        .iter()
        .map(|ident| ident.value.to_ascii_lowercase())
        .collect();
    let qualified = parts.join(".");
    if qualified.starts_with("migration_staging.") || !allowed_ext.contains(&qualified) {
        return None;
    }
    let mut qualifiers = Vec::new();
    if let Some(a) = alias {
        qualifiers.push(a.name.value.to_ascii_lowercase());
    } else {
        qualifiers.push(qualified);
        if let Some(last) = parts.last() {
            qualifiers.push(last.clone());
        }
    }
    Some(qualifiers)
}

fn walk_table_factor(
    ctx: &str,
    tf: &TableFactor,
    allowed_ext: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    if let TableFactor::Derived { subquery, .. } = tf {
        walk_query(ctx, subquery, allowed_ext, out);
    }
}

fn walk_expr(
    ctx: &str,
    expr: &Expr,
    allowed_ext: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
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
            walk_expr(ctx, inner, allowed_ext, out);
            for item in list {
                walk_expr(ctx, item, allowed_ext, out);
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
            walk_expr(ctx, inner, allowed_ext, out);
            walk_query(ctx, subquery, allowed_ext, out);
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
                walk_expr(ctx, op, allowed_ext, out);
            }
            for c in conditions {
                walk_expr(ctx, c, allowed_ext, out);
            }
            for r in results {
                walk_expr(ctx, r, allowed_ext, out);
            }
            if let Some(el) = else_result {
                walk_expr(ctx, el, allowed_ext, out);
            }
        }
        Expr::BinaryOp { left, right, .. }
        | Expr::AnyOp { left, right, .. }
        | Expr::AllOp { left, right, .. }
        | Expr::IsDistinctFrom(left, right)
        | Expr::IsNotDistinctFrom(left, right) => {
            walk_expr(ctx, left, allowed_ext, out);
            walk_expr(ctx, right, allowed_ext, out);
        }
        Expr::Like {
            expr: inner,
            pattern,
            ..
        }
        | Expr::ILike {
            expr: inner,
            pattern,
            ..
        }
        | Expr::SimilarTo {
            expr: inner,
            pattern,
            ..
        }
        | Expr::RLike {
            expr: inner,
            pattern,
            ..
        } => {
            walk_expr(ctx, inner, allowed_ext, out);
            walk_expr(ctx, pattern, allowed_ext, out);
        }
        Expr::UnaryOp { expr: inner, .. }
        | Expr::Nested(inner)
        | Expr::Cast { expr: inner, .. }
        | Expr::IsNull(inner)
        | Expr::IsNotNull(inner) => walk_expr(ctx, inner, allowed_ext, out),
        Expr::Between {
            expr: inner,
            low,
            high,
            ..
        } => {
            walk_expr(ctx, inner, allowed_ext, out);
            walk_expr(ctx, low, allowed_ext, out);
            walk_expr(ctx, high, allowed_ext, out);
        }
        Expr::Subquery(q) | Expr::Exists { subquery: q, .. } => {
            walk_query(ctx, q, allowed_ext, out)
        }
        Expr::Function(func) => {
            if let FunctionArguments::List(arg_list) = &func.args {
                for arg in &arg_list.args {
                    if let FunctionArg::Unnamed(FunctionArgExpr::Expr(e))
                    | FunctionArg::Named {
                        arg: FunctionArgExpr::Expr(e),
                        ..
                    } = arg
                    {
                        walk_expr(ctx, e, allowed_ext, out);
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

    #[test]
    fn left_join_extension_rule_allows_bare_projection_and_rejects_3vl_uses() {
        let mut allowed = BTreeSet::new();
        allowed.insert("desk.work_item_assignment".to_string());
        allowed.insert("migration_staging.work_item__priority".to_string());

        let ok_sql = "SELECT wi.public_id, a.assignee \
            FROM desk.work_item wi \
            LEFT JOIN desk.work_item_assignment a \
              ON a.tenant_id = wi.tenant_id AND a.app_instance_id = wi.app_instance_id AND a.id = wi.id \
            WHERE wi.public_id = p_work_item_id";
        assert!(
            lint_single_statement_with_extensions("q.list", ok_sql, &allowed).is_empty(),
            "bare projection on declared extension table must pass"
        );
        // Empty allowed set (standalone lint_sql) must still reject LEFT JOIN.
        assert!(
            lint_sql("q.list", ok_sql)
                .iter()
                .any(|v| v.kind == LintViolationKind::OuterJoinForbidden)
        );

        let rejected = [
            "SELECT wi.public_id, p.priority FROM desk.work_item wi LEFT JOIN migration_staging.work_item__priority p ON p.id = wi.id",
            "SELECT wi.public_id, COALESCE(a.assignee, '') FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, a.assignee::text FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id WHERE a.assignee = 'bob'",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id WHERE a.assignee LIKE 'bob%'",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id WHERE a.assignee ILIKE 'bob%'",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id WHERE a.assignee SIMILAR TO 'bob%'",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id WHERE 'bob' IS DISTINCT FROM a.assignee",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id INNER JOIN desk.work_item other ON other.title = a.assignee",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id WHERE assignee = 'bob'",
            "SELECT wi.public_id, assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id ORDER BY assignee",
            "SELECT wi.public_id, CASE WHEN a.assignee = 'bob' THEN 1 ELSE 0 END FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id GROUP BY wi.public_id, a.assignee",
            "SELECT wi.public_id FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id GROUP BY wi.public_id HAVING count(a.assignee) > 0",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id ORDER BY a.assignee",
            "SELECT wi.public_id, ROW_NUMBER() OVER (PARTITION BY a.assignee) FROM desk.work_item wi LEFT JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi RIGHT JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, a.assignee FROM desk.work_item wi FULL OUTER JOIN desk.work_item_assignment a ON a.id = wi.id",
            "SELECT wi.public_id, b.other FROM desk.work_item wi LEFT JOIN desk.undeclared_ext b ON b.id = wi.id",
        ];
        for bad in rejected {
            let vs = lint_single_statement_with_extensions("q.bad", bad, &allowed);
            assert!(
                vs.iter()
                    .any(|v| v.kind == LintViolationKind::OuterJoinForbidden),
                "expected OuterJoinForbidden for `{bad}`, got {vs:?}"
            );
        }
    }

    #[test]
    fn pg_trgm_schema_qualified_operator_parses_and_lints_cleanly() {
        let ok = "SELECT w.public_id FROM desk.work_item w WHERE w.title::text OPERATOR(public.%) p_query::text";
        assert!(parse_single_statement(ok).is_ok());
        assert!(lint_single_statement_with_extensions("q.search", ok, &BTreeSet::new()).is_empty());

        let multi_stmt = "SELECT 1 OPERATOR(public.%) 2; DROP TABLE desk.work_item";
        assert!(parse_single_statement(multi_stmt).is_err());
    }
}
