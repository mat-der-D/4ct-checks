//! 規則データ。1規則につき1レコードをJSON（スキーマ番号 3）から読み込み、
//! レコード内の整合性を確認して、比較用のフィールドと三辺面のたどり方に変換する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::plane::{Fields, Interval, Ratio, Walk, cyclic, darts, directed_faces, is_triangle};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleData {
    schema_version: u32,
    rules: Vec<Rule>,
}

/// 規則1件分のレコード。位置番号は図の黒丸の中の数。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub number: u32,
    vertices: Vec<u32>,
    source: u32,
    target: u32,
    edges: Vec<(u32, u32)>,
    /// 各位置での隣接頂点の時計回りの巡回順序。
    rotation: Vec<(u32, Vec<u32>)>,
    /// 各面を右に見てたどる境界ウォーク。
    faces: Vec<Walk>,
    designated_face: Walk,
    degree_intervals: Vec<(u32, u32, Option<u32>)>,
    charge: (i64, i64),
    /// 三辺面のたどり方。新しく現れる位置の順序と各位置の親。
    addition_order: Vec<u32>,
    parents: Vec<(u32, u32, u32)>,
}

/// レコードを読み込む。キーの重複と未知のキーはエラー。
pub fn read(path: &Path) -> Result<Vec<Rule>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let data: RuleData = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if data.schema_version != 3 {
        return Err("expected schema 3".into());
    }
    Ok(data.rules)
}

impl Rule {
    fn need(&self, ok: bool, message: &str) -> Result<(), String> {
        ok.then_some(()).ok_or_else(|| format!("rule {}: {message}", self.number))
    }

    /// レコードの形式を検査し、次数区間を返す。位置 0、1 を含み、各位置は1回だけ宣言する。
    /// 定義8.4の始点 `s` と終点 `t` の位置番号は、8.3節のとおり順に 0、1 とする。
    /// 各位置の次数区間は1つずつで、下端は 5 以上。定義10.5の三辺面のたどり方では、
    /// 位置 0、1 以外の各位置を1回ずつ加え、先に現れた2つの位置の組を親として1つ指定する。
    /// 三辺面が実際に存在するかは [`Rule::traced_faces`] で検査する。
    fn check_shape(&self) -> Result<BTreeMap<u32, Interval>, String> {
        let declared: BTreeSet<u32> = self.vertices.iter().copied().collect();
        self.need(
            declared.len() == self.vertices.len() && declared.contains(&0) && declared.contains(&1),
            "invalid declared positions",
        )?;
        self.need((self.source, self.target) == (0, 1), "invalid rule number or roots")?;
        let mut intervals = BTreeMap::new();
        for &(i, low, high) in &self.degree_intervals {
            self.need(
                low >= 5 && high.is_none_or(|h| low <= h) && intervals.insert(i, (low, high)).is_none(),
                "invalid or duplicate interval",
            )?;
        }
        self.need(
            intervals.keys().eq(declared.iter()),
            "intervals must cover exactly the declared positions",
        )?;

        let nonroots: BTreeSet<u32> = declared.iter().copied().filter(|&i| i > 1).collect();
        let order: BTreeSet<u32> = self.addition_order.iter().copied().collect();
        self.need(
            self.addition_order.len() == nonroots.len() && order == nonroots,
            "trace order must list each non-root position once",
        )?;
        let mut parents = BTreeMap::new();
        for &(i, a, b) in &self.parents {
            self.need(a != b && parents.insert(i, (a, b)).is_none(), "invalid or duplicate parent row")?;
        }
        self.need(parents.keys().eq(nonroots.iter()), "parents must cover exactly the non-root positions")?;
        let mut seen = BTreeSet::from([0, 1]);
        for i in &self.addition_order {
            let (a, b) = parents[i];
            self.need(
                seen.contains(&a) && seen.contains(&b),
                &format!("parents of {i} must occur earlier in the trace"),
            )?;
            seen.insert(*i);
        }
        Ok(intervals)
    }

    /// レコードに記載された比較用フィールド。
    pub fn fields(&self) -> Result<Fields, String> {
        let intervals = self.check_shape()?;
        let positions: BTreeSet<u32> = self.vertices.iter().copied().collect();
        let rows: BTreeSet<u32> = self.rotation.iter().map(|(i, _)| *i).collect();
        self.need(
            self.rotation.len() == positions.len() && rows == positions,
            "duplicate or missing rotation row",
        )?;
        self.need(
            self.rotation.iter().all(|(_, order)| order.iter().collect::<BTreeSet<_>>().len() == order.len()),
            "invalid rotation entry",
        )?;
        let mut faces = BTreeMap::new();
        for face in &self.faces {
            *faces.entry(cyclic(face)).or_default() += 1;
        }
        Ok(Fields::new(
            self.vertices.iter().copied(),
            (self.source, self.target),
            &self.edges,
            self.rotation.iter().map(|(i, order)| (*i, cyclic(order))).collect(),
            faces,
            cyclic(&self.designated_face),
            intervals,
            Ratio::new(self.charge.0, self.charge.1)?,
        ))
    }

    /// 三辺面のたどり方（定義10.5）に従い、たどる順に三辺面を返す。辺 `0 -> 1` から始め、
    /// 親が `(u, v)` である新しい位置 `i` ごとに、`u -> v` の右側の非指定三辺面を取る。
    /// その第3の頂点は位置 `i` でなければならない。面はレコードの時計回りの巡回順序から求める。
    ///
    /// `expected` には同じレコードを [`Rule::fields`] に渡した結果を使う。
    /// 三辺面のたどり方の形式は [`Rule::check_shape`] で検査済みである。
    /// 位置 0、1 以外は各位置が1回ずつ加わり、先に現れた位置の組を1つ親に持つ。
    pub fn traced_faces(&self, expected: &Fields) -> Result<Vec<Walk>, String> {
        if expected.source_target != (0, 1) {
            return Err(format!("tracing starts at {:?}, expected (0, 1)", expected.source_target));
        }
        let nonroots = expected.vertex_positions.iter().filter(|&&i| i > 1).count();
        let parents: BTreeMap<u32, (u32, u32)> = self.parents.iter().map(|&(i, u, v)| (i, (u, v))).collect();
        let mut reasons = Vec::new();

        let mut right = BTreeMap::new();
        for face in directed_faces(&expected.clockwise_orders)?.into_keys() {
            for dart in darts(&face) {
                right.insert(dart, face.clone());
            }
        }
        let mut faces: Vec<Walk> = Vec::new();
        for i in &self.addition_order {
            let (u, v) = parents[i];
            let problem = match right.get(&(u, v)) {
                None => Some("has no right-hand face".to_string()),
                Some(face) if *face == expected.designated_walk => {
                    Some("has the designated face on its right".into())
                }
                Some(face) if !is_triangle(face) => {
                    Some(format!("has a non-triangular right-hand walk {face:?}"))
                }
                Some(face) if faces.contains(face) => Some(format!("repeats traced face {face:?}")),
                Some(face) if *face != cyclic(&[u, v, *i]) => {
                    Some(format!("has right-hand triangle {face:?} with a different third position"))
                }
                Some(face) => {
                    faces.push(face.clone());
                    None
                }
            };
            if let Some(problem) = problem {
                reasons.push(format!("position {i}, parent edge {u}->{v} {problem}"));
            }
        }
        if faces.len() != nonroots {
            reasons.insert(
                0,
                format!("{} distinct traced triangles for {nonroots} non-root positions", faces.len()),
            );
        }
        if !reasons.is_empty() {
            return Err(reasons.join("; "));
        }
        if faces.len() > crate::figure::KANA.len() {
            return Err(format!("{} traced faces exceed the label sequence", faces.len()));
        }
        Ok(faces)
    }
}
