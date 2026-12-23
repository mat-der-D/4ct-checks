//! 計算機検査10.1（第10章、10.6節、命題10.37）。
//!
//! 付録Bの42個の規則の図から、位置番号と辺、各位置での時計回りの巡回順序、
//! 各面を右に見てたどる境界ウォーク、指定面、各位置の次数区間、電荷の移送の向きと量、
//! 三辺面のたどり方を読み取り、規則データの同じ番号のレコードと項目ごとに照合する。
//! 42個の規則とレコードが1件ずつ対応し、すべての項目が一致すれば合格。
//!
//! 使い方 `check-10-1 RULES.json [--figures DIR] [--dump FILE]`
//! リポジトリのルートで実行する。`target/release/run 10.1` でも実行でき、記録も保存される。

#[cfg(not(target_pointer_width = "64"))]
compile_error!("this program requires a 64-bit target");

mod figure;
mod plane;
mod rules;
mod svg;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use figure::{Drawing, KANA};
use plane::{Fields, Walk, is_triangle};

const RULES: std::ops::RangeInclusive<u32> = 1..=42;

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Args {
    rules: PathBuf,
    figures: PathBuf,
    dump: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let usage = || "usage: check-10-1 RULES.json [--figures DIR] [--dump FILE]".to_string();
    let mut args = Args { rules: PathBuf::new(), figures: "check-10.1/figures".into(), dump: None };
    let mut positional = Vec::new();
    let mut it = std::env::args_os().skip(1);
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--figures") => args.figures = it.next().ok_or_else(usage)?.into(),
            Some("--dump") => args.dump = Some(it.next().ok_or_else(usage)?.into()),
            _ => positional.push(PathBuf::from(arg)),
        }
    }
    let [rules] = <[PathBuf; 1]>::try_from(positional).map_err(|_| usage())?;
    args.rules = rules;
    Ok(args)
}

/// すべての規則が検査に合格したかを返す。
fn run() -> Result<bool, String> {
    let args = args()?;
    let mut records = BTreeMap::new();
    for rule in rules::read(&args.rules)? {
        let number = rule.number;
        if records.insert(number, rule).is_some() {
            return Err(format!("JSON: duplicate rule {number}"));
        }
    }
    if !records.keys().copied().eq(RULES) {
        return Err("JSON: unexpected rule numbers".into());
    }
    let (drawings, sheet_failures) = read_drawings(&args.figures)?;

    let mut failures = sheet_failures;
    let (mut label_count, mut unused_faces, mut rules_with_unused) = (0, 0, 0);
    for number in RULES {
        let record = &records[&number];
        let expected = record.fields()?;
        let traced = record.traced_faces(&expected).inspect_err(|error| {
            println!("FAIL JSON tracing rule {number}: {error}");
            failures += 1;
        });
        let Some(drawing) = &drawings[&number] else {
            failures += 1;
            continue;
        };
        failures += compare(number, &drawing.fields, &expected);
        let Ok(traced) = traced else { continue };
        match compare_tracing(&drawing.labels, &traced, &expected) {
            Err(error) => {
                println!("FAIL SVG tracing rule {number}: {error}");
                failures += 1;
            }
            Ok(()) => {
                let unused: usize = expected
                    .directed_face_walks
                    .iter()
                    .filter(|(face, _)| {
                        **face != expected.designated_walk && is_triangle(face) && !traced.contains(face)
                    })
                    .map(|(_, count)| count)
                    .sum();
                label_count += drawing.labels.len();
                unused_faces += unused;
                rules_with_unused += usize::from(unused > 0);
                println!(
                    "PASS SVG tracing rule {number}: {} labels for {} non-root positions, {unused} unused triangles",
                    drawing.labels.len(),
                    traced.len()
                );
            }
        }
    }
    let read: Vec<&Drawing> = drawings.values().flatten().collect();
    if read.len() == drawings.len() {
        let total = |f: fn(&Fields) -> usize| read.iter().map(|d| f(&d.fields)).sum::<usize>();
        println!(
            "SVG totals: {} vertices, {} edges, {} face walks ({} designated).",
            total(|f| f.vertex_positions.len()),
            total(|f| f.edges.values().sum()),
            total(|f| f.directed_face_walks.values().sum()),
            read.len()
        );
    }
    println!(
        "Passing SVG tracings: {label_count} labels, {unused_faces} unused triangles \
         across {rules_with_unused} rules with unused triangles."
    );
    println!("Checked 42 SVG panels. Disagreements or read errors: {failures}.");
    if let Some(path) = &args.dump {
        std::fs::write(path, dump(&drawings).to_string()).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(failures == 0)
}

/// `SHA256SUMS` に載っているシート（`fig-discharging-rule*.svg`）をすべて読み込む。
/// シートごとの規則の割り振りは任意。パネルを `data-rule` で集め、規則1〜42が全体で
/// それぞれちょうど1回現れることを確かめる。全シートが読み込めて、それぞれに
/// パネルが1つ以上必要。この条件を満たさないシートがあれば実行全体を不合格とし、
/// 該当するシートの数を戻り値の第2要素で返す。パネルの読み取りに失敗した場合は、
/// 対応する規則を不合格とする。
fn read_drawings(figures: &Path) -> Result<(BTreeMap<u32, Option<Drawing>>, usize), String> {
    let pins = pins(&figures.join("SHA256SUMS"))?;
    let names: Vec<&String> = pins.keys().filter(|n| is_sheet_name(n)).collect();
    if names.len() != pins.len() || names.is_empty() {
        return Err("incomplete Appendix B inventory".into());
    }
    let mut drawings: BTreeMap<u32, Option<Drawing>> = BTreeMap::new();
    let mut owner: BTreeMap<u32, String> = BTreeMap::new();
    let mut sheet_failures = 0;
    for name in names {
        let panels = match read_sheet(&figures.join(name), &pins[name]) {
            Ok(panels) if panels.is_empty() => Err("no rule panel".to_string()),
            other => other,
        };
        let panels = match panels {
            Ok(panels) => panels,
            Err(error) => {
                println!("FAIL SVG sheet {name}: {error}");
                sheet_failures += 1;
                continue;
            }
        };
        for (number, panel) in panels {
            if !RULES.contains(&number) {
                return Err(format!("{name}: unexpected rule number {number}"));
            }
            if let Some(first) = owner.get(&number) {
                println!("FAIL SVG rule {number}: {name}: rule already on sheet {first}");
                drawings.insert(number, None);
                continue;
            }
            owner.insert(number, name.clone());
            let drawing = figure::read(&panel, &format!("規則{number}"))
                .inspect_err(|error| println!("FAIL SVG rule {number}: {name}: {error}"))
                .ok();
            drawings.insert(number, drawing);
        }
    }
    for number in RULES {
        if let std::collections::btree_map::Entry::Vacant(slot) = drawings.entry(number) {
            println!("FAIL SVG rule {number}: no sheet holds this rule");
            slot.insert(None);
        }
    }
    Ok((drawings, sheet_failures))
}

fn is_sheet_name(name: &str) -> bool {
    name.starts_with("fig-discharging-rule") && name.ends_with(".svg") && !name.contains('/')
}

fn read_sheet(path: &Path, pin: &str) -> Result<BTreeMap<u32, svg::Panel>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let actual = hex(&Sha256::digest(&bytes));
    if actual != pin {
        return Err(format!("SHA-256 {actual}, expected {pin}"));
    }
    println!("sha256 {actual}  {}", path.display());
    let source = String::from_utf8(bytes).map_err(|_| "not UTF-8".to_string())?;
    let mut panels = BTreeMap::new();
    for panel in svg::read_sheet(&source)? {
        let rule = panel.rule;
        if panels.insert(rule, panel).is_some() {
            return Err(format!("two panels for rule {rule}"));
        }
    }
    Ok(panels)
}

/// マニフェストを名前からSHA-256へのマップにする。名前の重複はエラー。
fn pins(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut pins = BTreeMap::new();
    for line in text.lines() {
        let [sha, name] = line.split_whitespace().collect::<Vec<_>>()[..] else {
            return Err(format!("{}: bad line {line:?}", path.display()));
        };
        if pins.insert(name.to_string(), sha.to_string()).is_some() {
            return Err(format!("{}: {name} is listed twice", path.display()));
        }
    }
    Ok(pins)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn compare(number: u32, drawing: &Fields, expected: &Fields) -> usize {
    let differences = drawing.differences(expected);
    for (field, svg, json) in &differences {
        println!("FAIL SVG fields rule {number}, {field}: {svg}; JSON {json}");
    }
    if differences.is_empty() {
        println!("PASS SVG fields rule {number}: {}", Fields::NAMES.join(", "));
    }
    differences.len()
}

/// 面の記号ア、イ、……は、たどる順に三辺面を表す。最初の面は位置 0 と 1 を含み、
/// 各面で新しい位置がちょうど1つ加わる必要がある。
fn compare_tracing(labels: &BTreeMap<usize, Walk>, traced: &[Walk], expected: &Fields) -> Result<(), String> {
    let kana = |keys: &mut dyn Iterator<Item = usize>| keys.map(|k| KANA[k]).collect::<String>();
    if !labels.keys().copied().eq(0..traced.len()) {
        return Err(format!(
            "expected labels {}, found {}",
            kana(&mut (0..traced.len())),
            kana(&mut labels.keys().copied())
        ));
    }
    let mut seen = BTreeSet::from([0, 1]);
    for (k, expected_face) in traced.iter().enumerate() {
        let face = &labels[&k];
        let old = face.iter().filter(|i| seen.contains(*i)).count();
        let new: BTreeSet<u32> = face.iter().copied().filter(|i| !seen.contains(i)).collect();
        if k == 0 && !(face.contains(&0) && face.contains(&1)) {
            return Err(format!("{}={face:?} does not contain positions 0 and 1", KANA[k]));
        }
        if old != 2 || new.len() != 1 {
            return Err(format!("{}={face:?} has {old} earlier positions and {} new", KANA[k], new.len()));
        }
        if face != expected_face {
            return Err(format!("{}={face:?}, expected {expected_face:?} in tracing order", KANA[k]));
        }
        seen.extend(new);
    }
    if !seen.iter().eq(expected.vertex_positions.iter()) {
        return Err(format!("face order visits {seen:?}, expected {:?}", expected.vertex_positions));
    }
    Ok(())
}

/// 確認用に各図から読み取った内容。
fn dump(drawings: &BTreeMap<u32, Option<Drawing>>) -> Value {
    let rules: serde_json::Map<String, Value> = drawings
        .iter()
        .map(|(number, drawing)| {
            let value = drawing.as_ref().map_or(Value::Null, |d| {
                let mut fields = d.fields.to_json();
                fields["tracing labels"] =
                    d.labels.iter().map(|(&k, face)| json!([KANA[k].to_string(), face])).collect();
                fields
            });
            (number.to_string(), value)
        })
        .collect();
    json!({ "rules": rules })
}
