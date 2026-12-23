//! 中間データ `l42_rules.json` から本書の規則データ `l42_rules_ch10.json`
//! （スキーマ3）を作る。規則ごとに1件のレコードを作り、位置番号、辺、時計回りの
//! 巡回順序、各面の境界ウォーク（指定面のものを最後に置く）、次数区間、移送量、三辺面のたどり方
//! （位置の順序と親）を記録する。規則4（位置3）と規則10（位置2）は、
//! その位置の次数が5のレコードと6のレコードを1件にまとめ、次数区間を `[5, 6]` とする。
//!
//! `Old`、`OldBasic`、`OldOriented`、`OldRule` は、[`crate::l42::catalogue`] が出力する
//! 中間データを表す。位置番号、辺、時計回りの巡回順序、各面の境界ウォーク、次数区間（`[5, 6]` に
//! まとめたものを含む）、移送量は中間データから転記する。ここでは三辺面の
//! たどり方（位置の順序と親）を求め、指定面の境界ウォークをその列の末尾に置く。入力は
//! [`PIN_SHA256`] で固定しているため、ハッシュ照合後の整合性検査はこの入力では
//! 必ず通る。これらの検査は、中間データが満たす条件を示している。`join_basic_records` は
//! 次数区間を再び結合して照合する。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use shared::{Result, require};

pub const PIN_SHA256: &str = "fd30057bf36f524d2180b61171ac67c52c3a89791e28d54a1cee449211992db8";

type Interval = (i64, Option<i64>);

#[derive(Deserialize)]
struct Old {
    schema_version: i64,
    source_vertex: i64,
    target_vertex: i64,
    position_parents: Vec<(i64, i64, i64)>,
    basic_records: Vec<OldBasic>,
    oriented_records: Vec<OldOriented>,
    rules: Vec<OldRule>,
}

#[derive(Deserialize)]
struct OldBasic {
    number: i64,
    rule: i64,
    degree_codes: Vec<(i64, i64)>,
    position_order: Vec<i64>,
    mirror_record: Option<i64>,
}

#[derive(Deserialize, PartialEq)]
struct OldOriented {
    number: i64,
    basic_record: i64,
    rule: i64,
    orientation: i64,
}

#[derive(Deserialize)]
struct OldRule {
    number: i64,
    basic_records: Vec<i64>,
    oriented_records: Vec<i64>,
    vertices: Vec<i64>,
    edges: Vec<[i64; 2]>,
    rotation: Vec<(i64, Vec<i64>)>,
    faces: Vec<Vec<i64>>,
    outer_boundary: Vec<i64>,
    degree_intervals: Vec<(i64, i64, Option<i64>)>,
    charge: [i64; 2],
}

#[derive(Serialize)]
pub struct RuleData {
    schema_version: i64,
    rules: Vec<Rule>,
}

#[derive(Serialize)]
struct Rule {
    number: i64,
    vertices: Vec<i64>,
    source: i64,
    target: i64,
    edges: Vec<[i64; 2]>,
    rotation: Vec<(i64, Vec<i64>)>,
    faces: Vec<Vec<i64>>,
    designated_face: Vec<i64>,
    degree_intervals: Vec<(i64, i64, Option<i64>)>,
    charge: [i64; 2],
    addition_order: Vec<i64>,
    parents: Vec<[i64; 3]>,
}

fn decode_interval(code: i64) -> Interval {
    if code < 10 {
        return (code, Some(code));
    }
    let (lower, upper) = (code.div_euclid(10), code.rem_euclid(10));
    (lower, (upper != 9).then_some(upper))
}

/// 規則の三辺面のたどり方における位置の順序と親、および中間データの基本レコード。
type Joined<'a> = (Vec<i64>, Vec<[i64; 3]>, Vec<&'a OldBasic>);

/// 規則の基本レコードに共通する位置の順序と親を求め、基本レコードの次数区間を
/// 規則の次数区間と照合する。規則4と規則10のレコードは次数5と6に分かれている。
fn join_basic_records<'a>(
    rule: &OldRule,
    old_basics: &'a BTreeMap<i64, &'a OldBasic>,
    parent_by_position: &BTreeMap<i64, (i64, i64)>,
    roots: (i64, i64),
) -> Result<Joined<'a>> {
    let number = rule.number;
    let split = match number {
        4 => Some(3),
        10 => Some(2),
        _ => None,
    };
    let variants: Vec<&OldBasic> = rule
        .basic_records
        .iter()
        .map(|key| {
            old_basics.get(key).copied().ok_or_else(|| format!("rule {number}: unknown basic record {key}"))
        })
        .collect::<Result<_>>()?;
    require(variants.len() == if split.is_some() { 2 } else { 1 }, || {
        format!("rule {number}: unexpected number of basic records")
    })?;
    let normalized: BTreeMap<i64, Interval> =
        rule.degree_intervals.iter().map(|&(p, lo, hi)| (p, (lo, hi))).collect();
    let vertices: BTreeSet<i64> = rule.vertices.iter().copied().collect();
    let (mut orders, mut parent_tables, mut intervals) = (Vec::new(), Vec::new(), Vec::new());
    for variant in &variants {
        let context = format!("rule {number}, basic record {}", variant.number);
        require(variant.rule == number, || format!("{context}: rule backlink differs"))?;
        let order = &variant.position_order;
        let parents: Vec<[i64; 3]> = order
            .iter()
            .map(|p| {
                let (u, v) = parent_by_position.get(p).ok_or_else(|| {
                    format!("{context}: an addition position is missing from the parent table")
                })?;
                Ok([*p, *u, *v])
            })
            .collect::<Result<_>>()?;
        let decoded: BTreeMap<i64, Interval> =
            variant.degree_codes.iter().map(|&(p, code)| (p, decode_interval(code))).collect();
        require(decoded.len() == variant.degree_codes.len() && decoded.keys().eq(normalized.keys()), || {
            format!("{context}: inconsistent degree interval positions")
        })?;
        let all: Vec<i64> = [roots.0, roots.1].into_iter().chain(order.iter().copied()).collect();
        let set: BTreeSet<i64> = all.iter().copied().collect();
        require(
            all.len() == normalized.len() && set.iter().eq(normalized.keys()) && set == vertices,
            || format!("{context}: inconsistent position sets"),
        )?;
        orders.push(order.clone());
        parent_tables.push(parents);
        intervals.push(decoded);
    }
    let merged = match split {
        Some(position) => {
            require(orders[0] == orders[1] && parent_tables[0] == parent_tables[1], || {
                format!("rule {number}: split records disagree on addition order or parents")
            })?;
            let (first, second) = (&intervals[0], &intervals[1]);
            let differences: BTreeSet<i64> =
                first.keys().copied().filter(|p| first[p] != second[p]).collect();
            let pair = BTreeSet::from([first[&position], second[&position]]);
            require(
                differences == BTreeSet::from([position])
                    && pair == BTreeSet::from([(5, Some(5)), (6, Some(6))]),
                || format!("rule {number}: split records are not a 5/6 partition at position {position}"),
            )?;
            let mut merged = first.clone();
            merged.insert(position, (5, Some(6)));
            merged
        }
        None => intervals.remove(0),
    };
    require(merged == normalized, || format!("rule {number}: basic intervals disagree with the rule"))?;
    Ok((orders.swap_remove(0), parent_tables.swap_remove(0), variants))
}

/// 中間データを固定ハッシュと照合して読み込み、規則データを作る。
pub fn derive(bytes: &[u8]) -> Result<RuleData> {
    let digest = shared::evidence::hex_digest(bytes);
    require(digest == PIN_SHA256, || format!("input SHA-256 {digest}, expected {PIN_SHA256}"))?;
    let old: Old = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    require(old.schema_version == 1, || "expected schema version 1".into())?;
    let roots = (old.source_vertex, old.target_vertex);
    let parent_by_position: BTreeMap<i64, (i64, i64)> =
        old.position_parents.iter().map(|&(p, u, v)| (p, (u, v))).collect();
    let old_basics: BTreeMap<i64, &OldBasic> = old.basic_records.iter().map(|r| (r.number, r)).collect();
    let old_oriented: BTreeMap<i64, &OldOriented> =
        old.oriented_records.iter().map(|r| (r.number, r)).collect();
    require(parent_by_position.len() == old.position_parents.len(), || "duplicate parent rows".into())?;
    require(old_basics.len() == old.basic_records.len() && old_basics.len() == 44, || {
        "expected 44 basic records".into()
    })?;
    require(old_oriented.len() == old.oriented_records.len() && old_oriented.len() == 87, || {
        "expected 87 oriented records".into()
    })?;
    let mut old_rules: Vec<&OldRule> = old.rules.iter().collect();
    old_rules.sort_by_key(|rule| rule.number);
    require(old_rules.iter().map(|r| r.number).eq(1..=42), || "expected rules 1 through 42".into())?;

    let mut rules = Vec::new();
    let (mut used_basics, mut used_oriented) = (Vec::new(), Vec::new());
    for old_rule in old_rules {
        let number = old_rule.number;
        let (order, parents, variants) =
            join_basic_records(old_rule, &old_basics, &parent_by_position, roots)?;
        let designated = old_rule.outer_boundary.clone();
        let mut faces = old_rule.faces.clone();
        faces.push(designated.clone());
        // 三辺面のたどり方（`order`、`parents`）と、指定面を末尾に加えた `faces` のほかは、中間データから転記する。
        rules.push(Rule {
            number,
            vertices: old_rule.vertices.clone(),
            source: roots.0,
            target: roots.1,
            edges: old_rule.edges.clone(),
            rotation: old_rule.rotation.clone(),
            faces,
            designated_face: designated,
            degree_intervals: old_rule.degree_intervals.clone(),
            charge: old_rule.charge,
            addition_order: order,
            parents,
        });

        // 入力の中間データから規則への逆参照が、この規則の記載と一致することを確かめる。
        let mut oriented_ids = Vec::new();
        for variant in variants {
            let basic = variant.number;
            used_basics.push(basic);
            let mut signs = Vec::new();
            for (id, sign) in [(Some(basic), 1), (variant.mirror_record, -1)] {
                let Some(id) = id else { continue };
                let expected =
                    OldOriented { number: id, basic_record: basic, rule: number, orientation: sign };
                require(old_oriented.get(&id).is_some_and(|o| **o == expected), || {
                    format!("rule {number}: inconsistent oriented record {id}")
                })?;
                oriented_ids.push(id);
                signs.push(sign);
            }
            require(signs == if number == 39 { vec![1] } else { vec![1, -1] }, || {
                format!("rule {number}: unexpected signs on basic record {basic}")
            })?;
        }
        require(oriented_ids == old_rule.oriented_records, || {
            format!("rule {number}: oriented record backlinks differ")
        })?;
        used_oriented.extend(oriented_ids);
    }
    used_basics.sort();
    used_oriented.sort();
    require(used_basics.iter().eq(old_basics.keys()), || "basic records not joined exactly once".into())?;
    require(used_oriented.iter().eq(old_oriented.keys()), || {
        "oriented records not joined exactly once".into()
    })?;
    Ok(RuleData { schema_version: 3, rules })
}

/// スペース2個でインデントし、末尾に改行を付ける。`derived.sha256` のハッシュは
/// このバイト列に対するもの。
pub fn render(data: &RuleData) -> Result<String> {
    Ok(serde_json::to_string_pretty(data).map_err(|e| e.to_string())? + "\n")
}
