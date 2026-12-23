//! 1つの類型の木に対する手順(2)〜(6)。符号付き規則をたどり（手順(3)）、
//! 木の分岐をたどる（手順(2)）。木の末端ごとにグループと上限（手順(4)）、
//! 部分集合と配置の指定（手順(5)）、各配置との対応（手順(6)）を検査する。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use shared::plane::cyclic;
use shared::rules::{Sign, Signed};
use shared::{Result, require};

use crate::figure::{Figure, Name};
use crate::inputs::{Body, Rule};
use crate::interval::{ALL_DEGREES, Interval, intersect, is_empty};

/// 類型（定義10.28）。名前ごとに次数区間を持つ。
pub type Case = BTreeMap<Name, Interval>;
/// 符号付き規則が各位置の対応先の名前に与える次数区間。
pub type Demand = BTreeMap<Name, Interval>;

/// ログに出力する集計項目の名前。以下の定数は各項目のインデックス。
pub const METRICS: [&str; 9] =
    ["figures", "walks", "splits", "leaves", "empty", "groups", "subsets", "clashes", "comparisons"];
/// 周辺図の数。木1つにつき1個。
pub const FIGURES: usize = 0;
/// 根の辺の両端の次数に合い、手順(3)でたどる符号付き規則の数。
pub const WALKS: usize = 1;
/// 分岐の回数。
pub const SPLITS: usize = 2;
/// 木の末端（定義10.33）の数。
pub const LEAVES: usize = 3;
/// 空の次数区間を含む木の末端の類型の数。
pub const EMPTY: usize = 4;
/// 木の末端の類型での符号付き規則のグループの数。
pub const GROUPS: usize = 5;
/// グループから選ぶ `b + 1` 個の符号付き規則の部分集合の数。
pub const SUBSETS: usize = 6;
/// 次数区間の共通部分が空になる名前がある部分集合の数。
pub const CLASHES: usize = 7;
/// 配置の照合回数。次数区間の共通部分がどの名前でも空にならない部分集合ごとに、
/// 指定された配置との対応を1回照合する。
pub const COMPARISONS: usize = 8;

/// [`METRICS`] の順に並べた集計値。
pub type Counts = [u64; METRICS.len()];

/// 木の末端（定義10.33）の頂点、その類型で残る符号付き規則、集計値。
pub struct Leaf {
    pub index: usize,
    pub survivors: Vec<Signed>,
    pub counts: Counts,
}

fn fail(context: &str, detail: impl std::fmt::Display) -> String {
    format!("{context}: {detail}")
}

/// 符号付き規則1つに対する手順(3)。位置 0、1 の対応先は順に `u_1`、`v`。
/// 残りの各位置は、親 `(U, V)` の対応先を結ぶ有向辺の右側にある、選んだ三辺面の
/// 第3の頂点に対応する。有向辺は符号 `+` なら `U -> V`、`-` なら `V -> U` に従う。
fn trace(figure: &Figure, signed: Signed, rule: &Rule, context: &str) -> Result<BTreeMap<i64, Name>> {
    let mut images = BTreeMap::from([(0, "u_1".to_string()), (1, "v".to_string())]);
    for i in &rule.order {
        let (mut a, mut b) = rule.parents[i];
        if signed.sign == Sign::Minus {
            (a, b) = (b, a);
        }
        let dart = (images[&a].clone(), images[&b].clone());
        let x = figure.tau.get(&dart).ok_or_else(|| {
            fail(context, format!("{signed} position {i} unresolved at ('{}', '{}')", dart.0, dart.1))
        })?;
        images.insert(*i, x.clone());
    }
    require(images.keys().eq(rule.intervals.keys()), || {
        fail(context, format!("{signed} has unresolved positions"))
    })?;
    Ok(images)
}

/// 根の辺 `u_1 -> v` で両端の次数に合う符号付き規則と、それぞれが各名前に与える
/// 次数区間（計算機検査10.2の手順(3)）。両端には代表での値を使う（定義10.15、定義10.23）。
/// `u_1` には送り手の次数区間、ハブには次数 8 を使う。
/// 命題10.25より、この周辺図に対応するハブの次数が 8 以上のカートホイールでは、
/// 代表で使う名前が周辺埋め込みで選ぶ頂点を指し、名前で表した周辺埋め込みは
/// 代表のものと一致する。
/// また、命題10.16より、ハブの次数が 8 以上のどの値でも、両端の次数に合う
/// 符号付き規則は同じである。
pub fn trace_demands(
    figure: &Figure,
    rules: &[(Signed, Rule)],
    context: &str,
) -> Result<Vec<(Signed, Demand)>> {
    let mut result = Vec::new();
    for (signed, rule) in rules {
        let ends = [(0, figure.initial["u_1"]), (1, (8, Some(8)))];
        if ends.iter().any(|&(i, degree)| is_empty(intersect(degree, rule.intervals[&i]))) {
            continue;
        }
        let mut demand = Demand::new();
        for (i, x) in trace(figure, *signed, rule, context)? {
            let current = demand.get(&x).copied().unwrap_or(ALL_DEGREES);
            demand.insert(x, intersect(current, rule.intervals[&i]));
        }
        result.push((*signed, demand));
    }
    Ok(result)
}

/// 符号付き規則の次数区間との共通部分で狭めた類型。空の区間ができれば `None`。
fn narrow<'a>(case: &Case, demands: impl IntoIterator<Item = &'a Demand>) -> Option<Case> {
    let mut result = case.clone();
    for demand in demands {
        for (x, &interval) in demand {
            let current = result.get(x).copied().unwrap_or(ALL_DEGREES);
            result.insert(x.clone(), intersect(current, interval));
        }
    }
    (!result.values().any(|&i| is_empty(i))).then_some(result)
}

/// 手順(6)。配置の本体の頂点と名前の対応（検査でいう `witness`）を照合する。
/// 対応先の名前は相異なり、その次数区間は要求次数だけを含む。辺の有無は一致し、
/// すべての非指定三辺面で共通の向きの符号が取れる（命題10.36）。
fn witness_error(figure: &Figure, body: &Body, images: &BTreeMap<i64, Name>, case: &Case) -> Option<String> {
    if !images.values().all(|x| figure.names.contains(x)) {
        return Some("witness image is outside the figure".into());
    }
    // 命題10.36(1)。
    if images.values().collect::<BTreeSet<_>>().len() != images.len() {
        return Some("witness images are not distinct".into());
    }
    // 命題10.36(2)。`case` は、手順(5)で部分集合の符号付き規則と木の末端の類型の
    // 次数区間の共通部分を、名前ごとに取って得た類型。
    for &(a, degree) in &body.degrees {
        let x = &images[&a];
        if case.get(x) != Some(&(degree, Some(degree))) {
            return Some(format!("witness label {a} at {x} does not have required degree {degree}"));
        }
    }
    // 命題10.36(3)。
    for (k, &(a, _)) in body.degrees.iter().enumerate() {
        for &(b, _) in &body.degrees[k + 1..] {
            let (x, y) = (&images[&a], &images[&b]);
            let image_edge = if x < y { (x.clone(), y.clone()) } else { (y.clone(), x.clone()) };
            if body.edges.contains(&(a.min(b), a.max(b))) != figure.edges.contains(&image_edge) {
                return Some(format!("witness pair {a},{b} disagrees on edge or nonedge"));
            }
        }
    }
    // 命題10.36(4)。
    let walks: Vec<Vec<Name>> =
        body.triangles.iter().map(|face| face.iter().map(|x| images[x].clone()).collect()).collect();
    let matches = |reverse: bool| {
        walks.iter().all(|walk| {
            let mut walk = walk.clone();
            if reverse {
                walk.reverse();
            }
            figure.triangles.contains(&cyclic(&walk))
        })
    };
    if matches(false) || matches(true) {
        None
    } else {
        Some("witness faces have no single common sign".into())
    }
}

fn subset_text(subset: &[Signed]) -> String {
    let items: Vec<String> = subset.iter().map(|s| format!("'{s}'")).collect();
    if items.len() == 1 { format!("({},)", items[0]) } else { format!("({})", items.join(", ")) }
}

/// JSON文字列が表す符号付き規則。`among` に含まれるものに限る。
fn signed_in(value: &Value, among: &[Signed]) -> Option<Signed> {
    value.as_str().and_then(|s| among.iter().copied().find(|k| k.to_string() == s))
}

/// `items` の `k` 要素からなる部分集合を、インデックスの辞書順に列挙する。
fn combinations<T: Copy>(items: &[T], k: usize) -> Vec<Vec<T>> {
    if k == 0 {
        return vec![Vec::new()];
    }
    let mut result = Vec::new();
    for (i, &first) in items.iter().enumerate() {
        for mut rest in combinations(&items[i + 1..], k - 1) {
            rest.insert(0, first);
            result.push(rest);
        }
    }
    result
}

/// 手順(4)。木の末端のグループごとに、符号付き規則と上限 `b` を読み、配置の指定はまだ読まずに返す。
/// グループが残る符号付き規則 `survivors` を過不足なく分け、上限の和が5以下であることを確かめる。
fn read_groups<'a>(
    groups: &'a Value,
    survivors: &[Signed],
    context: &str,
) -> Result<Vec<(Vec<Signed>, usize, &'a Value)>> {
    let groups = groups.as_array().ok_or_else(|| fail(context, "groups must be an array"))?;
    let mut seen = BTreeSet::new();
    let mut total_bound = 0;
    let mut checked = Vec::new();
    for group in groups {
        let fields = group.as_object().filter(|g| g.len() == 3);
        let fields = fields.filter(|g| ["rules", "bound", "witnesses"].iter().all(|k| g.contains_key(*k)));
        let fields = fields.ok_or_else(|| fail(context, "invalid group fields"))?;
        let members: Option<Vec<Signed>> = fields["rules"]
            .as_array()
            .filter(|m| !m.is_empty())
            .and_then(|m| m.iter().map(|k| signed_in(k, survivors)).collect());
        let members =
            members.ok_or_else(|| fail(context, "group contains an invalid or nonsurviving signed rule"))?;
        let distinct: BTreeSet<Signed> = members.iter().copied().collect();
        require(distinct.len() == members.len() && seen.is_disjoint(&distinct), || {
            fail(context, "signed rule occurs in multiple group positions")
        })?;
        seen.extend(distinct);
        let bound = fields["bound"].as_i64().filter(|&b| b >= 0 && b <= members.len() as i64);
        let bound = bound.ok_or_else(|| fail(context, "invalid group bound"))? as usize;
        total_bound += bound;
        checked.push((members, bound, &fields["witnesses"]));
    }
    require(seen.iter().eq(survivors.iter().collect::<BTreeSet<_>>()), || {
        fail(context, "groups do not partition the surviving signed rules")
    })?;
    require(total_bound <= 5, || fail(context, "bounds sum to more than five"))?;
    Ok(checked)
}

/// 手順(5)。1つのグループの配置の指定の行を、部分集合（`b + 1` 個の符号付き規則を
/// `Signed` の順序で並べたもの）ごとに読む。同じ部分集合の行が2つあればエラー。
fn witness_rows<'a>(
    witnesses: &'a Value,
    members: &[Signed],
    bound: usize,
    context: &str,
) -> Result<BTreeMap<Vec<Signed>, &'a serde_json::Map<String, Value>>> {
    let witnesses = witnesses.as_array().ok_or_else(|| fail(context, "witnesses must be an array"))?;
    let mut by_subset: BTreeMap<Vec<Signed>, &serde_json::Map<String, Value>> = BTreeMap::new();
    for row in witnesses {
        let fields = row
            .as_object()
            .filter(|r| r.len() == 3 && ["subset", "body", "map"].iter().all(|k| r.contains_key(*k)));
        let fields = fields.ok_or_else(|| fail(context, "invalid witness fields"))?;
        let subset: Option<Vec<Signed>> = fields["subset"]
            .as_array()
            .filter(|s| s.len() == bound + 1)
            .and_then(|s| s.iter().map(|k| signed_in(k, members)).collect());
        let mut subset = subset
            .filter(|s| s.iter().collect::<BTreeSet<_>>().len() == s.len())
            .ok_or_else(|| fail(context, "invalid witness subset"))?;
        subset.sort();
        require(!by_subset.contains_key(&subset), || {
            fail(context, format!("duplicate witness for {}", subset_text(&subset)))
        })?;
        by_subset.insert(subset, fields);
    }
    Ok(by_subset)
}

/// 手順(5)。部分集合 `text` に指定された配置の本体と、本体の各頂点に対応する名前を読む。
/// 配置の識別番号、本体、頂点ごとの名前を返す。
fn witness_images<'a, 'b>(
    row: &'a serde_json::Map<String, Value>,
    bodies: &'b BTreeMap<String, Body>,
    text: &str,
    context: &str,
) -> Result<(&'a str, &'b Body, BTreeMap<i64, Name>)> {
    let body = row["body"].as_str().and_then(|id| bodies.get(id).map(|b| (id, b)));
    let (identifier, body) = body.ok_or_else(|| {
        let id = row["body"].as_str().map_or_else(|| row["body"].to_string(), |s| format!("'{s}'"));
        fail(context, format!("unknown configuration {id} for {text}"))
    })?;
    let labels: BTreeSet<String> = body.degrees.iter().map(|(a, _)| a.to_string()).collect();
    let mapping = row["map"].as_object().filter(|m| m.keys().cloned().collect::<BTreeSet<_>>() == labels);
    let mapping = mapping.ok_or_else(|| fail(context, format!("witness body labels differ for {text}")))?;
    let mut images = BTreeMap::new();
    for &(a, _) in &body.degrees {
        let image = mapping[&a.to_string()].as_str();
        let image = image.ok_or_else(|| {
            fail(context, format!("{text} body {identifier}: witness image is outside the figure"))
        })?;
        images.insert(a, image.to_string());
    }
    Ok((identifier, body, images))
}

/// 木の末端1つに対する手順(4)〜(6)。その類型で残る符号付き規則を返す。
fn check_groups(
    groups: &Value,
    figure: &Figure,
    case: &Case,
    demands: &[(Signed, Demand)],
    bodies: &BTreeMap<String, Body>,
    counts: &mut Counts,
    context: &str,
) -> Result<Vec<Signed>> {
    let survivors: Vec<Signed> =
        demands.iter().filter(|(_, demand)| narrow(case, [demand]).is_some()).map(|(k, _)| *k).collect();
    let demand_of: BTreeMap<Signed, &Demand> = demands.iter().map(|(k, d)| (*k, d)).collect();
    let checked = read_groups(groups, &survivors, context)?;
    counts[GROUPS] += checked.len() as u64;

    // 符号付き規則は `Signed` の順序で並べ、部分集合の照合でも同じ順序を使う。
    for (mut members, bound, witnesses) in checked {
        members.sort();
        let mut by_subset = witness_rows(witnesses, &members, bound, context)?;
        // 手順(5)、(6)。グループの `b + 1` 個からなる部分集合をすべて調べる。
        for subset in combinations(&members, bound + 1) {
            counts[SUBSETS] += 1;
            let Some(intersection) = narrow(case, subset.iter().map(|k| demand_of[k])) else {
                require(!by_subset.contains_key(&subset), || {
                    fail(context, format!("unexpected witness for clash {}", subset_text(&subset)))
                })?;
                counts[CLASHES] += 1;
                continue;
            };
            let text = subset_text(&subset);
            let row = by_subset
                .remove(&subset)
                .ok_or_else(|| fail(context, format!("missing configuration witness for {text}")))?;
            let (identifier, body, images) = witness_images(row, bodies, &text, context)?;
            if let Some(error) = witness_error(figure, body, &images, &intersection) {
                return Err(fail(context, format!("{text} body {identifier}: {error}")));
            }
            counts[COMPARISONS] += 1;
        }
    }
    Ok(survivors)
}

/// 1つの周辺図の類型の木に対する手順(2)〜(6)。頂点を深さ優先でたどり、
/// `<= k_cut` の側を `>= k_cut + 1` の側より先に調べる。
pub fn check_tree(
    nodes: &Value,
    key: (i64, i64, i64),
    rules: &[(Signed, Rule)],
    bodies: &BTreeMap<String, Body>,
) -> Result<(Counts, Vec<Leaf>)> {
    let context = format!("figure {}", crate::tuple(key));
    let nodes = nodes
        .as_array()
        .filter(|n| !n.is_empty())
        .ok_or_else(|| fail(&context, "nodes must be a nonempty array"))?;
    let figure = crate::figure::build(key)?;
    let demands = trace_demands(&figure, rules, &context)?;
    let mut counts: Counts = [0; METRICS.len()];
    counts[FIGURES] = 1;
    counts[WALKS] = demands.len() as u64;
    let mut leaves = Vec::new();
    let mut pending: Vec<(Value, Case)> = vec![(Value::from(0), figure.initial.clone())];
    let mut seen = BTreeSet::new();
    while let Some((index, case)) = pending.pop() {
        let here = format!("{context}, node {index}");
        let index = index.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|&i| i < nodes.len());
        let index = index.ok_or_else(|| fail(&here, "invalid node index"))?;
        require(seen.insert(index), || fail(&here, "repeated node (cycle or shared child)"))?;
        let node = nodes[index].as_object().ok_or_else(|| fail(&here, "node must be an object"))?;
        let has = |keys: &[&str]| node.len() == keys.len() && keys.iter().all(|k| node.contains_key(*k));
        if has(&["vertex", "threshold", "children"]) {
            let vertex = node["vertex"].as_str().filter(|v| case.contains_key(*v));
            let vertex = vertex.ok_or_else(|| fail(&here, "split names an unknown vertex"))?;
            // JSONの整数。`5.0` のように小数部や指数部を含む表記はエラーにする。
            let threshold = &node["threshold"];
            require(threshold.is_i64() || threshold.is_u64(), || {
                fail(&here, "split threshold must be an integer")
            })?;
            // データには任意の整数を指定できるが、分岐に使う整数がこのプログラムで
            // 表現できる範囲を超えれば不合格とする。
            let threshold = threshold.as_i64().filter(|&t| t < i64::MAX).ok_or_else(|| {
                fail(&here, "split threshold outside the range this program handles (64-bit integers)")
            })?;
            let children = node["children"].as_array().filter(|c| c.len() == 2);
            let children =
                children.ok_or_else(|| fail(&here, "split must have exactly two child indices"))?;
            let mut low = case.clone();
            low.insert(vertex.into(), intersect(case[vertex], (5, Some(threshold))));
            let mut high = case.clone();
            high.insert(vertex.into(), intersect(case[vertex], (threshold + 1, None)));
            pending.push((children[1].clone(), high));
            pending.push((children[0].clone(), low));
            counts[SPLITS] += 1;
            continue;
        }
        require(has(&["groups"]), || fail(&here, "expected a split or a final case"))?;
        let before = counts;
        counts[LEAVES] += 1;
        counts[EMPTY] += u64::from(case.values().any(|&i| is_empty(i)));
        let survivors = check_groups(&node["groups"], &figure, &case, &demands, bodies, &mut counts, &here)?;
        let mut leaf = [0; METRICS.len()];
        for (m, value) in leaf.iter_mut().enumerate() {
            *value = counts[m] - before[m];
        }
        leaves.push(Leaf { index, survivors, counts: leaf });
    }
    require(seen.len() == nodes.len(), || fail(&context, "unreachable node"))?;
    Ok((counts, leaves))
}
