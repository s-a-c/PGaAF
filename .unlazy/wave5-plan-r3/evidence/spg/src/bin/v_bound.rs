#![allow(dead_code)]
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
fn f(sql: &str) -> Result<usize, String> {
    let dialect = PostgreSqlDialect {};
    let mut parser = Parser::new(&dialect).try_with_sql(sql).map_err(|e| e.to_string())?;
    let stmts = parser.parse_statements().map_err(|e| e.to_string())?;
    Ok(stmts.len())
}
fn main() { let _ = f; }