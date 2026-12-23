//! 規則データから第11章の区間付き規則の表を作る。
//!
//! 実行方法は `gen-columns --rules RULES.json --rules-sha256 SHA --output COLUMNS.json`。

use std::path::PathBuf;
use std::process::ExitCode;

use check_11_1::{generate, table};
use serde_json::json;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let usage = || "usage: gen-columns --rules RULES --rules-sha256 SHA --output COLUMNS".to_string();
    let (mut rules, mut sha, mut output) = (None, None, None);
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--rules" => &mut rules,
            "--rules-sha256" => &mut sha,
            "--output" => &mut output,
            _ => return Err(usage()),
        };
        *slot = Some(it.next().ok_or_else(usage)?);
    }
    let (Some(rules), Some(sha), Some(output)) = (rules, sha, output) else { return Err(usage()) };
    let (decisions, columns) = generate::generate(&table::load_rules(&PathBuf::from(rules), &sha)?)?;
    let direction = |inflow: bool| if inflow { "inflow" } else { "outflow" };
    let eligibility =
        decisions.iter().map(|&(d, record, inflow, ok)| json!([d, record, direction(inflow), ok]));
    table::write_table(
        &PathBuf::from(output),
        &[("schema_version", json!(1)), ("rules", table::rule_pin(&sha))],
        &[
            ("eligibility", eligibility.collect()),
            ("columns", columns.iter().map(table::Column::to_json).collect()),
        ],
    )?;
    for d in 5..=11 {
        let count = |inflow: bool| columns.iter().filter(|c| c.degree == d && c.inflow == inflow).count();
        println!("d={d}: {} inflow, {} outflow", count(true), count(false));
    }
    let eligible = decisions.iter().filter(|row| row.3).count();
    println!(
        "PASS generation: {} decisions, {eligible} eligible, {} extra, {} columns",
        decisions.len(),
        // 完成した列の数から、ハブの次数が条件を満たした件数を引いた値。
        // 列を捨てると減り、列を分けると増えるので、負になることもある。
        columns.len() as i64 - eligible as i64,
        columns.len()
    );
    Ok(())
}
