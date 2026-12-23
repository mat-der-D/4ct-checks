//! 計算機検査10.2（第10章、10.6節、命題10.41・命題10.42）。
//!
//! 入力は規則データ、計算機検査7.1 に合格したリスト `U` のレコード、および48個の周辺図 `(s, l, r)` ごとの類型の木（`data/choices.json`）。
//! 各周辺図の代表と頂点の名前を求め（手順(2)）、根の辺の両端の次数に合う符号付き規則を
//! すべてたどり（手順(3)）、木の分岐をたどる（手順(2)）。
//! 木の末端ごとにグループと上限（手順(4)）、各グループの符号付き規則
//! `b + 1` 個からなる全部分集合（手順(5)）、区間の共通部分がどの名前でも
//! 空でない部分集合に指定された配置（手順(6)）を検査する。
//!
//! 使い方
//! `check-10-2 --rules RULES.json --configurations BODY.json --data CHOICES.json`
//! `--sample` オプションを付けると、
//! 図10.11の木（`(d_s, l, r) = (7, 5, 5)`）だけを検査する。

mod figure;
mod inputs;
mod interval;
mod tree;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::Value;
use shared::{Result, require};

use tree::{CLASHES, COMPARISONS, Counts, GROUPS, Leaf, METRICS, SPLITS, SUBSETS};

/// 図10.11の木に対応する周辺図。
const FIGURE_10_11: (i64, i64, i64) = (7, 5, 5);

/// 図10.11の分岐を、`vertex`、`threshold`、`children` の組で表す。
/// 頂点 0 と 1 が分岐し、頂点 2、3、4 が木の末端である。
fn printed_splits() -> Vec<(Value, Value, Value)> {
    vec![
        ("h_d".into(), 5.into(), serde_json::json!([1, 4])),
        ("h_1".into(), 5.into(), serde_json::json!([2, 3])),
    ]
}

/// `(7, 5, 5)` の類型の木が図10.11と同じ2つの分岐と3つの末端を持つかを判定する。
/// 一致した木にだけ図の名前を付ける。
fn is_tree_10_11(nodes: &Value) -> bool {
    let Some(nodes) = nodes.as_array() else { return false };
    let splits: Vec<(Value, Value, Value)> = nodes
        .iter()
        .take(2)
        .map(|n| (n["vertex"].clone(), n["threshold"].clone(), n["children"].clone()))
        .collect();
    nodes.len() == 5 && splits == printed_splits() && nodes[2..].iter().all(|n| n.get("children").is_none())
}

/// ログでの `(7, 5, 5)` の木の表記。図の木と一致する場合のみ図番号を使う。
fn label_7_5_5(nodes: &Value) -> &'static str {
    if is_tree_10_11(nodes) { "Figure 10.11 (7, 5, 5)" } else { "(7, 5, 5)" }
}

/// 本書の周辺図の組に合わせたキー `(s, l, r)`。
pub fn tuple((s, l, r): (i64, i64, i64)) -> String {
    format!("({s}, {l}, {r})")
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Args {
    data: PathBuf,
    rules: PathBuf,
    configurations: PathBuf,
    sample: bool,
}

fn args() -> Result<Args> {
    let usage =
        || "usage: check-10-2 --rules RULES --configurations BODY --data CHOICES [--sample]".to_string();
    let (mut data, mut rules, mut configurations, mut sample) = (None, None, None, false);
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--data" => &mut data,
            "--rules" => &mut rules,
            "--configurations" => &mut configurations,
            "--sample" => {
                sample = true;
                continue;
            }
            _ => return Err(usage()),
        };
        *slot = Some(PathBuf::from(it.next().ok_or_else(usage)?));
    }
    match (data, rules, configurations) {
        (Some(data), Some(rules), Some(configurations)) => Ok(Args { data, rules, configurations, sample }),
        _ => Err(usage()),
    }
}

/// 48個の周辺図。`s` を 6 から 8、それぞれについて `l` と `r` を 5 から 8 の順に並べる。
fn figures() -> Vec<(i64, i64, i64)> {
    (6..=8).flat_map(|s| (5..=8).flat_map(move |l| (5..=8).map(move |r| (s, l, r)))).collect()
}

type Results = Vec<((i64, i64, i64), Counts, Vec<Leaf>)>;

fn run() -> Result<()> {
    let args = args()?;
    let certificate = shared::json::read_strict(&args.data)?;
    let (rules, catalogue) = inputs::load_rules(&args.rules)?;
    let bodies = inputs::load_bodies(&args.configurations)?;
    let results: Results = if args.sample {
        let tree_10_11 = rows(&certificate)?
            .iter()
            .find(|row| key(&row["figure"]) == Some(FIGURE_10_11))
            .map(|row| &row["nodes"])
            .ok_or("the tree for (7, 5, 5) is missing")?;
        require(is_tree_10_11(tree_10_11), || {
            "(7, 5, 5): the tree's splits differ from those of Figure 10.11".into()
        })?;
        let (counts, leaves) = tree::check_tree(tree_10_11, FIGURE_10_11, &rules, &bodies)?;
        vec![(FIGURE_10_11, counts, leaves)]
    } else {
        check(&certificate, &rules, &bodies)?
    };
    println!("Rule input: {} rule records. Body input: {} configurations.", catalogue.records, bodies.len());
    println!("Generated {} signed rules from the chapter 10 definition.", rules.len());
    println!(
        "Receiver intervals: {} rules allow all degrees >= 8, {} require 7, {} have other intervals",
        catalogue.receiver_all, catalogue.receiver_seven, catalogue.receiver_other
    );
    println!("Rule catalogue, nonuniform at >=9: {}", catalogue.nonuniform);
    println!("Rule catalogue, other distinction between 8 and 9: {}", catalogue.other_distinction);
    println!("Rule catalogue, senders at >=9: {}", catalogue.senders);
    let nodes_7_5_5 = &rows(&certificate)?
        .iter()
        .find(|row| key(&row["figure"]) == Some(FIGURE_10_11))
        .ok_or("the tree for (7, 5, 5) is missing")?["nodes"];
    print_summary(&results, label_7_5_5(nodes_7_5_5));
    print_nodes_7_5_5(nodes_7_5_5);
    println!(
        "{}",
        if args.sample {
            "PASS sample: the tree of Figure 10.11 (7, 5, 5)"
        } else {
            "PASS check 10.2 items (1)–(6)"
        }
    );
    Ok(())
}

fn rows(certificate: &Value) -> Result<&Vec<Value>> {
    let fields = certificate.as_object().filter(|c| c.len() == 2 && c.contains_key("figures"));
    let fields = fields.filter(|c| c.get("schema_version").and_then(Value::as_i64) == Some(2));
    let fields = fields.ok_or("case-tree data (data/choices.json): expected certificate schema 2")?;
    fields["figures"]
        .as_array()
        .ok_or_else(|| "case-tree data (data/choices.json): figures must be an array".into())
}

fn key(value: &Value) -> Option<(i64, i64, i64)> {
    match value.as_array()?.iter().map(Value::as_i64).collect::<Option<Vec<_>>>()?[..] {
        [s, l, r] => Some((s, l, r)),
        _ => None,
    }
}

/// 手順(2)。各周辺図に木がちょうど1つあることを確かめ、続いて各木を検査する。
fn check(
    certificate: &Value,
    rules: &[(shared::rules::Signed, inputs::Rule)],
    bodies: &BTreeMap<String, inputs::Body>,
) -> Result<Results> {
    let expected = figures();
    let mut seen = BTreeMap::new();
    for row in rows(certificate)? {
        let fields =
            row.as_object().filter(|r| r.len() == 2 && r.contains_key("figure") && r.contains_key("nodes"));
        let fields = fields.ok_or("case-tree data (data/choices.json): invalid figure fields")?;
        let key = key(&fields["figure"]).ok_or("case-tree data (data/choices.json): invalid figure key")?;
        require(expected.contains(&key) && !seen.contains_key(&key), || {
            format!("case-tree data (data/choices.json): unexpected or repeated figure {}", tuple(key))
        })?;
        seen.insert(key, &fields["nodes"]);
    }
    require(seen.len() == expected.len(), || {
        "case-tree data (data/choices.json): wrong figure inventory".into()
    })?;
    expected
        .into_iter()
        .map(|key| {
            let (counts, leaves) = tree::check_tree(seen[&key], key, rules, bodies)?;
            Ok((key, counts, leaves))
        })
        .collect()
}

fn print_summary(results: &Results, label_7_5_5: &str) {
    let mut totals: BTreeMap<i64, Counts> = BTreeMap::new();
    let line = |counts: &Counts| {
        METRICS.iter().enumerate().map(|(m, _)| counts[m].to_string()).collect::<Vec<_>>().join(" ")
    };
    println!(
        "Per final case (figure, node, surviving rules, groups, subsets, clashes, configuration comparisons)"
    );
    for (key, counts, leaves) in results {
        let total = totals.entry(key.0).or_insert([0; METRICS.len()]);
        for (t, c) in total.iter_mut().zip(counts) {
            *t += c;
        }
        for leaf in leaves {
            let survivors: Vec<String> = leaf.survivors.iter().map(ToString::to_string).collect();
            let survivors = if survivors.is_empty() { "-".to_string() } else { survivors.join(",") };
            let c = &leaf.counts;
            println!(
                "  {} {} {survivors} {} {} {} {}",
                tuple(*key),
                leaf.index,
                c[GROUPS],
                c[SUBSETS],
                c[CLASHES],
                c[COMPARISONS]
            );
        }
    }
    println!("s {}", METRICS.join(" "));
    let mut total = [0; METRICS.len()];
    for (s, counts) in &totals {
        println!("{s} {}", line(counts));
        for (t, c) in total.iter_mut().zip(counts) {
            *t += c;
        }
    }
    println!("total {}", line(&total));
    if let Some((_, counts, _)) = results.iter().find(|(key, _, _)| *key == FIGURE_10_11) {
        let name = |m: usize| if m == COMPARISONS { "configuration comparisons" } else { METRICS[m] };
        let parts: Vec<String> =
            (SPLITS..METRICS.len()).map(|m| format!("{} {}", counts[m], name(m))).collect();
        println!("{label_7_5_5}: {}", parts.join(", "));
    }
    if let Some(eight) = totals.get(&8) {
        let most = results
            .iter()
            .filter(|(key, _, _)| key.0 == 8)
            .flat_map(|(_, _, leaves)| leaves.iter().map(|leaf| leaf.survivors.len()))
            .max()
            .unwrap_or(0);
        // 公開記録では符号付き規則（定義10.11）を `oriented rules` と表記する。
        println!(
            "s = 8: {} subset checks, maximum {most} surviving oriented rules per final case",
            eight[SUBSETS]
        );
    }
}

fn print_nodes_7_5_5(nodes: &Value) {
    let label = label_7_5_5(nodes);
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    for (index, node) in nodes.as_array().into_iter().flatten().enumerate() {
        if let Some(children) = node.get("children") {
            let (vertex, k) = (text(&node["vertex"]), &node["threshold"]);
            println!("  {label} node {index}: {vertex} <= {k} -> {}, > {k} -> {}", children[0], children[1]);
        } else {
            let groups: Vec<String> = node["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| {
                    let rules: Vec<String> = g["rules"].as_array().into_iter().flatten().map(text).collect();
                    format!("{{{}}} <= {}", rules.join(","), g["bound"])
                })
                .collect();
            println!(
                "  {label} node {index}: {}",
                if groups.is_empty() { "no groups".into() } else { groups.join("; ") }
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_tree_10_11, label_7_5_5};
    use serde_json::json;

    fn tree(first: &str, threshold: i64) -> serde_json::Value {
        json!([
            {"vertex": first, "threshold": threshold, "children": [1, 4]},
            {"vertex": "h_1", "threshold": 5, "children": [2, 3]},
            {"groups": []}, {"groups": []}, {"groups": []}
        ])
    }

    #[test]
    fn only_the_figures_tree_carries_its_label() {
        assert!(is_tree_10_11(&tree("h_d", 5)));
        assert_eq!(label_7_5_5(&tree("h_d", 5)), "Figure 10.11 (7, 5, 5)");
        for other in [tree("h_d", 6), tree("h_1", 5), json!([{"groups": []}])] {
            assert!(!is_tree_10_11(&other));
            assert_eq!(label_7_5_5(&other), "(7, 5, 5)");
        }
    }
}
