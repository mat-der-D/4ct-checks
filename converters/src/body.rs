//! `U_2822.conf` から本体のレコードのリスト `U_2822-body.json` を作る。
//!
//! レコードの順序を保ち、識別番号は文字列にする。環の頂点番号 `1..=ring` の行を除く。
//! 本体の各行では、元の次数を要求次数とし、隣接リストから環の頂点番号だけを除いて
//! 時計回りの順序を保つ。頂点 `v` の元の行で `w` の次が環の頂点番号となる本体の
//! 有向辺 `(v, w)` のうち、端点の番号の組が最小のものを指定面の目印とする。
//! 該当する有向辺はすべて、指定面の境界ウォーク上になければならない。

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use shared::{Result, require};

const COUNT: usize = 2822;

#[derive(Serialize)]
pub struct Record {
    identifier: String,
    face_marker: [i64; 2],
    vertices: Vec<Row>,
}

#[derive(Serialize)]
struct Row {
    number: i64,
    required_degree: i64,
    clockwise_neighbors: Vec<i64>,
}

/// 入力ファイルの1件分のレコード。環の頂点を除く前の頂点の行をすべて持つ。
struct Source {
    identifier: i64,
    ring: i64,
    rows: Vec<(i64, i64, Vec<i64>)>,
}

fn integers(line: &str) -> Result<Vec<i64>> {
    line.split_whitespace()
        .map(|token| {
            let digits = token.strip_prefix('-').unwrap_or(token);
            require(!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()), || {
                format!("invalid integer line {line:?}")
            })?;
            token.parse().map_err(|_| format!("invalid integer line {line:?}"))
        })
        .collect()
}

fn read_record(lines: &[&str], ordinal: usize) -> Result<Source> {
    let [identifier] = integers(lines[0])?[..] else {
        return Err(format!("invalid identifier line {:?}", lines[0]));
    };
    require(identifier == ordinal as i64, || format!("expected ID {ordinal}, found {identifier}"))?;
    let header = integers(lines.get(1).copied().unwrap_or_default())?;
    let [n, ring, extending, consistent] = header[..] else {
        return Err(format!("invalid header {:?}", lines.get(1)));
    };
    require(3 <= ring && ring < n && extending >= 0 && consistent >= 0, || {
        format!("invalid header {:?}", lines[1])
    })?;
    let n_rows = n as usize;
    require(lines.len() >= n_rows + 4 && integers(lines[2])? == [0], || {
        "expected empty contract, full vertex rows and coordinates".into()
    })?;
    let mut rows = Vec::new();
    for line in &lines[3..n_rows + 3] {
        let values = integers(line)?;
        let [vertex, degree, ref neighbours @ ..] = values[..] else {
            return Err(format!("invalid vertex row {line:?}"));
        };
        require(degree == neighbours.len() as i64 && neighbours.iter().all(|w| (1..=n).contains(w)), || {
            format!("vertex {vertex}: invalid full degree or neighbor range")
        })?;
        rows.push((vertex, degree, neighbours.to_vec()));
    }
    let numbers: BTreeSet<i64> = rows.iter().map(|row| row.0).collect();
    require(numbers.iter().copied().eq(1..=n), || "expected each source vertex label exactly once".into())?;
    let mut coordinates = 0;
    for line in &lines[n_rows + 3..] {
        coordinates += integers(line)?.len();
    }
    require(coordinates == n_rows, || format!("expected {n} coordinates, found {coordinates}"))?;
    Ok(Source { identifier, ring, rows })
}

fn project(source: Source) -> Result<Record> {
    let ring = source.ring;
    let mut rows = Vec::new();
    let mut gaps = Vec::new();
    for (vertex, degree, full) in source.rows {
        if vertex <= ring {
            continue;
        }
        let body: Vec<i64> = full.iter().copied().filter(|&w| w > ring).collect();
        require(!body.is_empty(), || format!("vertex {vertex}: missing body anchor"))?;
        for (i, &w) in full.iter().enumerate() {
            if w > ring && full[(i + 1) % full.len()] <= ring {
                gaps.push((vertex, w));
            }
        }
        rows.push(Row { number: vertex, required_degree: degree, clockwise_neighbors: body });
    }
    let marker = *gaps.iter().min().ok_or("no source ring gap")?;
    let clockwise: BTreeMap<i64, Vec<i64>> =
        rows.iter().map(|row| (row.number, row.clockwise_neighbors.clone())).collect();
    let successor = shared::plane::successors(&clockwise);
    let mut orbit = BTreeSet::new();
    let mut dart = marker;
    while orbit.insert(dart) {
        dart = *successor.get(&dart).ok_or_else(|| format!("marker orbit has no successor at {dart:?}"))?;
    }
    let outside: Vec<_> = gaps.iter().filter(|gap| !orbit.contains(gap)).collect();
    require(dart == marker && outside.is_empty(), || {
        format!("marker {marker:?}: inconsistent gaps {outside:?}")
    })?;
    Ok(Record {
        identifier: source.identifier.to_string(),
        face_marker: [marker.0, marker.1],
        vertices: rows,
    })
}

/// ファイルを空行でレコードに分け、それぞれから本体のレコードを作る。
pub fn convert(text: &str) -> Result<Vec<Record>> {
    let mut blocks: Vec<Vec<&str>> = vec![Vec::new()];
    for line in text.trim().lines() {
        if line.trim_matches([' ', '\t']).is_empty() {
            if !blocks.last().unwrap().is_empty() {
                blocks.push(Vec::new());
            }
        } else {
            blocks.last_mut().unwrap().push(line);
        }
    }
    require(blocks.len() == COUNT, || format!("expected {COUNT} records, got {}", blocks.len()))?;
    blocks.iter().enumerate().map(|(i, block)| project(read_record(block, i + 1)?)).collect()
}

/// レコードを整形用の空白を入れずに1行のJSONにする。
pub fn render(records: &[Record]) -> Result<String> {
    Ok(serde_json::to_string(records).map_err(|e| e.to_string())? + "\n")
}
