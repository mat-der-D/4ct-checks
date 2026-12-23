//! 計算機検査7.1（第7章の7.10節、定義7.44のリスト全体の構造検査）。
//!
//! 2822件のレコードからなるリスト `U` に対し、構造検査の4段階を実行する。
//! (1) 本体の行から、隣接関係が対称な連結単純グラフを得る。
//! (2) 時計回りの巡回順序から巡回列を求め、目印から指定面を定める。
//! ほかの面はすべて三辺面で、オイラーの公式の `V - E + F` は2。
//! (3) 配置の3条件（第6章）を確かめて環サイズを求める。(4) 環に番号を付け、
//! 環付きグラフの辺を列挙する。本体の各頂点の次数は要求次数と一致する。
//! 識別番号の重複も検査する。合格したレコードの環と辺は、計算機検査7.2と
//! 計算機検査11.2で使うファイルに出力する。計算機検査10.2は本体のリストを使い、
//! 検査記録にあるそのリストの SHA-256 でこの検査の入力と照合する。判定結果は別のファイルに出力する。
//!
//! 使い方: `check-7-1 BODY.json COMPLETIONS.jsonl VERDICTS.jsonl`

mod stages;

use std::collections::BTreeSet;
use std::process::ExitCode;

use serde::Serialize;
use serde_json::Value;
use shared::Result;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

/// 4段階すべてに合格したレコードの結果。どこかの段階で不合格なら処理を打ち切るため、
/// `stages_passed` に書き出される値は常に4。
#[derive(Serialize)]
struct Completion {
    position: usize,
    identifier: String,
    stages_passed: u8,
    ring: Vec<i64>,
    edges: Vec<(i64, i64)>,
}

#[derive(Serialize)]
struct Verdict<'a> {
    position: usize,
    identifier: &'a str,
    stages_passed: u8,
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, completions, verdicts] = &args[..] else {
        return Err("usage: check-7-1 BODY.json COMPLETIONS.jsonl VERDICTS.jsonl".into());
    };
    let records = shared::json::read_strict(input)?;
    let records = records.as_array().filter(|r| r.len() == 2822).ok_or("list must contain 2822 records")?;
    let mut identifiers = BTreeSet::new();
    let mut results = Vec::new();
    for (index, record) in records.iter().enumerate() {
        let position = index + 1;
        let result = check(record, &mut identifiers, position)
            .map_err(|error| format!("record at list position {position}: {error}"))?;
        results.push(result);
    }
    let mut graphs = String::new();
    let mut lines = String::new();
    for result in &results {
        graphs += &(shared::json::ascii(result)? + "\n");
        let verdict = Verdict {
            position: result.position,
            identifier: &result.identifier,
            stages_passed: result.stages_passed,
        };
        lines += &(shared::json::ascii(&verdict)? + "\n");
    }
    std::fs::write(completions, graphs).map_err(|e| format!("{completions}: {e}"))?;
    std::fs::write(verdicts, lines).map_err(|e| format!("{verdicts}: {e}"))?;
    println!("PASS 2822 records, all four structural stages");
    println!("Separate maxima: {}", tally(records, &results));
    Ok(())
}

/// 1件のレコードについて、定義7.43の4段階に加え、識別番号の重複を検査する。
/// 重複の検査は定義7.44に従い、4段階には含まれない。
fn check(record: &Value, identifiers: &mut BTreeSet<String>, position: usize) -> Result<Completion> {
    let body = stages::read_body(record)?;
    let identifier = record["identifier"].as_str().filter(|s| !s.is_empty() && !identifiers.contains(*s));
    let identifier = identifier.ok_or("invalid or repeated identifier")?.to_string();
    identifiers.insert(identifier.clone());
    let boundary = stages::right_hand_faces(&body)?;
    let ring_size = stages::ring_parameters(&body, &boundary)?;
    let (ring, edges) = stages::complete_ring(&body, &boundary, ring_size)?;
    Ok(Completion { position, identifier, stages_passed: 4, ring, edges })
}

/// 全レコードにおける環付きグラフ、環、本体の頂点数と要求次数それぞれの最大値。
/// 検査項目には含めず、結果として出力する。
fn tally(records: &[Value], results: &[Completion]) -> String {
    let mut maxima = [0usize; 4];
    for (record, result) in records.iter().zip(results) {
        let rows = record["vertices"].as_array().expect("checked in stage 1");
        let degree = rows.iter().filter_map(|row| row["required_degree"].as_i64()).max().unwrap_or(0);
        let values = [rows.len() + result.ring.len(), result.ring.len(), rows.len(), degree as usize];
        for (m, v) in maxima.iter_mut().zip(values) {
            *m = (*m).max(v);
        }
    }
    let names = ["completed_vertices", "ring_vertices", "body_vertices", "required_degree"];
    let fields: Vec<String> = names.iter().zip(maxima).map(|(n, m)| format!("\"{n}\": {m}")).collect();
    format!("{{{}}}", fields.join(", "))
}
