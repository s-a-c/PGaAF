#![allow(dead_code)]
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
fn f(sql: &str) -> Result<usize, String> {
    let mut parser = match Parser::new(&PostgreSqlDialect {}).try_with_sql(sql) { Ok(p) => p, Err(e) => return Err(e.to_string()) };
    let stmts = parser.parse_statements().map_err(|e| e.to_string())?;
    Ok(stmts.len())
}
fn main() { let _ = f; }