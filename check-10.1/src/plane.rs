//! 放電規則1件の比較用フィールドと、図とレコードに共通する組合せ構造
//! （巡回順序と境界ウォーク）。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Value, json};

/// 位置の巡回列。[`Fields`] では向きを保ったまま、始めの位置をずらして得られる列のうち
/// 辞書順で最小の列（[`cyclic`]）を使い、同じ巡回列の表現をそろえる。
pub type Walk = Vec<u32>;
/// 次数区間 `[low, high]`。上端がなければ `None`。
pub type Interval = (u32, Option<u32>);

/// `walk` の始めの位置をずらして得られる列のうち、辞書順で最小のもの。
pub fn cyclic(walk: &[u32]) -> Walk {
    (0..walk.len()).map(|i| [&walk[i..], &walk[..i]].concat()).min().unwrap_or_default()
}

/// 相異なる3つの位置からなるかどうかで、ウォークが三辺面の境界かを判定する。
pub fn is_triangle(face: &[u32]) -> bool {
    face.len() == 3 && face.iter().collect::<BTreeSet<_>>().len() == 3
}

/// 閉ウォークで連続する位置の組。最後から最初へ戻る組も含む。
pub fn darts(walk: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    walk.iter().zip(walk.iter().cycle().skip(1)).map(|(&a, &b)| (a, b))
}

/// 各位置の隣接頂点の時計回りの巡回順序から、各面を右に見てたどる境界ウォークを求める。
/// `u` から `v` に着いたら、`v` での時計回りの巡回順序で `u` の直前の隣接頂点に進む。
pub fn directed_faces(orders: &BTreeMap<u32, Walk>) -> Result<BTreeMap<Walk, usize>, String> {
    let mut successor = BTreeMap::new();
    for (&v, neighbours) in orders {
        for (i, &u) in neighbours.iter().enumerate() {
            let previous = neighbours[(i + neighbours.len() - 1) % neighbours.len()];
            successor.insert((u, v), (v, previous));
        }
    }
    let mut unseen: BTreeSet<(u32, u32)> = successor.keys().copied().collect();
    let mut faces = BTreeMap::new();
    while let Some(&start) = unseen.first() {
        let (mut dart, mut walk) = (start, Vec::new());
        while unseen.remove(&dart) {
            walk.push(dart.0);
            dart = *successor.get(&dart).ok_or_else(|| format!("dart {dart:?} has no successor"))?;
        }
        if dart != start {
            return Err("dart traversal did not close at its start".into());
        }
        *faces.entry(cyclic(&walk)).or_default() += 1;
    }
    Ok(faces)
}

/// 移送量。分母が正の既約分数で表す。
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ratio {
    num: i64,
    den: i64,
}

impl Ratio {
    pub fn new(num: i64, den: i64) -> Result<Self, String> {
        if den == 0 {
            return Err(format!("zero denominator in {num}/{den}"));
        }
        let (mut a, mut b) = (num.abs(), den.abs());
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let sign = den.signum();
        Ok(Ratio { num: sign * num / a, den: sign * den / a })
    }

    /// 図の表記に従い、非負整数からなる `p/q` または `p` をパースする。
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || format!("unrecognized transfer amount {text:?}");
        let (p, q) = text.split_once('/').unwrap_or((text, "1"));
        let digits = |s: &str| -> Result<i64, String> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            s.parse().map_err(|_| bad())
        };
        Ratio::new(digits(p)?, digits(q)?)
    }
}

impl fmt::Debug for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// 図またはレコードから読み取った放電規則の全比較項目。
/// 検査の枠にある7項目のうち、最初の6項目は `main.rs` の `compare` で
/// フィールドごとに比較し、最後の三辺面のたどり方は `compare_tracing` で別に比較する。
/// 各フィールドの項目名を以下に示す。
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    /// 「位置番号と辺」のうち、位置番号。
    pub vertex_positions: Vec<u32>,
    /// 電荷の移送の向き。始点 `s` と終点 `t`（定義8.4）。出力では `ordered endpoints`。
    pub source_target: (u32, u32),
    /// 「位置番号と辺」のうち、辺とその多重度。
    pub edges: BTreeMap<(u32, u32), usize>,
    /// 「位置番号と辺」のうち、辺で結ばれていない位置の組。位置番号と辺から求められるが、
    /// 辺の欠落を明示できるよう比較する。
    pub nonedges: Vec<(u32, u32)>,
    /// 各位置での時計回りの巡回順序。
    pub clockwise_orders: BTreeMap<u32, Walk>,
    /// 各面を右に見てたどる境界ウォーク。
    pub directed_face_walks: BTreeMap<Walk, usize>,
    /// 指定面の境界ウォーク。
    pub designated_walk: Walk,
    /// 各位置の次数区間。
    pub degree_intervals: BTreeMap<u32, Interval>,
    /// 電荷の移送の量。移送量 `q_L`。
    pub transfer: Ratio,
}

macro_rules! each_field {
    ($apply:ident) => {
        $apply!(
            vertex_positions => "vertex positions",
            source_target => "ordered endpoints",
            edges => "edges",
            nonedges => "nonedges",
            clockwise_orders => "clockwise orders",
            directed_face_walks => "directed face walks",
            designated_walk => "designated walk",
            degree_intervals => "degree intervals",
            transfer => "transfer"
        )
    };
}

macro_rules! names {
    ($($field:ident => $name:literal),*) => { [$($name),*] };
}

impl Fields {
    pub const NAMES: [&'static str; 9] = each_field!(names);

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        vertices: impl IntoIterator<Item = u32>,
        source_target: (u32, u32),
        edges: &[(u32, u32)],
        clockwise_orders: BTreeMap<u32, Walk>,
        directed_face_walks: BTreeMap<Walk, usize>,
        designated_walk: Walk,
        degree_intervals: BTreeMap<u32, Interval>,
        transfer: Ratio,
    ) -> Self {
        let mut vertex_positions: Vec<u32> = vertices.into_iter().collect();
        vertex_positions.sort_unstable();
        let mut counted = BTreeMap::new();
        for &(u, v) in edges {
            *counted.entry((u.min(v), u.max(v))).or_default() += 1;
        }
        let nonedges = vertex_positions
            .iter()
            .enumerate()
            .flat_map(|(i, &u)| vertex_positions[i + 1..].iter().map(move |&v| (u, v)))
            .filter(|pair| !counted.contains_key(pair))
            .collect();
        Fields {
            vertex_positions,
            source_target,
            edges: counted,
            nonedges,
            clockwise_orders,
            directed_face_walks,
            designated_walk,
            degree_intervals,
            transfer,
        }
    }

    /// 値が異なるフィールドを、名前、自身の値、比較相手の値の組で返す。
    pub fn differences(&self, other: &Fields) -> Vec<(&'static str, String, String)> {
        let mut out = Vec::new();
        macro_rules! compare {
            ($($field:ident => $name:literal),*) => {$(
                if self.$field != other.$field {
                    out.push(($name, format!("{:?}", self.$field), format!("{:?}", other.$field)));
                }
            )*};
        }
        each_field!(compare);
        out
    }

    /// `--dump` 用のフィールドのJSON表現。
    pub fn to_json(&self) -> Value {
        json!({
            "vertex positions": self.vertex_positions,
            "ordered endpoints": [self.source_target.0, self.source_target.1],
            "edges": self.edges.iter().map(|(&(u, v), n)| json!([u, v, n])).collect::<Vec<_>>(),
            "nonedges": self.nonedges.iter().map(|&(u, v)| json!([u, v])).collect::<Vec<_>>(),
            "clockwise orders": self.clockwise_orders.iter().map(|(i, o)| json!([i, o])).collect::<Vec<_>>(),
            "directed face walks": self.directed_face_walks.iter().map(|(w, n)| json!([w, n])).collect::<Vec<_>>(),
            "designated walk": self.designated_walk,
            "degree intervals": self.degree_intervals.iter().map(|(i, (lo, hi))| json!([i, lo, hi])).collect::<Vec<_>>(),
            "transfer": self.transfer.to_string(),
        })
    }
}
