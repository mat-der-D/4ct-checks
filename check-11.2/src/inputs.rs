//! 用意されたファイルから、検査の入力としてリスト `U` の配置の本体と区間付き規則の表
//! （計算機検査11.1）を読み込む。本体と併せて計算機検査7.1の第4段階の記録も読み込む。
//! 木を作るプログラムの入力は、各次数に対応する Steinberger の資料と公開された選択ファイル。

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;
use std::path::Path;

use serde::Deserialize;
use shared::plane::{darts, face_walks};
use shared::{Result, require};

/// 配置の本体。各頂点の要求次数、隣接頂点のビットマスク、非指定三辺面を保持する。
/// 頂点のインデックスは番号の昇順に振る。
pub struct Body {
    pub degrees: Vec<i64>,
    pub edges: Vec<u64>,
    pub faces: Vec<[usize; 3]>,
}

#[derive(Deserialize)]
struct Record {
    identifier: String,
    face_marker: (i64, i64),
    vertices: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    number: i64,
    required_degree: i64,
    clockwise_neighbors: Vec<i64>,
}

#[derive(Deserialize)]
struct Completion {
    position: usize,
    identifier: String,
    stages_passed: i64,
    edges: Vec<(i64, i64)>,
}

/// リスト `U` の配置の本体。第4段階の記録と照合し、順序が同じで、本体の辺が一致し、
/// 各辺が1回ずつ現れることを確かめる。
pub fn bodies(body: &Path, completions: &Path) -> Result<Vec<Body>> {
    let records: Vec<Record> = shared::json::read(body)?;
    let text = std::fs::read_to_string(completions).map_err(|e| format!("{}: {e}", completions.display()))?;
    let completions: Vec<Completion> = text
        .lines()
        .map(|line| serde_json::from_str(line).map_err(|e| e.to_string()))
        .collect::<Result<_>>()?;
    require(records.len() == 2822 && completions.len() == records.len(), || {
        "body or structure count".into()
    })?;
    records
        .iter()
        .zip(&completions)
        .enumerate()
        .map(|(i, (record, completion))| {
            require(
                (completion.position, completion.identifier.as_str(), completion.stages_passed)
                    == (i + 1, record.identifier.as_str(), 4),
                || "structure order differs".into(),
            )?;
            geometry(record, completion)
        })
        .collect()
}

fn geometry(record: &Record, completion: &Completion) -> Result<Body> {
    // 本体の辺は頂点ごとに1ビットを割り当てた `u64` のマスクで保持する。
    require(record.vertices.len() <= 64, || "a body with more than 64 vertices".into())?;
    let mut rows: Vec<&Row> = record.vertices.iter().collect();
    rows.sort_by_key(|row| row.number);
    let index: BTreeMap<i64, usize> = rows.iter().enumerate().map(|(i, row)| (row.number, i)).collect();
    let rotation: BTreeMap<i64, Vec<i64>> =
        rows.iter().map(|row| (row.number, row.clockwise_neighbors.clone())).collect();
    let faces = face_walks(&rotation, &[])?;
    let marked: Vec<&Vec<i64>> =
        faces.iter().filter(|f| darts(f).any(|dart| dart == record.face_marker)).collect();
    require(marked.len() == 1, || "invalid face marker".into())?;
    let triangles: Vec<&Vec<i64>> = faces.iter().filter(|f| *f != marked[0]).collect();
    require(triangles.iter().all(|f| f.len() == 3 && f.iter().collect::<BTreeSet<_>>().len() == 3), || {
        "invalid non-designated face".into()
    })?;
    let edges: BTreeSet<(i64, i64)> =
        rotation.iter().flat_map(|(&a, row)| row.iter().map(move |&b| (a.min(b), a.max(b)))).collect();
    let mut observed: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for &(a, b) in &completion.edges {
        if index.contains_key(&a) && index.contains_key(&b) {
            *observed.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    require(
        observed.len() == edges.len() && observed.iter().all(|(e, &n)| n == 1 && edges.contains(e)),
        || "body edges differ from the stage-4 record".into(),
    )?;
    Ok(Body {
        degrees: rows.iter().map(|row| row.required_degree).collect(),
        edges: rows
            .iter()
            .map(|row| row.clockwise_neighbors.iter().fold(0u64, |mask, x| mask | 1 << index[x]))
            .collect(),
        faces: triangles.iter().map(|f| [index[&f[0]], index[&f[1]], index[&f[2]]]).collect(),
    })
}

/// 指定したハブの次数に対応する区間付き規則。表の行番号、加える値（流入は `+1`、流出は `-1`）、
/// 名前と要求区間の組 `(name, low, high)` を保持する。
pub struct Column {
    pub number: usize,
    pub contribution: i64,
    pub demands: Vec<(i64, i64, Option<i64>)>,
}

#[derive(Deserialize)]
struct Table {
    columns: Vec<TableRow>,
}

#[derive(Deserialize)]
struct TableRow {
    degree: i64,
    contribution: i64,
    requirements: Vec<(i64, i64, Option<i64>)>,
}

/// ハブの次数 `d` に対応する区間付き規則を読み込む。行番号は表全体で `1` から数える。
pub fn columns(path: &Path, d: i64) -> Result<Vec<Column>> {
    let table: Table = shared::json::read(path)?;
    Ok(table
        .columns
        .into_iter()
        .enumerate()
        .filter(|(_, row)| row.degree == d)
        .map(|(i, row)| Column { number: i + 1, contribution: row.contribution, demands: row.requirements })
        .collect())
}

/// ログに出力する、1列あたりの名前と要求区間の組の最大数と、ハブの次数ごとの区間付き規則の数。
pub fn column_census(path: &Path) -> Result<(usize, BTreeMap<i64, usize>)> {
    let table: Table = shared::json::read(path)?;
    let mut counts = BTreeMap::new();
    for row in &table.columns {
        *counts.entry(row.degree).or_default() += 1;
    }
    Ok((table.columns.iter().map(|row| row.requirements.len()).max().unwrap_or(0), counts))
}

/// Steinberger の資料の1行 `L<depth> <op> ...` が表す命令。
pub enum Instruction {
    /// 分岐。名前と符号付きのしきい値。
    C(i64, i64),
    /// 配置。どの配置を使うかは選択ファイルで指定する。
    R,
    /// 電荷。式ごとに、スポークの添字と上限を組 `(x, y, q)` で表す。
    H(Vec<(i64, i64, i64)>),
    /// 再利用。回転、反転、保存時の深さと行番号。
    S(i64, i64, i64, i64),
}

pub struct CertificateRow {
    pub depth: i64,
    pub instruction: Instruction,
}

fn number(token: &[u8]) -> Option<i64> {
    let digits = token.strip_prefix(b"+").or_else(|| token.strip_prefix(b"-")).unwrap_or(token);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(token).ok()?.parse().ok()
}

fn numbers<const N: usize>(tokens: &[&[u8]], message: &str) -> Result<[i64; N]> {
    let values: Option<Vec<i64>> = tokens.iter().map(|t| number(t)).collect();
    values.and_then(|v| <[i64; N]>::try_from(v).ok()).ok_or_else(|| message.to_string())
}

fn triple(token: &[u8]) -> Option<(i64, i64, i64)> {
    let inner = token.strip_prefix(b"(")?.strip_suffix(b")")?;
    let parts: Vec<&[u8]> = inner.split(|&b| b == b',').collect();
    match parts[..] {
        [x, y, q] => Some((number(x)?, number(y)?, number(q)?)),
        _ => None,
    }
}

/// Steinberger の資料の1行をパースする。
pub fn parse_row(row: &[u8]) -> Result<CertificateRow> {
    let row = row.trim_ascii();
    let fields: Vec<&[u8]> = row.split(|&b| b == b' ' || b == b'\t').filter(|f| !f.is_empty()).collect();
    let level = fields
        .first()
        .and_then(|f| f.strip_prefix(b"L"))
        .filter(|d| !d.is_empty() && d.iter().all(u8::is_ascii_digit));
    let (Some(level), true) = (level, fields.len() >= 2) else {
        return Err("instruction needs an L<nonnegative pending count> prefix".into());
    };
    let depth = number(level).ok_or("instruction needs an L<nonnegative pending count> prefix")?;
    let operands = &fields[2..];
    let instruction = match fields[1] {
        b"C" => {
            let [p, cut] = numbers(operands, "C needs a position and signed threshold")?;
            Instruction::C(p, cut)
        }
        b"R" => {
            require(operands.is_empty(), || "R has no certificate-supplied configuration or image".into())?;
            Instruction::R
        }
        b"H" => {
            let triples: Option<Vec<_>> = operands.iter().map(|t| triple(t)).collect();
            let triples =
                triples.filter(|t| !t.is_empty()).ok_or("H needs one or more integer triples (x,y,q)")?;
            Instruction::H(triples)
        }
        b"S" => {
            let [a, b, c, e] = numbers(operands, "S needs rotation, reflection, save depth and save line")?;
            Instruction::S(a, b, c, e)
        }
        _ => return Err("expected instruction C, R, H or S".into()),
    };
    Ok(CertificateRow { depth, instruction })
}

/// Steinberger の資料 `p<d>_2822` の `Degree <d>` から `Q.E.D.` までの間にある行。
pub fn certificate(path: &Path, d: i64) -> Result<Vec<CertificateRow>> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut rows: Vec<&[u8]> = Vec::new();
    let mut rest = &bytes[..];
    while !rest.is_empty() {
        let end = rest.iter().position(|&b| b == b'\n' || b == b'\r').unwrap_or(rest.len());
        rows.push(&rest[..end]);
        let skip = match &rest[end..] {
            [b'\r', b'\n', ..] => 2,
            [] => 0,
            _ => 1,
        };
        rest = &rest[end + skip..];
    }
    require(
        rows.len() >= 2 && rows[0] == format!("Degree {d}").as_bytes() && *rows.last().unwrap() == b"Q.E.D.",
        || "invalid certificate envelope".into(),
    )?;
    rows[1..rows.len() - 1].iter().map(|row| parse_row(row)).collect()
}

/// 選択ファイルの1イベント。後続イベントの対応先（`row`、`triple`）、
/// 類型に対して選んだ配置（`R`）、または上限の示し方
/// （`upper`、`empty`、`contradiction`、`fallback`、`split`）。
pub enum Event {
    Row(i64),
    Triple(i64, i64),
    R { body: i64, image: Vec<i64>, minus: bool, refinements: Vec<i64> },
    Upper,
    Empty,
    Contradiction,
    Fallback,
    Split(i64, i64),
}

/// 選択ファイルのイベントを必要に応じて読み込む。
pub struct Choices {
    lines: std::io::Lines<std::io::BufReader<flate2::read::MultiGzDecoder<std::fs::File>>>,
}

impl Choices {
    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let reader = std::io::BufReader::new(flate2::read::MultiGzDecoder::new(file));
        Ok(Choices { lines: reader.lines() })
    }

    pub fn next_event(&mut self) -> Result<Option<Event>> {
        let Some(line) = self.lines.next() else { return Ok(None) };
        let line = line.map_err(|e| format!("choice file: {e}"))?;
        let value: serde_json::Value =
            serde_json::from_str(&line).map_err(|e| format!("choice file: {e}"))?;
        let bad = || format!("invalid choice event {line}");
        let items = value.as_array().ok_or_else(bad)?;
        let int = |k: usize| items.get(k).and_then(serde_json::Value::as_i64).ok_or_else(bad);
        let ints = |k: usize| -> Result<Vec<i64>> {
            let list = items.get(k).and_then(serde_json::Value::as_array).ok_or_else(bad)?;
            list.iter().map(|v| v.as_i64().ok_or_else(bad)).collect()
        };
        let arity = |n: usize| require(items.len() == n, bad);
        Ok(Some(match items.first().and_then(serde_json::Value::as_str).ok_or_else(bad)? {
            "row" => {
                arity(2)?;
                Event::Row(int(1)?)
            }
            "triple" => {
                arity(3)?;
                Event::Triple(int(1)?, int(2)?)
            }
            "R" => {
                arity(6)?;
                let (labels, image) = (ints(2)?, ints(3)?);
                require(labels.len() == image.len(), || "unequal label and image lengths".into())?;
                let minus = match items[4].as_str() {
                    Some("+") => false,
                    Some("-") => true,
                    _ => return Err(bad()),
                };
                Event::R { body: int(1)?, image, minus, refinements: ints(5)? }
            }
            "upper" => arity(1).map(|()| Event::Upper)?,
            "empty" => arity(1).map(|()| Event::Empty)?,
            "contradiction" => arity(1).map(|()| Event::Contradiction)?,
            "fallback" => arity(1).map(|()| Event::Fallback)?,
            "split" => {
                arity(3)?;
                Event::Split(int(1)?, int(2)?)
            }
            _ => return Err(bad()),
        }))
    }
}
