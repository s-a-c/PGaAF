#![allow(dead_code)]
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
fn control() -> usize { let s: &str = String::from("abc").as_str(); s.len() }
fn main() { let _ = control; }