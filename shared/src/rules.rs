//! 規則データ（スキーマ3）。8.3節の放電規則 `L_1, ..., L_42`（定義8.4、定義8.5、
//! 付録Bの図）ごとに1件のレコードを持つデータと、定義10.11の83個の符号付き規則を扱う。
//! 規則 `n` ごとに `n+` と `n-` があり、規則39だけは `39+` のみ。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::{Result, require};

/// 次数区間 `[low, high]`。上端がなければ `None`。
pub type Interval = (i64, Option<i64>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleData {
    schema_version: i64,
    rules: Vec<Rule>,
}

/// 規則データの1レコード。定義8.4の放電規則 `L` を表す。
/// 頂点は付録Bの図の黒丸に記された位置番号で指定する。
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// 放電規則 `L_n` の番号 `n`（定義8.5）。
    pub number: i64,
    /// 位置の一覧。各位置は `G_L` の頂点。
    pub vertices: Vec<i64>,
    /// 電荷を送る始点 `s`（定義8.4）。常に位置0。
    pub source: i64,
    /// 電荷を受け取る終点 `t`（定義8.4）。常に位置1。
    pub target: i64,
    /// `G_L` の辺。
    pub edges: Vec<(i64, i64)>,
    /// 各位置での隣接頂点の時計回りの巡回順序。
    pub rotation: Vec<(i64, Vec<i64>)>,
    /// 各面を右に見てたどる境界ウォーク。
    pub faces: Vec<Vec<i64>>,
    /// `G_L` の指定面の境界ウォーク。
    pub designated_face: Vec<i64>,
    /// 各位置の次数区間 `I_L(x)`（定義8.3、定義8.4）を `(x, low, high)` で表す。
    /// 上端がなければ `high` は `None`。
    pub degree_intervals: Vec<(i64, i64, Option<i64>)>,
    /// 移送量 `q_L`（定義8.4）を分子と分母の組で表す。
    /// 値は定義8.5のとおり。
    pub charge: (i64, i64),
    /// 三辺面のたどり方（定義10.5）に従い、
    /// 位置0、1を除いた位置をたどる順に並べた列。
    pub addition_order: Vec<i64>,
    /// 三辺面のたどり方における各位置の親の組 `(i, U_i, V_i)`。
    pub parents: Vec<(i64, i64, i64)>,
}

/// 番号1〜42のレコードを読み込む。始点はすべて0、終点はすべて1。
pub fn read(path: impl AsRef<Path>) -> Result<BTreeMap<i64, Rule>> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// 番号1〜42のレコードをパースする。始点はすべて0、終点はすべて1。
pub fn parse(bytes: &[u8]) -> Result<BTreeMap<i64, Rule>> {
    let data: RuleData = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    require(data.schema_version == 3, || "expected rule schema 3".into())?;
    let mut rules = BTreeMap::new();
    for rule in data.rules {
        let number = rule.number;
        require((1..=42).contains(&number) && !rules.contains_key(&number), || {
            format!("invalid or duplicate rule number {number}")
        })?;
        require((rule.source, rule.target) == (0, 1), || {
            format!("rule {number} must have source 0 and target 1")
        })?;
        rules.insert(number, rule);
    }
    require(rules.len() == 42, || "expected rules 1 through 42".into())?;
    Ok(rules)
}

/// 符号付き規則の符号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    Plus,
    Minus,
}

/// 符号付き規則 `n+` または `n-`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Signed {
    pub number: i64,
    pub sign: Sign,
}

impl fmt::Display for Signed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}{}", self.number, if self.sign == Sign::Plus { '+' } else { '-' })
    }
}

/// 83個の符号付き規則を `1+, 1-, 2+, ..., 39+, 40+, 40-, ..., 42-` の順に並べる。
pub fn signed_rules() -> Vec<Signed> {
    (1..=42)
        .flat_map(|number| {
            let signs: &[Sign] = if number == 39 { &[Sign::Plus] } else { &[Sign::Plus, Sign::Minus] };
            signs.iter().map(move |&sign| Signed { number, sign })
        })
        .collect()
}

/// レコードの三辺面のたどり方（定義10.5）。次数区間が記載された位置に過不足なく対応し、
/// たどる順序には0、1以外の各位置が1回ずつ現れ、各位置より先にその親が現れることを確認する。
/// `U_i -> V_i` の右側にある非指定三辺面の第3の頂点が `i` であることは、
/// 計算機検査10.1で図と照合する。
pub struct Tracing {
    pub intervals: BTreeMap<i64, Interval>,
    pub order: Vec<i64>,
    pub parents: BTreeMap<i64, (i64, i64)>,
}

impl Rule {
    pub fn tracing(&self) -> Result<Tracing> {
        let need = |ok: bool, message: &str| require(ok, || format!("rule {}: {message}", self.number));
        let declared: BTreeSet<i64> = self.vertices.iter().copied().collect();
        need(
            self.vertices.iter().all(|&i| i >= 0)
                && declared.len() == self.vertices.len()
                && declared.contains(&0)
                && declared.contains(&1),
            "invalid declared positions",
        )?;
        need((self.source, self.target) == (0, 1), "source and target must be positions 0 and 1")?;
        let mut intervals = BTreeMap::new();
        for &(i, low, high) in &self.degree_intervals {
            need(
                low >= 5 && high.is_none_or(|h| low <= h) && intervals.insert(i, (low, high)).is_none(),
                "invalid or duplicate interval",
            )?;
        }
        need(intervals.keys().eq(declared.iter()), "intervals must cover exactly the declared positions")?;
        let nonroots: BTreeSet<i64> = declared.iter().copied().filter(|&i| i > 1).collect();
        let order: BTreeSet<i64> = self.addition_order.iter().copied().collect();
        need(
            self.addition_order.len() == nonroots.len() && order == nonroots,
            "trace order must list each non-root position once",
        )?;
        let mut parents = BTreeMap::new();
        for &(i, a, b) in &self.parents {
            need(a != b && parents.insert(i, (a, b)).is_none(), "invalid or duplicate parent row")?;
        }
        need(parents.keys().eq(nonroots.iter()), "parents must cover exactly the non-root positions")?;
        let mut seen = BTreeSet::from([0, 1]);
        for i in &self.addition_order {
            let (a, b) = parents[i];
            need(
                seen.contains(&a) && seen.contains(&b),
                &format!("parents of {i} must occur earlier in the trace"),
            )?;
            seen.insert(*i);
        }
        Ok(Tracing { intervals, order: self.addition_order.clone(), parents })
    }
}

#[cfg(test)]
mod tests {
    use super::{Sign, signed_rules};

    #[test]
    fn there_are_83_signed_rules_and_39_has_only_plus() {
        let all = signed_rules();
        assert_eq!(all.len(), 83);
        assert_eq!(all.iter().filter(|s| s.number == 39).map(|s| s.sign).collect::<Vec<_>>(), [Sign::Plus]);
        assert_eq!(all[0].to_string(), "1+");
        assert_eq!(all[82].to_string(), "42-");
    }
}
