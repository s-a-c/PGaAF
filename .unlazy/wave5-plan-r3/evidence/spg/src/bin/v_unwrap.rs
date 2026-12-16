#![allow(dead_code)]
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
fn f(sql: &str) -> usize {
    let mut parser = Parser::new(&PostgreSqlDialect {}).try_with_sql(sql).unwrap();
    parser.parse_statements().unwrap().len()
}
fn main() { let _ = f; }