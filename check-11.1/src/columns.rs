//! 検査では、要求次数が確定していないスポークごとに両ハットを結ぶ辺を
//! カートホイールから除いて骨格を作り、すべての列を求め直す。
//! 表と照合し（項目(1)）、両ハットの条件（項目(2)）とカートホイール `W0`（項目(3)）を確かめる。
//!
//! - 項目(1)：[`expected_columns`] と `Derivation::walk` でレコードに定義11.24を適用し、
//!   [`check_table`] で表と照合する。
//! - 項目(2)：`check_both_hats` で両ハットの条件（定義11.30）を確かめる。
//! - 項目(3)：カートホイール `W0`（定義11.32）と定義10.8の条件(3)、(4)は
//!   `representative` と `check_image` で扱う。
//!
//! 名前の番号付けは [`cartwheel_rotations`] に従う。
//! ハブ `v` は `0`、スポーク `u_i` は `i`、ハット `h_i` は `d + i`、
//! 扇頂点 `w_{i,j}` は `(j + 1) d + i`。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use shared::plane::{cyclic, face_walks};
use shared::rules::{Rule, Sign};
use shared::{Result, require};

use crate::table::{Column, sign_text, signed_rules};

type Interval = (i64, Option<i64>);
type Clockwise = BTreeMap<i64, Vec<i64>>;

fn reject(item: &str, detail: impl std::fmt::Display) -> String {
    format!("{item}: {detail}")
}

fn allows((low, high): Interval, degree: i64) -> bool {
    degree >= low && high.is_none_or(|h| degree <= h)
}

/// 与えられたスポークの次数で定まる定義9.7のグラフの時計回りの巡回順序。
/// 表9.1の各行に従い、`v: (u_1, ..., u_d)`、
/// `u_i: (v, u_{i-1}, h_{i-1}, w_{i,1}, ..., w_{i,k_i-5}, h_i, u_{i+1})` とする。
/// 閉路 `C2` 上の頂点では、閉路上の直前と直後の頂点に続けて隣接するスポークを並べる。
/// 番号はハブが `0`、スポークが `1..=d`、ハットが `d + i`、
/// 扇頂点 `w_{i,j}` が `(j + 1) d + i`（`block >= 2` で `block * d + i`）。
pub fn cartwheel_rotations(spoke_degrees: &[i64]) -> Clockwise {
    let d = spoke_degrees.len() as i64;
    let mut clockwise = Clockwise::from([(0, (1..=d).collect())]);
    let mut outer = Vec::new();
    for (i, &degree) in (1i64..).zip(spoke_degrees) {
        let previous = (i - 2).rem_euclid(d) + 1;
        let following = i % d + 1;
        let fans: Vec<i64> = (2..degree - 3).map(|block| block * d + i).collect();
        outer.extend(&fans);
        outer.push(d + i);
        let mut row = vec![0, previous, d + previous];
        row.extend(fans);
        row.extend([d + i, following]);
        clockwise.insert(i, row);
    }
    let n = outer.len();
    for (index, &vertex) in outer.iter().enumerate() {
        let (prior, following) = (outer[(index + n - 1) % n], outer[(index + 1) % n]);
        let i = (vertex - 1).rem_euclid(d) + 1;
        let row =
            if vertex <= 2 * d { vec![prior, following, i % d + 1, i] } else { vec![prior, following, i] };
        clockwise.insert(vertex, row);
    }
    clockwise
}

/// 各有向辺の右側の三辺面の第3の頂点。
fn right_triangles(clockwise: &Clockwise) -> Result<BTreeMap<(i64, i64), i64>> {
    let mut triangles = BTreeMap::new();
    for face in face_walks(clockwise, &[])? {
        if let [a, b, c] = face[..] {
            triangles.insert((a, b), c);
            triangles.insert((b, c), a);
            triangles.insert((c, a), b);
        }
    }
    Ok(triangles)
}

/// スポークから確定した次数への対応 `fixed` を使って定義11.24の(2)の骨格を作り、
/// 各有向辺の右側の三辺面の第3の頂点で表す。
/// 要求次数が確定していないスポークの次数を `5` としたカートホイールを作り、
/// そのスポークの両ハットを結ぶ辺を除く。次数 `5` のスポークには扇頂点がなく、
/// 11.1節のとおり、扇は辺 `h_{i-1} h_i` と三辺面 `(u_i, h_{i-1}, h_i)` だけなので、
/// その辺を除くとちょうど扇が除かれる。
fn skeleton_triangles(d: i64, fixed: &BTreeMap<i64, i64>) -> Result<BTreeMap<(i64, i64), i64>> {
    let degrees: Vec<i64> = (1..=d).map(|i| fixed.get(&i).copied().unwrap_or(5)).collect();
    let mut clockwise = cartwheel_rotations(&degrees);
    for i in (1..=d).filter(|i| !fixed.contains_key(i)) {
        let (a, b) = (d + (i - 2).rem_euclid(d) + 1, d + i);
        clockwise.get_mut(&a).expect("hat").retain(|&x| x != b);
        clockwise.get_mut(&b).expect("hat").retain(|&x| x != a);
    }
    right_triangles(&clockwise)
}

#[derive(Default)]
pub struct WalkCounts {
    pub splits: u64,
    pub split_children: u64,
    pub discarded: u64,
    pub cutoffs: u64,
    pub completed: u64,
}

/// 規則の位置と対応先の名前。
type Placed = (i64, i64);

/// 求めた列（たどった位置、名前と要求区間の組、列を分けた記録）。
type Found = (Vec<Placed>, Vec<(i64, i64, Option<i64>)>, Vec<[i64; 2]>);

struct Derivation<'a> {
    d: i64,
    minus: bool,
    order: &'a [i64],
    parents: BTreeMap<i64, (i64, i64)>,
    degrees: &'a BTreeMap<i64, Interval>,
    counts: &'a mut WalkCounts,
    found: Vec<Found>,
}

impl Derivation<'_> {
    /// 三辺面のたどり方で `index` 番目の位置から定義11.24の(2)〜(4)を行う。
    /// `image` は対応が決まった順に並べた位置と名前、`requirements` は名前と要求区間の組
    /// （その時点の列）、`fixed` は要求区間が1つの整数に確定しているスポーク。
    fn walk(
        &mut self,
        index: usize,
        image: Vec<Placed>,
        requirements: Vec<(i64, i64, Option<i64>)>,
        fixed: BTreeMap<i64, i64>,
        splits: Vec<[i64; 2]>,
    ) -> Result<()> {
        let d = self.d;
        // (4) すべての位置の対応先が決まり、列が完成した。
        if index == self.order.len() {
            self.counts.completed += 1;
            self.found.push((image, requirements, splits));
            return Ok(());
        }
        let x = self.order[index];
        let (mut a, mut b) = self.parents[&x];
        if self.minus {
            (a, b) = (b, a);
        }
        let at = |p: i64| image.iter().find(|(q, _)| *q == p).map(|(_, n)| *n).expect("placed");
        let (u, v) = (at(a), at(b));
        // (2) その時点の列から骨格を作る。(3) `u, v` がこの順に続く巡回列を骨格で探す。
        if let Some(&name) = skeleton_triangles(d, &fixed)?.get(&(u, v)) {
            // (3) 見つかった場合、第3の名前がハブの名前か列にある名前なら列を捨てる。
            // ハブの名前は `image` で位置 `0` か `1` に対応するので、同じ検査で両方を扱える。
            if image.iter().any(|(_, n)| *n == name) {
                self.counts.discarded += 1;
                return Ok(());
            }
            // それ以外の名前は位置 `x` の対応先とし、`x` の次数区間と組にする。

            let (lo, hi) = self.degrees[&x];
            let mut next_fixed = fixed;
            if (1..=d).contains(&name) && hi == Some(lo) {
                next_fixed.insert(name, lo);
            }
            let mut next_image = image.clone();
            next_image.push((x, name));
            let mut next_requirements = requirements.clone();
            next_requirements.push((name, lo, hi));
            return self.walk(index + 1, next_image, next_requirements, next_fixed, splits);
        }
        // (3) 見つからず、有向辺が `(u_j, h_{j-1})` または `(h_j, u_j)` で、
        // `u_j` の要求区間が有限で2つ以上の整数を含む場合、整数ごとに1つずつ列を作る。
        for (offset, &(name, lo, hi)) in requirements.iter().enumerate() {
            let on_fan = (u, v) == (name, d + (name - 2).rem_euclid(d) + 1) || (u, v) == (d + name, name);
            let Some(hi) = hi.filter(|&h| (1..=d).contains(&name) && on_fan && lo < h) else { continue };
            self.counts.splits += 1;
            self.counts.split_children += (hi - lo + 1) as u64;
            let pos =
                image.iter().find(|(_, n)| *n == name).map(|(p, _)| *p).expect("a requirement is placed");
            for k in lo..=hi {
                let mut child = requirements.clone();
                child[offset] = (name, k, Some(k));
                let mut more_fixed = fixed.clone();
                more_fixed.insert(name, k);
                let mut more = splits.clone();
                more.push([pos, k]);
                self.walk(index, image.clone(), child, more_fixed, more)?;
            }
            return Ok(());
        }
        // (3) いずれにも当てはまらなければ、その列で手順を打ち切る。
        self.counts.cutoffs += 1;
        Ok(())
    }
}

/// 規則データから求めた列と、ハブの次数が条件を満たすかどうかの判定結果。
pub fn expected_columns(
    rules: &BTreeMap<i64, Rule>,
    counts: &mut WalkCounts,
) -> Result<(Vec<crate::table::Decision>, Vec<Column>)> {
    let (mut decisions, mut expected) = (Vec::new(), Vec::new());
    for d in 5..=11 {
        for (record, signed) in signed_rules() {
            let rule = &rules[&signed.number];
            let intervals: BTreeMap<i64, Interval> =
                rule.degree_intervals.iter().map(|&(p, lo, hi)| (p, (lo, hi))).collect();
            // 流入では規則の終点を、流出では始点をハブに対応させる。
            for (inflow, hub_position, spoke_position) in
                [(true, rule.target, rule.source), (false, rule.source, rule.target)]
            {
                let eligible = allows(intervals[&hub_position], d);
                decisions.push((d, record, inflow, eligible));
                if !eligible {
                    continue;
                }
                let (lo, hi) = intervals[&spoke_position];
                let mut derivation = Derivation {
                    d,
                    minus: signed.sign == Sign::Minus,
                    order: &rule.addition_order,
                    parents: rule.parents.iter().map(|&(x, a, b)| (x, (a, b))).collect(),
                    degrees: &intervals,
                    counts: &mut *counts,
                    found: Vec::new(),
                };
                let fixed = if hi == Some(lo) { BTreeMap::from([(1, lo)]) } else { BTreeMap::new() };
                // 定義11.24の冒頭と補題11.28に従い、位置 `0` と `1` を根の辺の両端に対応させる。
                // ハブに対応する位置は `v`、もう一方は `u_1` とする（このプログラムでの名前の
                // 番号は `0` と `1`）。定義11.24の(1)では `u_1` とその次数区間の組を最初に記す。
                let image = vec![(hub_position, 0), (spoke_position, 1)];
                derivation.walk(0, image, vec![(1, lo, hi)], fixed, Vec::new())?;
                for (image, requirements, splits) in derivation.found {
                    let mut map: Vec<[i64; 2]> = image.iter().map(|&(i, x)| [i, x]).collect();
                    map.sort();
                    expected.push(Column {
                        degree: d,
                        record,
                        signed,
                        inflow,
                        splits,
                        requirements,
                        representative_map: map,
                    });
                }
            }
        }
    }
    Ok((decisions, expected))
}

/// 表の1行の形式。
fn check_format(row: &Value) -> Result<()> {
    let keys = [
        "degree",
        "record",
        "rule",
        "orientation",
        "direction",
        "split",
        "contribution",
        "requirements",
        "representative_map",
    ];
    let fields = row.as_object().filter(|r| r.len() == keys.len() && keys.iter().all(|k| r.contains_key(*k)));
    let fields = fields.ok_or_else(|| reject("format", "unexpected column members"))?;
    let degree = fields["degree"].as_i64().filter(|d| (5..=11).contains(d));
    let ok = degree.is_some()
        && fields["record"].is_i64()
        && fields["rule"].is_i64()
        && fields["contribution"].is_i64()
        && matches!(fields["orientation"].as_str(), Some("+" | "-"))
        && matches!(fields["direction"].as_str(), Some("inflow" | "outflow"));
    require(ok, || reject("format", "bad degree, record/rule number, signs or direction"))?;
    require(fields["requirements"].is_array() && fields["representative_map"].is_array(), || {
        reject("format", "requirements and representative_map must be arrays")
    })
}

/// 項目(2)、(3)で使う、表の1行の名前から要求区間への対応。
/// この行は項目(1)で求め直した列と照合済みである。
/// 計算機検査の枠外のチェックとして、扇頂点はスポークの要求区間が `[k, k]` に確定した
/// 後にだけ記し（系11.27）、扇頂点の添字は `k - 5` 以下とする（定義9.7）。
/// エラーメッセージでは項目番号を `(1)` とする。
fn parse_requirements(degree: i64, requirements: &[Value]) -> Result<BTreeMap<i64, Interval>> {
    let mut intervals = BTreeMap::new();
    for (index, requirement) in (1..).zip(requirements) {
        let row = requirement.as_array().filter(|r| r.len() == 3);
        let row = row.ok_or_else(|| reject("(1)", format!("malformed requirement {index}")))?;
        let position = row[0].as_i64().filter(|&p| p >= 1 && !intervals.contains_key(&p));
        let position = position.ok_or_else(|| reject("(1)", format!("invalid position {}", row[0])))?;
        let low = row[1].as_i64().filter(|&l| l >= 5);
        let high = if row[2].is_null() { Some(None) } else { row[2].as_i64().map(Some) };
        let (Some(low), Some(high)) = (low, high.filter(|h| h.is_none_or(|h| low.is_some_and(|l| l <= h))))
        else {
            return Err(reject("(1)", format!("invalid interval {requirement}")));
        };
        if position > 2 * degree {
            let spoke = (position - 1).rem_euclid(degree) + 1;
            let fan_index = (position - 1).div_euclid(degree) - 1;
            let (earlier_low, earlier_high) = intervals.get(&spoke).copied().unwrap_or((5, None));
            require(
                earlier_high == Some(earlier_low) && 1 <= fan_index && fan_index <= earlier_low - 5,
                || {
                    reject(
                        "(1) fan",
                        format!("fan {position} requires an earlier singleton at spoke {spoke}"),
                    )
                },
            )?;
        }
        intervals.insert(position, (low, high));
    }
    Ok(intervals)
}

/// 項目(2)。両ハットの条件（定義11.30）。
/// スポーク `u_i` の両ハットの名前が列にあれば、`u_i` の名前も列にあり、
/// その要求区間が `[5, 5]` に等しいか `[6, ∞)` に含まれる。要求区間が1つの整数に
/// 確定していれば条件を満たす。そうでなければ、名前が列にあり、要求区間の下端が
/// `6` 以上であればよい。
fn check_both_hats(degree: i64, intervals: &BTreeMap<i64, Interval>, selected: &BTreeSet<i64>) -> Result<()> {
    for i in 1..=degree {
        let (low, high) = intervals.get(&i).copied().unwrap_or((5, None));
        if high == Some(low) {
            continue;
        }
        let previous_hat = degree + (i - 2).rem_euclid(degree) + 1;
        if selected.contains(&previous_hat) && selected.contains(&(degree + i)) {
            require(intervals.contains_key(&i) && low >= 6, || {
                reject(
                    "(2) hats",
                    format!("both hats of unfixed spoke {i}, with no requirement of degree >= 6"),
                )
            })?;
        }
    }
    Ok(())
}

/// 項目(3)。各位置を、対応先の名前が `W0` で指す頂点に写す（補題11.28）。
/// 写像は単射であり、定義10.8の条件(3)（辺の有無が一致）と(4)（各位置で時計回りの
/// 巡回順序が一致し、符号が `-` なら逆順で一致）を満たす。
/// 辺を照合してから巡回順序を比べるので、両方のリストには同じ要素が並ぶ。
fn check_image(rule: &Rule, mapped: &[Value], minus: bool, clockwise: &Clockwise) -> Result<()> {
    let pairs: Option<Vec<(i64, i64)>> = mapped
        .iter()
        .map(|pair| match pair.as_array().map(|p| p.iter().map(Value::as_i64).collect::<Vec<_>>())?[..] {
            [Some(a), Some(b)] => Some((a, b)),
            _ => None,
        })
        .collect();
    let pairs = pairs.ok_or_else(|| reject("(3) image", "malformed representative map"))?;
    let mut vertices = rule.vertices.clone();
    vertices.sort();
    require(pairs.iter().map(|p| p.0).eq(vertices), || {
        reject("(3) image", "map domain must list each rule vertex in increasing order")
    })?;
    let image: BTreeMap<i64, i64> = pairs.iter().copied().collect();
    let selected: BTreeSet<i64> = image.values().copied().collect();
    require(selected.len() == image.len(), || reject("(3) injectivity", "two rule vertices have one image"))?;
    require(selected.iter().all(|x| clockwise.contains_key(x)), || {
        reject("(3) image", "a mapped position is absent in W0")
    })?;
    let edges: BTreeSet<(i64, i64)> = rule.edges.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
    let keys: Vec<i64> = pairs.iter().map(|p| p.0).collect();
    for (k, &a) in keys.iter().enumerate() {
        for &b in &keys[k + 1..] {
            let adjacent = clockwise[&image[&a]].contains(&image[&b]);
            require(edges.contains(&(a.min(b), a.max(b))) == adjacent, || {
                reject("(3) induced", format!("edge/nonedge disagreement for rule positions {a}, {b}"))
            })?;
        }
    }
    for (x, order) in &rule.rotation {
        let mut expected: Vec<i64> = order.iter().map(|y| image[y]).collect();
        if minus {
            expected.reverse();
        }
        let restricted: Vec<i64> =
            clockwise[&image[x]].iter().copied().filter(|y| selected.contains(y)).collect();
        require(cyclic(&restricted) == cyclic(&expected), || {
            reject("(3) rotation", format!("cyclic order disagrees at rule position {x}"))
        })?;
    }
    Ok(())
}

/// 本書の定義どおりに `W0` を作る。ハブの次数を `d` とし、まず各スポーク、次に
/// そのグラフの各ハットと扇頂点の要求次数を決める。
/// 名前が列にあれば要求区間の下端、なければ `5` とする。
/// 項目(3)では辺と時計回りの巡回順序だけを比べるので、巡回順序を返す。
/// `W0` がカートホイールになるよう、ハブの要求次数は `d`、ほかはすべて `5` 以上で、
/// 列にある名前がすべて頂点を指すことを確かめる。
fn representative(d: i64, intervals: &BTreeMap<i64, Interval>) -> Result<Clockwise> {
    let lower = |name: i64| intervals.get(&name).map_or(5, |iv| iv.0);
    let clockwise = cartwheel_rotations(&(1..=d).map(lower).collect::<Vec<_>>());
    let required: BTreeMap<i64, i64> =
        clockwise.keys().map(|&x| (x, if x == 0 { d } else { lower(x) })).collect();
    require(
        intervals.keys().all(|name| required.contains_key(name))
            && required.iter().all(|(&x, &k)| if x == 0 { k == d } else { k >= 5 }),
        || reject("(3) W0", "a listed name is not a vertex of W0, or a required degree is below 5"),
    )?;
    Ok(clockwise)
}

/// 区間付き規則を識別する、ハブの次数、符号付き規則、根の辺の向き、名前と要求区間の組を順に並べた列。
fn column_key(row: &Value) -> String {
    json!([row["degree"], row["rule"], row["orientation"], row["direction"], row["requirements"]]).to_string()
}

/// 表全体に対する項目(1)〜(3)。ハブの次数が条件を満たすかを調べた件数と、
/// 条件を満たした件数を返す。
pub fn check_table(table: &Value, rules: &BTreeMap<i64, Rule>, pin: &Value) -> Result<(usize, usize)> {
    let keys = ["schema_version", "rules", "eligibility", "columns"];
    let ok =
        table.as_object().is_some_and(|t| t.len() == keys.len() && keys.iter().all(|k| t.contains_key(*k)))
            && table["schema_version"].as_i64() == Some(1)
            && table["rules"] == *pin
            && table["columns"].is_array();
    require(ok, || reject("format", "invalid column schema or rule file identity"))?;
    let mut counts = WalkCounts::default();
    let (decisions, expected) = expected_columns(rules, &mut counts)?;
    println!(
        "Walk: splits={}, split_children={}, discarded={}, cutoffs={}, completed={}",
        counts.splits, counts.split_children, counts.discarded, counts.cutoffs, counts.completed
    );
    require(counts.cutoffs == 0, || reject("(1)", "a column walk ended at a cutoff"))?;
    let rows = table["columns"].as_array().expect("checked");
    for row in rows {
        check_format(row)?;
    }
    // ハブの次数が条件を満たすかの判定一覧と列を分けた経過は、検査項目では使わない。
    // 表を作った手順の記録なので、ここで列を求め直したときの記録と一致する必要がある。
    let direction = |inflow: bool| if inflow { "inflow" } else { "outflow" };
    let eligibility: Vec<Value> =
        decisions.iter().map(|&(d, record, inflow, ok)| json!([d, record, direction(inflow), ok])).collect();
    require(table["eligibility"] == Value::Array(eligibility), || {
        reject("format", "eligibility list differs from the derived decisions")
    })?;
    let expected: Vec<Value> = expected.iter().map(Column::to_json).collect();
    let mut actual: BTreeMap<String, usize> = BTreeMap::new();
    let mut wanted: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        *actual.entry(column_key(row)).or_default() += 1;
    }
    for row in &expected {
        *wanted.entry(column_key(row)).or_default() += 1;
    }
    require(actual == wanted && actual.values().all(|&n| n == 1), || {
        reject("(1)", "candidate rows differ from the complete independently derived columns")
    })?;
    let by_key: BTreeMap<String, &Value> = expected.iter().map(|row| (column_key(row), row)).collect();
    for row in rows {
        let expected_row = by_key[&column_key(row)];
        require(
            row["record"] == expected_row["record"]
                && row["contribution"] == expected_row["contribution"]
                && row["split"] == expected_row["split"],
            || reject("format", "signed-rule identifier, contribution or split disagrees with the column"),
        )?;
        require(row["representative_map"] == expected_row["representative_map"], || {
            reject("(3) image", "representative map differs from traced positions")
        })?;
        let d = row["degree"].as_i64().expect("checked");
        let intervals = parse_requirements(d, row["requirements"].as_array().expect("checked"))?;
        let mapped = row["representative_map"].as_array().expect("checked");
        let names: BTreeSet<i64> = mapped.iter().filter_map(|pair| pair[1].as_i64()).collect();
        check_both_hats(d, &intervals, &names)?;
        let w0 = representative(d, &intervals)?;
        let rule = &rules[&row["rule"].as_i64().expect("checked")];
        check_image(rule, mapped, row["orientation"].as_str() == Some(sign_text(Sign::Minus)), &w0)?;
    }
    Ok((decisions.len(), decisions.iter().filter(|row| row.3).count()))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::json;

    use super::{cartwheel_rotations, check_both_hats, parse_requirements};

    /// 各スポーク `u_i` の次数は `k_i`、ハブは `d`、ハットは `4`、扇頂点は `3`（表9.1）。
    #[test]
    fn cartwheel_degrees() {
        let degrees = [5, 7, 6, 5, 8];
        let d = degrees.len() as i64;
        let clockwise = cartwheel_rotations(&degrees);
        assert_eq!(clockwise[&0], vec![1, 2, 3, 4, 5]);
        for (i, &k) in (1..).zip(&degrees) {
            assert_eq!(clockwise[&i].len() as i64, k, "spoke {i}");
            assert_eq!(clockwise[&(d + i)].len(), 4, "hat {i}");
        }
        // 次数 `7` の `u_2` の扇頂点は `w_{2,1} = 2d + 2` と `w_{2,2} = 3d + 2`。
        assert_eq!(clockwise[&2], vec![0, 1, d + 1, 2 * d + 2, 3 * d + 2, d + 2, 3]);
        assert_eq!(clockwise[&(2 * d + 2)].len(), 3);
    }

    /// `d = 5` での定義11.30。列に `u_2` の両ハット `h_1 = 6` と `h_2 = 7` の名前がある。
    #[test]
    fn both_hats() {
        let hats = BTreeSet::from([0, 1, 6, 7]);
        let unlisted = BTreeMap::from([(1, (5, None))]);
        assert!(check_both_hats(5, &unlisted, &hats).is_err());
        for good in [(5, Some(5)), (6, None), (6, Some(7)), (7, Some(7))] {
            let listed = BTreeMap::from([(1, (5, None)), (2, good)]);
            assert!(check_both_hats(5, &listed, &hats).is_ok(), "{good:?}");
        }
        let low = BTreeMap::from([(1, (5, None)), (2, (5, Some(6)))]);
        assert!(check_both_hats(5, &low, &hats).is_err());
    }

    /// `d = 5` での系11.27のチェック。`u_2` の要求区間が `[k, k]`（`k ≥ 6`）に
    /// 確定した後にだけ扇頂点 `w_{2,1}` の名前 `12` を記せる。
    #[test]
    fn fan_vertex_after_its_spoke() {
        let ok = [json!([1, 5, null]), json!([2, 6, 6]), json!([12, 5, null])];
        assert_eq!(parse_requirements(5, &ok).unwrap().len(), 3);
        for spoke in [json!([2, 6, null]), json!([2, 5, 5]), json!([3, 6, 6])] {
            let bad = [json!([1, 5, null]), spoke.clone(), json!([12, 5, null])];
            assert!(parse_requirements(5, &bad).is_err(), "{spoke}");
        }
        assert!(parse_requirements(5, &[json!([1, 5, 4])]).is_err());
        assert!(parse_requirements(5, &[json!([1, 5, null]), json!([1, 6, null])]).is_err());
    }
}
