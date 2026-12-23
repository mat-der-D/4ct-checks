//! 計算機検査11.1（第11章11.5節、命題11.34、命題11.35）。
//! 表を使わずに規則データから列を求め直し、区間付き規則の表と照合する。
//!
//! 実行方法
//!
//! ```text
//! check-11-1 --rules RULES.json --rules-sha256 SHA --columns COLUMNS.json --columns-sha256 SHA
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

use check_11_1::{columns, table};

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
    let usage = || "usage: check-11-1 --rules R --rules-sha256 S --columns C --columns-sha256 S".to_string();
    let (mut rules, mut rules_sha, mut columns_path, mut columns_sha) = (None, None, None, None);
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--rules" => &mut rules,
            "--rules-sha256" => &mut rules_sha,
            "--columns" => &mut columns_path,
            "--columns-sha256" => &mut columns_sha,
            _ => return Err(usage()),
        };
        *slot = Some(it.next().ok_or_else(usage)?);
    }
    let (Some(rules), Some(rules_sha), Some(columns_path), Some(columns_sha)) =
        (rules, rules_sha, columns_path, columns_sha)
    else {
        return Err(usage());
    };
    let pin = table::rule_pin(&rules_sha);
    let raw = table::read_pinned(&PathBuf::from(columns_path), &columns_sha)?;
    let data = shared::json::parse_strict(&raw)?;
    let rules = table::load_rules(&PathBuf::from(rules), &rules_sha)?;
    let (decisions, eligible) = columns::check_table(&data, &rules, &pin)?;
    let rows = data["columns"].as_array().expect("checked");
    for (n, row) in (1..).zip(rows) {
        println!(
            "PASS row {n}: d={} record={} {} split={} items (1)–(3)",
            row["degree"],
            row["record"],
            row["direction"].as_str().unwrap_or_default(),
            table::log_text(&row["split"])
        );
    }
    println!("PASS items (1), (2), (3)");
    println!("Interval rules by hub degree (表11.7):");
    for d in 5..=11 {
        let count = |direction: &str| {
            rows.iter()
                .filter(|r| r["degree"].as_i64() == Some(d) && r["direction"].as_str() == Some(direction))
                .count()
        };
        println!("d={d}: {} inflow, {} outflow", count("inflow"), count("outflow"));
    }
    let total = |direction: &str| rows.iter().filter(|r| r["direction"].as_str() == Some(direction)).count();
    println!("total: {} inflow, {} outflow, {} in all", total("inflow"), total("outflow"), rows.len());
    println!(
        "{decisions} decisions, {eligible} eligible, {} extra, {} columns",
        // 完成した列の数から、ハブの次数が条件を満たした件数を引いた値。
        // 列を捨てると減り、列を分けると増えるので、負になることもある。
        rows.len() as i64 - eligible as i64,
        rows.len()
    );
    Ok(())
}
