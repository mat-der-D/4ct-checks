//! 手順(1)。規則のレコードと83個の符号付き規則、および `U` の配置の本体。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;
use shared::plane::{darts, face_walks};
use shared::rules::{Signed, signed_rules};
use shared::{Result, require};

use crate::interval::{Interval, intersect, is_empty};

/// 符号付き規則に必要なレコードの情報。次数区間と三辺面のたどり方。
pub struct Rule {
    pub intervals: BTreeMap<i64, Interval>,
    pub order: Vec<i64>,
    pub parents: BTreeMap<i64, (i64, i64)>,
}

/// ログに出力する規則一覧の情報。検査の対象外。
#[derive(Default)]
pub struct Catalogue {
    pub records: usize,
    pub receiver_all: usize,
    pub receiver_seven: usize,
    pub receiver_other: usize,
    pub nonuniform: usize,
    pub other_distinction: usize,
    pub senders: usize,
}

/// 手順(1)。規則のレコードと、83個の符号付き規則（定義10.11）を用意する。
/// 各規則の次数区間と三辺面のたどり方（定義10.5）はレコードから取る。
/// ログに出力する [`Catalogue`] も返す。
pub fn load_rules(path: &Path) -> Result<(Vec<(Signed, Rule)>, Catalogue)> {
    let records = shared::rules::read(path).map_err(|e| format!("rule input: {e}"))?;
    let mut rules = BTreeMap::new();
    for (&number, record) in &records {
        rules.insert(number, record.tracing()?);
    }
    let catalogue = catalogue(&rules);
    let signed = signed_rules()
        .into_iter()
        .map(|s| {
            let t = &rules[&s.number];
            (s, Rule { intervals: t.intervals.clone(), order: t.order.clone(), parents: t.parents.clone() })
        })
        .collect();
    Ok((signed, catalogue))
}

/// ログ出力専用の [`Catalogue`] の集計値。
fn catalogue(rules: &BTreeMap<i64, shared::rules::Tracing>) -> Catalogue {
    let mut catalogue = Catalogue { records: rules.len(), ..Catalogue::default() };
    for (&number, tracing) in rules {
        for (&i, &(low, high)) in &tracing.intervals {
            if !(high.is_none() && low <= 9 || high.is_some_and(|h| h <= 8)) {
                catalogue.nonuniform += 1;
            }
            let interval = (low, high);
            if is_empty(intersect(interval, (8, Some(8)))) != is_empty(intersect(interval, (9, Some(9))))
                && !((39..=42).contains(&number) && i == 0 && interval == (8, Some(8)))
            {
                catalogue.other_distinction += 1;
            }
        }
        if !is_empty(intersect(tracing.intervals[&0], (9, None))) {
            catalogue.senders += 1;
        }
        match tracing.intervals[&1] {
            (7, Some(7)) => catalogue.receiver_seven += 1,
            (low, None) if low <= 8 => catalogue.receiver_all += 1,
            _ => catalogue.receiver_other += 1,
        }
    }
    catalogue
}

/// `U` の配置の本体。要求次数を行順に保持し、辺と非指定面も保持する。
/// 非指定面はすべて三辺面である。
pub struct Body {
    pub degrees: Vec<(i64, i64)>,
    pub edges: BTreeSet<(i64, i64)>,
    pub triangles: Vec<Vec<i64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    identifier: String,
    face_marker: (i64, i64),
    vertices: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    number: i64,
    required_degree: i64,
    clockwise_neighbors: Vec<i64>,
}

/// 手順(1)。計算機検査7.1 に合格したリスト `U` のレコードから、配置の本体を識別番号ごとに読み込む。
/// 未知のフィールドや頂点番号の重複はエラー。`face_walks` は隣接関係が対称でない
/// 隣接リストをエラーにする。
pub fn load_bodies(path: &Path) -> Result<BTreeMap<String, Body>> {
    let records: Vec<Record> = shared::json::read(path)?;
    let mut bodies = BTreeMap::new();
    for record in records {
        let identifier = record.identifier;
        let rotation: BTreeMap<i64, Vec<i64>> =
            record.vertices.iter().map(|v| (v.number, v.clockwise_neighbors.clone())).collect();
        require(rotation.len() == record.vertices.len(), || {
            format!("U input: repeated vertex number in body {identifier}")
        })?;
        let mut faces = face_walks(&rotation, &[])?;
        let marker = record.face_marker;
        let designated: Vec<usize> =
            (0..faces.len()).filter(|&k| darts(&faces[k]).any(|dart| dart == marker)).collect();
        require(designated.len() == 1 && !bodies.contains_key(&identifier), || {
            format!("U input: invalid body {identifier}")
        })?;
        let walk = faces.remove(designated[0]);
        let mut visits: BTreeMap<i64, usize> = BTreeMap::new();
        for v in &walk {
            *visits.entry(*v).or_default() += 1;
        }
        require(visits.values().all(|&n| n <= 2), || {
            format!("U input: more than two designated corners at a vertex of body {identifier}")
        })?;
        require(faces.iter().all(|f| f.len() == 3 && f.iter().collect::<BTreeSet<_>>().len() == 3), || {
            format!("U input: nontriangular nondesignated face in {identifier}")
        })?;
        let mut edges = BTreeSet::new();
        for (&a, row) in &rotation {
            edges.extend(row.iter().map(|&b| (a.min(b), a.max(b))));
        }
        let degrees = record.vertices.iter().map(|v| (v.number, v.required_degree)).collect();
        bodies.insert(identifier, Body { degrees, edges, triangles: faces });
    }
    require(
        bodies.keys().cloned().collect::<BTreeSet<_>>() == (1..=2822).map(|n| n.to_string()).collect(),
        || "U input: expected exactly one body for each configuration number 1 through 2822".into(),
    )?;
    Ok(bodies)
}
