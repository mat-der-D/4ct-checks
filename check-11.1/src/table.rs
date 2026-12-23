//! ハッシュを指定して読み込む JSON 入力と、表（`columns.json`）の形式。

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};
use shared::rules::{Rule, Sign, Signed};
use shared::{Result, require};

pub const RULE_SCHEMA: i64 = 3;

/// 第10章の83個の符号付き規則に、表で使う通し番号 `1`〜`83` を付ける。
pub fn signed_rules() -> Vec<(i64, Signed)> {
    shared::rules::signed_rules().into_iter().zip(1..).map(|(s, id)| (id, s)).collect()
}

pub fn sign_text(sign: Sign) -> &'static str {
    if sign == Sign::Plus { "+" } else { "-" }
}

/// ファイルを読み込み、SHA-256 が `expected` と一致することを確かめる。
pub fn read_pinned(path: &Path, expected: &str) -> Result<Vec<u8>> {
    require(
        expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        || "expected a lowercase hexadecimal SHA-256".into(),
    )?;
    let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let actual = shared::evidence::hex_digest(&raw);
    require(actual == expected, || format!("{}: SHA-256 {actual}, expected {expected}", path.display()))?;
    Ok(raw)
}

/// 指定されたハッシュと規則データを照合し、各レコードの形式を検査する。
/// 三辺面のたどり方（`Rule::tracing`）について、宣言済みの位置に過不足なく次数区間があり、
/// たどる順序と親が正しいことを確かめる。辺と時計回りの巡回順序には宣言済みの位置だけが
/// 現れることも確かめる。どちらのプログラムも位置をインデックスにしてレコードを参照するため、
/// 形式が不正なレコードはここでエラーにし、原因を示す。
pub fn load_rules(path: &Path, sha256: &str) -> Result<BTreeMap<i64, Rule>> {
    let rules = shared::rules::parse(&read_pinned(path, sha256)?)?;
    for (number, rule) in &rules {
        rule.tracing()?;
        let declared: std::collections::BTreeSet<i64> = rule.vertices.iter().copied().collect();
        let named = rule.edges.iter().flat_map(|&(a, b)| [a, b]).chain(
            rule.rotation.iter().flat_map(|(x, order)| std::iter::once(*x).chain(order.iter().copied())),
        );
        let rows: std::collections::BTreeSet<i64> = rule.rotation.iter().map(|(x, _)| *x).collect();
        require(named.into_iter().all(|x| declared.contains(&x)) && rows == declared, || {
            format!(
                "rule {number}: edges or clockwise orders name an undeclared position, or a row is missing"
            )
        })?;
    }
    Ok(rules)
}

/// 表に記録する規則データの識別情報。
pub fn rule_pin(sha256: &str) -> Value {
    json!({ "sha256": sha256, "schema_version": RULE_SCHEMA })
}

/// 表の形式。メタデータをキー順に並べ、各セクションの各行を1行ずつ書く。
pub fn write_table(path: &Path, metadata: &[(&str, Value)], sections: &[(&str, Vec<Value>)]) -> Result<()> {
    let mut metadata = metadata.to_vec();
    metadata.sort_by(|a, b| a.0.cmp(b.0));
    let mut parts: Vec<String> =
        metadata.iter().map(|(key, value)| format!("  {}:{}", Value::from(*key), value)).collect();
    for (key, rows) in sections {
        let body: Vec<String> = rows.iter().map(|row| format!("    {row}")).collect();
        parts.push(format!("  {}:[\n{}\n  ]", Value::from(*key), body.join(",\n")));
    }
    let text = format!("{{\n{}\n}}\n", parts.join(",\n"));
    require(text.is_ascii(), || "table is not ASCII".into())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// 判定結果 `[d, record, direction, eligible]`。指定の向きでハブに対応する位置の
/// 次数区間に、ハブの次数 `d` が含まれるかを表す。
pub type Decision = (i64, i64, bool, bool);

/// 表の1行に記す区間付き規則。`split` はこの列ができるまでに列を分けた記録で、0件以上ある。
pub struct Column {
    pub degree: i64,
    pub record: i64,
    pub signed: Signed,
    pub inflow: bool,
    pub splits: Vec<[i64; 2]>,
    pub requirements: Vec<(i64, i64, Option<i64>)>,
    pub representative_map: Vec<[i64; 2]>,
}

impl Column {
    pub fn to_json(&self) -> Value {
        let split = match &self.splits[..] {
            [] => Value::Null,
            [one] => json!(one),
            many => json!(many),
        };
        json!({
            "degree": self.degree,
            "record": self.record,
            "rule": self.signed.number,
            "orientation": sign_text(self.signed.sign),
            "direction": if self.inflow { "inflow" } else { "outflow" },
            "split": split,
            "contribution": if self.inflow { 1 } else { -1 },
            "requirements": self.requirements.iter().map(|&(p, lo, hi)| json!([p, lo, hi])).collect::<Vec<_>>(),
            "representative_map": self.representative_map,
        })
    }
}

/// ログ出力用に整形した JSON 値。`null` は `None`、リストは `[3, 5]` のように表す。
pub fn log_text(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Array(items) => format!("[{}]", items.iter().map(log_text).collect::<Vec<_>>().join(", ")),
        Value::String(s) => format!("'{s}'"),
        other => other.to_string(),
    }
}
