//! `L_42` から中間データ `l42_rules.json`（スキーマ1）を作る。
//!
//! `L_42` の各レコードには、根の辺の両端の位置0、1に続き、使う位置番号（2〜28）が
//! 出現順に並ぶ。各位置には次数コードが付く。位置 `p` は、親である `U[p]`、`V[p]` を
//! 結ぶ有向辺 `U[p] -> V[p]` の右側にある非指定三辺面の第3の頂点である。
//! 親の2つの位置はどちらも `p` より先に現れる。配列 `U`、`V` は、Steinbergerの添付ファイル
//! `discharge.c`（arXiv:0905.0043v3）の関数 `ReadOutlets` にある同名の配列である。
//! 該当箇所は、次のSHA-256を持つファイルの1477〜1478行目。
//! `2290f36b23517c4dd0541fa3ea8447ce8e571065221b4ef4ed8da2dca8fa5389`
//! 各レコードに並ぶ位置の順に三辺面を加えて、放電規則のグラフを復元する。面を加えるたびに、
//! 次数区間の上限に達した頂点の周りをすべて閉じる（[`reconstruct`]）。
//! 位置の順序と親は、付録Bに示す各規則の三辺面のたどり方である。
//!
//! [`crate::derive`](mod@crate::derive) が使うフィールドは、`schema_version`、
//! `source_vertex`、`target_vertex`、`position_parents`、基本レコード
//! （`number`、`rule`、`degree_codes`、`position_order`、`mirror_record`）、
//! 向き付きレコード、および各規則の `number`、`basic_records`、`oriented_records`、
//! `vertices`、`edges`、`rotation`、`faces`、`outer_boundary`、`degree_intervals`、
//! `charge` である。それ以外のフィールド（`input`、`infinite_upper_bound`、
//! `oriented_record_charge`、`closures`、規則の `degree_codes`、
//! `rooted_reflection`、`reflection_*`、`summary`）は参照用で、どのプログラムも
//! 使わない。`l42_rules.json` はハッシュで固定しているため、そのまま残す。

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use shared::{Result, require};

use crate::render::J;

pub const INPUT_SHA256: &str = "a66cb6274385dcd3867365e1ec5db39ca0dbb0063e996f2d2c8595dd2b0293e2";
const U: [i64; 29] =
    [0, 0, 0, 1, 0, 3, 2, 1, 4, 3, 8, 3, 0, 0, 5, 6, 15, 0, 7, 14, 19, 2, 1, 1, 1, 3, 16, 20, 3];
const V: [i64; 29] =
    [0, 0, 1, 0, 2, 0, 1, 3, 2, 5, 2, 9, 4, 12, 0, 1, 1, 13, 3, 0, 0, 6, 7, 22, 23, 17, 1, 0, 25];

/// 次数区間。上限なしは `None`。
type Bounds = (i64, Option<i64>);

/// 次数コード。次数が1つなら `5`〜`8`、それ以外は `10 * low + high`。
/// 上限なしは `high = 9` とする。
fn bounds(code: i64) -> Result<Bounds> {
    if (5..=8).contains(&code) {
        return Ok((code, Some(code)));
    }
    let (low, high) = (code.div_euclid(10), code.rem_euclid(10));
    require((5..=8).contains(&low) && low <= high && high <= 9, || {
        format!("unsupported degree code: {code}")
    })?;
    Ok((low, (high != 9).then_some(high)))
}

fn interval_code((low, high): Bounds) -> i64 {
    match high {
        Some(h) if h == low => low,
        Some(h) => 10 * low + h,
        None => 10 * low + 9,
    }
}

fn overlaps(a: Bounds, b: Bounds) -> bool {
    let low = a.0.max(b.0);
    match [a.1, b.1].into_iter().flatten().min() {
        None => true,
        Some(high) => low <= high,
    }
}

/// `L_42` の1件分の基本レコード。反転に対応するレコードがあれば、その番号も保持する。
#[derive(Clone)]
struct Record {
    rule: i64,
    number: i64,
    source: i64,
    target: i64,
    positions: Vec<(i64, i64)>,
    mirror: Option<i64>,
}

impl Record {
    fn codes(&self) -> Vec<(i64, i64)> {
        [(0, self.source), (1, self.target)].into_iter().chain(self.positions.iter().copied()).collect()
    }
}

fn is_numbers(line: &str, count: Option<usize>) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    !tokens.is_empty()
        && count.is_none_or(|c| tokens.len() == c)
        && tokens.iter().all(|t| t.bytes().all(|b| b.is_ascii_digit()))
        && !line.starts_with(char::is_whitespace)
        && !line.ends_with(char::is_whitespace)
}

fn numbers(line: &str) -> Vec<i64> {
    line.split_whitespace().map(|t| t.parse().expect("checked digits")).collect()
}

/// `line` が区切りの見出し `#Rule N` なら、その規則番号を返す。
fn rule_header(line: &str) -> Option<i64> {
    let rest = line.strip_prefix("#Rule")?;
    let digits = rest.trim_matches([' ', '\t']);
    (rest.starts_with([' ', '\t']) && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn parse_rules(text: &str) -> Result<Vec<Record>> {
    let mut sections: Vec<(i64, Vec<&str>)> = Vec::new();
    for line in text.split('\n') {
        match rule_header(line) {
            Some(rule) => sections.push((rule, Vec::new())),
            None => match sections.last_mut() {
                Some((_, lines)) => lines.push(line),
                None => require(line.trim().is_empty() || line.trim_start().starts_with('#'), || {
                    "unexpected L_42 preamble".into()
                })?,
            },
        }
    }
    let mut records = Vec::new();
    for (rule, section) in sections {
        let mut lines: Vec<&str> =
            section.iter().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        require(!lines.is_empty(), || format!("rule {rule}: missing header"))?;
        require(is_numbers(lines[0], Some(3)), || format!("rule {rule}: invalid header"))?;
        let [number, source, target] = numbers(lines.remove(0))[..] else { unreachable!() };
        bounds(source)?;
        bounds(target)?;
        let mut mirror = None;
        if let Some(last) = lines.last() {
            let tokens: Vec<&str> = last.split_whitespace().collect();
            if let [n, "invert"] = tokens[..]
                && n.bytes().all(|b| b.is_ascii_digit())
            {
                let n: i64 = n.parse().map_err(|_| format!("record {number}: invalid mirror number"))?;
                require(n == number + 1, || format!("record {number}: invalid mirror number"))?;
                mirror = Some(n);
                lines.pop();
            }
        }
        require(lines.len() <= 1, || format!("record {number}: unexpected additional input"))?;
        let mut positions = Vec::new();
        if let Some(line) = lines.first() {
            require(is_numbers(line, None), || format!("record {number}: invalid position line"))?;
            let tokens = numbers(line);
            require(tokens.len().is_multiple_of(2), || format!("record {number}: incomplete position pair"))?;
            let mut known = BTreeSet::from([0, 1]);
            for pair in tokens.chunks(2) {
                let (vertex, code) = (pair[0], pair[1]);
                require((2..=28).contains(&vertex) && !known.contains(&vertex), || {
                    format!("record {number}: repeated or invalid position {vertex}")
                })?;
                let (u, v) = (U[vertex as usize], V[vertex as usize]);
                require(known.contains(&u) && known.contains(&v), || {
                    format!("record {number}: position {vertex} has an unavailable parent")
                })?;
                bounds(code)?;
                positions.push((vertex, code));
                known.insert(vertex);
            }
        }
        records.push(Record { rule, number, source, target, positions, mirror });
    }
    let expected: Vec<i64> = (1..=42).flat_map(|r| vec![r; if r == 4 || r == 10 { 2 } else { 1 }]).collect();
    require(records.iter().map(|r| r.rule).eq(expected), || "unexpected basic-rule order".into())?;
    let oriented: Vec<i64> = records.iter().flat_map(|r| [Some(r.number), r.mirror]).flatten().collect();
    require(oriented.into_iter().eq(1..=87), || "oriented records must be exactly 1--87".into())?;
    require(records.iter().filter(|r| r.mirror.is_none()).map(|r| r.rule).eq([39]), || {
        "the unique record without an invert line must be rule 39".into()
    })?;
    Ok(records)
}

fn canonical_cycle(sequence: &[i64]) -> Result<Vec<i64>> {
    require(!sequence.is_empty(), || "empty cycle".into())?;
    Ok(shared::plane::cyclic(sequence))
}

/// 放電規則のグラフ。各位置について親を結ぶ辺に三辺面を加え、次数が上限に
/// 達した頂点の周りを閉じて復元する。
#[derive(Clone, PartialEq)]
struct Graph {
    vertices: Vec<i64>,
    edges: Vec<[i64; 2]>,
    faces: Vec<[i64; 3]>,
    outer_boundary: Vec<i64>,
    rotation: Vec<(i64, Vec<i64>)>,
    closures: Vec<[i64; 3]>,
}

struct Builder<'a> {
    record: &'a Record,
    degrees: BTreeMap<i64, Bounds>,
    adj: BTreeMap<i64, BTreeSet<i64>>,
    tau: HashMap<(i64, i64), i64>,
    faces: Vec<[i64; 3]>,
    closures: Vec<[i64; 3]>,
}

impl Builder<'_> {
    fn fail(&self, message: &str) -> String {
        format!("record {}: {message}", self.record.number)
    }

    fn add_face(&mut self, a: i64, b: i64, c: i64) -> Result<()> {
        require(a != b && b != c && a != c, || self.fail("degenerate face"))?;
        for (x, y, z) in [(a, b, c), (b, c, a), (c, a, b)] {
            require(!self.tau.contains_key(&(x, y)), || {
                self.fail(&format!("occupied right face at {:?}", (x, y)))
            })?;
            self.tau.insert((x, y), z);
            self.adj.entry(x).or_default().insert(y);
            self.adj.entry(y).or_default().insert(x);
        }
        self.faces.push([a, b, c]);
        Ok(())
    }

    /// 次数が上限に達し、周りがまだ閉じていない頂点のうち、番号が最小のものと、
    /// 境界ウォークでその頂点の前後にある `a`、`b` を返す。
    fn saturated(&self) -> Result<Option<(i64, i64, i64)>> {
        for (&x, neighbours) in &self.adj {
            let upper = self.degrees[&x].1;
            require(upper.is_none_or(|u| neighbours.len() as i64 <= u), || {
                self.fail(&format!("degree upper bound exceeded at {x}"))
            })?;
            if Some(neighbours.len() as i64) != upper {
                continue;
            }
            let open = |dart: fn(i64, i64) -> (i64, i64)| -> Vec<i64> {
                neighbours.iter().copied().filter(|&y| !self.tau.contains_key(&dart(x, y))).collect()
            };
            let (incoming, outgoing) = (open(|x, y| (y, x)), open(|x, y| (x, y)));
            require(incoming.len() == outgoing.len() && incoming.len() <= 1, || {
                self.fail(&format!("disconnected boundary star at {x}"))
            })?;
            if let (Some(&a), Some(&b)) = (incoming.first(), outgoing.first()) {
                return Ok(Some((x, a, b)));
            }
        }
        Ok(None)
    }

    /// 次数が上限に達した頂点の周りを1つずつ閉じ、該当する頂点がなくなるまで続ける。
    fn close_saturated_vertices(&mut self) -> Result<()> {
        while let Some((x, a, b)) = self.saturated()? {
            require(a != b && !self.adj[&b].contains(&a), || self.fail("closure would reuse an edge"))?;
            self.add_face(a, x, b)?;
            self.closures.push([x, a, b]);
        }
        Ok(())
    }
}

fn reconstruct(record: &Record) -> Result<Graph> {
    let mut degrees = BTreeMap::new();
    for (v, c) in record.codes() {
        degrees.insert(v, bounds(c)?);
    }
    let mut g = Builder {
        record,
        degrees,
        adj: BTreeMap::from([(0, BTreeSet::from([1])), (1, BTreeSet::from([0]))]),
        tau: HashMap::new(),
        faces: Vec::new(),
        closures: Vec::new(),
    };
    for &(vertex, _) in &record.positions {
        let (a, b) = (U[vertex as usize], V[vertex as usize]);
        require(g.adj.get(&a).is_some_and(|n| n.contains(&b)), || {
            g.fail(&format!("missing parent edge for {vertex}"))
        })?;
        require(!g.tau.contains_key(&(a, b)), || {
            g.fail(&format!("position {vertex} would identify vertices"))
        })?;
        g.add_face(a, b, vertex)?;
        g.close_saturated_vertices()?;
    }
    require(g.adj.keys().eq(g.degrees.keys()), || g.fail("missing vertices"))?;
    let edges: Vec<[i64; 2]> =
        g.adj.iter().flat_map(|(&x, ys)| ys.iter().filter(move |&&y| x < y).map(move |&y| [x, y])).collect();
    let mut successor = BTreeMap::new();
    for (&x, ys) in &g.adj {
        let outside: Vec<i64> = ys.iter().copied().filter(|&y| !g.tau.contains_key(&(x, y))).collect();
        require(outside.len() <= 1, || g.fail("non-circular boundary"))?;
        if let Some(&y) = outside.first() {
            successor.insert(x, y);
        }
    }
    let (&start, _) = successor.first_key_value().ok_or_else(|| g.fail("no outer face"))?;
    let mut boundary = vec![start];
    loop {
        let next = successor[boundary.last().unwrap()];
        if next == start {
            break;
        }
        require(successor.contains_key(&next) && !boundary.contains(&next), || {
            g.fail("invalid boundary walk")
        })?;
        boundary.push(next);
    }
    require(boundary.iter().collect::<BTreeSet<_>>().into_iter().eq(successor.keys()), || {
        g.fail("multiple boundaries")
    })?;
    let mut rotation = Vec::new();
    for (&x, ys) in &g.adj {
        let around: HashMap<i64, i64> =
            ys.iter().filter_map(|&y| g.tau.get(&(x, y)).map(|&z| (y, z))).collect();
        let endpoints: Vec<i64> = ys.iter().copied().filter(|&y| !g.tau.contains_key(&(y, x))).collect();
        let first = endpoints.first().copied().unwrap_or(*ys.first().unwrap());
        let mut sequence = vec![first];
        while let Some(&next) = around.get(sequence.last().unwrap()) {
            if next == first {
                break;
            }
            require(!sequence.contains(&next), || g.fail("invalid rotation"))?;
            sequence.push(next);
        }
        require(sequence.iter().collect::<BTreeSet<_>>().into_iter().eq(ys.iter()), || {
            g.fail("incomplete rotation")
        })?;
        let degree = g.degrees[&x];
        let n = ys.len() as i64;
        // 定義8.4では、内部頂点の次数区間は `[d_G(x), d_G(x)]`、境界頂点の次数区間の
        // 下限は `d_G(x)` 以上である。ここでは下限が `d_G(x)` より大きいことを
        // 確かめる。42個の放電規則はすべてこの条件を満たす。
        if successor.contains_key(&x) {
            require(n < degree.0, || g.fail(&format!("strict lower-boundary margin fails at {x}")))?;
        } else {
            require(degree == (n, Some(n)), || g.fail(&format!("invalid internal degree at {x}")))?;
        }
        rotation.push((x, sequence));
    }
    require(g.adj.len() as i64 - edges.len() as i64 + g.faces.len() as i64 == 1, || {
        g.fail("disk Euler characteristic fails")
    })?;
    // 定義8.4より、各頂点は始点 `s = 0` と終点 `t = 1` のどちらからも距離2以内。
    for root in [0, 1] {
        let mut distance = BTreeMap::from([(root, 0)]);
        let mut queue = VecDeque::from([root]);
        while let Some(x) = queue.pop_front() {
            for &y in &g.adj[&x] {
                if !distance.contains_key(&y) {
                    distance.insert(y, distance[&x] + 1);
                    queue.push_back(y);
                }
            }
        }
        require(distance.len() == g.adj.len() && distance.values().all(|&d| d <= 2), || {
            g.fail("distance-two condition fails")
        })?;
    }
    Ok(Graph {
        vertices: g.adj.keys().copied().collect(),
        edges,
        faces: g.faces,
        outer_boundary: boundary,
        rotation,
        closures: g.closures,
    })
}

/// 根の辺の両端を固定し、非指定三辺面の境界ウォークから定まる位置の入れ替えを求める。
/// 辺のつながり方を保ち、指定面も含めて、
/// 各面の境界ウォークをたどる向きが `sign = 1` なら保たれ、`sign = -1` なら逆になる場合に、その写像を返す。
fn rooted_automorphism(graph: &Graph, sign: i64) -> Result<Option<BTreeMap<i64, i64>>> {
    let mut tau: Vec<((i64, i64), i64)> = Vec::new();
    let mut lookup = HashMap::new();
    for &[a, b, c] in &graph.faces {
        for (x, y, z) in [(a, b, c), (b, c, a), (c, a, b)] {
            require(lookup.insert((x, y), z).is_none(), || "face conflict in automorphism input".into())?;
            tau.push(((x, y), z));
        }
    }
    let mut mapping = BTreeMap::from([(0, 0), (1, 1)]);
    let mut changed = true;
    while changed {
        changed = false;
        for &((x, y), z) in &tau {
            let (Some(&mx), Some(&my)) = (mapping.get(&x), mapping.get(&y)) else { continue };
            let edge = if sign == 1 { (mx, my) } else { (my, mx) };
            let Some(&image) = lookup.get(&edge) else { return Ok(None) };
            match mapping.get(&z) {
                Some(&mz) if mz != image => return Ok(None),
                Some(_) => {}
                None if mapping.values().any(|&m| m == image) => return Ok(None),
                None => {
                    mapping.insert(z, image);
                    changed = true;
                }
            }
        }
    }
    require(mapping.keys().eq(graph.vertices.iter()), || "faces do not determine every vertex".into())?;
    require(mapping.values().collect::<BTreeSet<_>>().into_iter().eq(mapping.keys()), || {
        "automorphism is not bijective".into()
    })?;
    let edges: BTreeSet<[i64; 2]> = graph.edges.iter().copied().collect();
    let images: BTreeSet<[i64; 2]> = edges
        .iter()
        .map(|&[x, y]| {
            let (a, b) = (mapping[&x], mapping[&y]);
            [a.min(b), a.max(b)]
        })
        .collect();
    if images != edges {
        return Ok(None);
    }
    let oriented = |walk: &[i64]| -> Vec<i64> {
        let mut mapped: Vec<i64> = walk.iter().map(|x| mapping[x]).collect();
        if sign == -1 {
            mapped.reverse();
        }
        mapped
    };
    let mut faces = BTreeSet::new();
    let mut mapped_faces = BTreeSet::new();
    for face in &graph.faces {
        faces.insert(canonical_cycle(face)?);
        mapped_faces.insert(canonical_cycle(&oriented(face))?);
    }
    if faces != mapped_faces {
        return Ok(None);
    }
    let boundary = oriented(&graph.outer_boundary);
    if boundary.len() != graph.outer_boundary.len()
        || canonical_cycle(&boundary)? != canonical_cycle(&graph.outer_boundary)?
    {
        return Ok(None);
    }
    Ok(Some(mapping))
}

fn ints(values: &[i64]) -> J {
    J::Arr(values.iter().map(|&v| J::Int(v)).collect())
}

fn rows<const N: usize>(rows: &[[i64; N]]) -> J {
    J::Arr(rows.iter().map(|row| ints(row)).collect())
}

fn interval_row(v: i64, (low, high): Bounds) -> J {
    J::Arr(vec![J::Int(v), J::Int(low), high.map_or(J::Null, J::Int)])
}

fn graph_fields(graph: &Graph) -> Vec<(&'static str, J)> {
    vec![
        ("vertices", ints(&graph.vertices)),
        ("edges", rows(&graph.edges)),
        ("faces", rows(&graph.faces)),
        ("outer_boundary", ints(&graph.outer_boundary)),
        ("rotation", J::Arr(graph.rotation.iter().map(|(x, s)| J::Arr(vec![J::Int(*x), ints(s)])).collect())),
        ("closures", rows(&graph.closures)),
    ]
}

/// 中間データには基本レコード、向き付きレコード、42個の放電規則を収める。
/// 各規則にはグラフ、次数区間（規則4と規則10はそれぞれ2通りをまとめたもの）、
/// 移送量、反転の情報を含める。
pub fn catalogue(text: &str) -> Result<J> {
    let records = parse_rules(text)?;
    let mut graphs = BTreeMap::new();
    let mut basics = Vec::new();
    let mut oriented: Vec<(i64, i64, i64, i64)> = Vec::new();
    for rec in &records {
        let graph = reconstruct(rec)?;
        basics.push(J::Obj(vec![
            ("number", J::Int(rec.number)),
            ("rule", J::Int(rec.rule)),
            ("degree_codes", J::Arr(rec.codes().iter().map(|&(v, c)| ints(&[v, c])).collect())),
            ("position_order", J::Arr(rec.positions.iter().map(|&(v, _)| J::Int(v)).collect())),
            ("mirror_record", rec.mirror.map_or(J::Null, J::Int)),
            ("closures", rows(&graph.closures)),
        ]));
        graphs.insert(rec.number, graph);
        oriented.push((rec.number, rec.number, rec.rule, 1));
        if let Some(mirror) = rec.mirror {
            oriented.push((mirror, rec.number, rec.rule, -1));
        }
    }
    let mut normalized = Vec::new();
    let (mut reflected, mut preserving_rules, mut compatible_rules) = (Vec::new(), Vec::new(), Vec::new());
    let mut obstructions = BTreeMap::new();
    for number in 1..=42 {
        let group: Vec<&Record> = records.iter().filter(|r| r.rule == number).collect();
        let first = group[0];
        let graph = &graphs[&first.number];
        let mut degrees: Vec<(i64, Bounds)> = Vec::new();
        for (v, c) in first.codes() {
            degrees.push((v, bounds(c)?));
        }
        if let [_, second] = group[..] {
            require(graphs[&second.number] == *graph, || {
                format!("rule {number}: forms have different graphs")
            })?;
            let other: BTreeMap<i64, Bounds> =
                second.codes().into_iter().map(|(v, c)| Ok((v, bounds(c)?))).collect::<Result<_>>()?;
            let differing: Vec<i64> =
                degrees.iter().filter(|(v, b)| other.get(v) != Some(b)).map(|(v, _)| *v).collect();
            require(differing == [if number == 4 { 3 } else { 2 }], || {
                format!("rule {number}: unexpected degree partition")
            })?;
            let vertex = differing[0];
            let slot = degrees.iter_mut().find(|(v, _)| *v == vertex).unwrap();
            require(slot.1 == (5, Some(5)) && other[&vertex] == (6, Some(6)), || {
                format!("rule {number}: forms are not an exact 5/6 partition")
            })?;
            slot.1 = (5, Some(6));
        }
        let degree: BTreeMap<i64, Bounds> = degrees.iter().copied().collect();
        let positive = rooted_automorphism(graph, 1)?;
        require(positive.is_some_and(|m| m.iter().all(|(k, v)| k == v)), || {
            format!("rule {number}: nontrivial positive root stabilizer")
        })?;
        let negative = rooted_automorphism(graph, -1)?;
        let preserving = negative.as_ref().is_some_and(|n| degrees.iter().all(|(v, b)| *b == degree[&n[v]]));
        let compatible =
            negative.as_ref().is_some_and(|n| degrees.iter().all(|(v, b)| overlaps(*b, degree[&n[v]])));
        require(group.iter().all(|r| r.mirror.is_none() == first.mirror.is_none()), || {
            format!("rule {number}: the two forms use different orientation conventions")
        })?;
        // 定義8.5の移送量 `q_L` を分数で表す。`L_1` は1/5、ほかは1/10。
        let multiplicity = if compatible { 1 + i64::from(first.mirror.is_some()) } else { 1 };
        let charge = [1, 10 / multiplicity];
        require(charge == [1, if number == 1 { 5 } else { 10 }], || {
            format!("rule {number}: raw-record weights do not give the intended charge")
        })?;
        let mut disjoint: Vec<[i64; 2]> = match &negative {
            None => Vec::new(),
            Some(n) => degrees
                .iter()
                .filter(|(v, b)| *v < n[v] && !overlaps(*b, degree[&n[v]]))
                .map(|(v, _)| [*v, n[v]])
                .collect(),
        };
        disjoint.sort();
        if negative.is_some() {
            reflected.push(number);
        }
        if preserving {
            preserving_rules.push(number);
        }
        if compatible {
            compatible_rules.push(number);
        }
        obstructions.insert(number, disjoint.clone());
        let mut fields = vec![
            ("number", J::Int(number)),
            ("charge", ints(&charge)),
            ("basic_records", J::Arr(group.iter().map(|r| J::Int(r.number)).collect())),
            (
                "oriented_records",
                J::Arr(oriented.iter().filter(|o| o.2 == number).map(|o| J::Int(o.0)).collect()),
            ),
            ("degree_codes", J::Arr(degree.iter().map(|(&v, &b)| ints(&[v, interval_code(b)])).collect())),
            ("degree_intervals", J::Arr(degree.iter().map(|(&v, &b)| interval_row(v, b)).collect())),
        ];
        fields.extend(graph_fields(graph));
        fields.extend([
            (
                "rooted_reflection",
                negative
                    .as_ref()
                    .map_or(J::Null, |n| J::Arr(n.iter().map(|(&v, &w)| ints(&[v, w])).collect())),
            ),
            ("reflection_preserves_intervals", J::Bool(preserving)),
            ("reflection_has_compatible_intervals", J::Bool(compatible)),
            ("reflection_disjoint_pairs", rows(&disjoint)),
        ]);
        normalized.push(J::Obj(fields));
    }
    require(reflected == [1, 32, 36, 39], || "unexpected geometric rooted reflections".into())?;
    require(preserving_rules == [1, 39] && compatible_rules == [1, 39], || {
        "unexpected degree-compatible reflections".into()
    })?;
    require(obstructions[&32].contains(&[2, 3]), || "rule 32 reflection obstruction missing".into())?;
    require(obstructions[&36].contains(&[12, 13]), || "rule 36 reflection obstruction missing".into())?;
    require(graphs.values().map(|g| g.closures.len()).sum::<usize>() == 14, || {
        "unexpected closure count".into()
    })?;
    let summary = J::Obj(vec![
        ("rules", J::Int(normalized.len() as i64)),
        ("basic_records", J::Int(basics.len() as i64)),
        ("oriented_records", J::Int(oriented.len() as i64)),
        ("closures", J::Int(14)),
        ("geometric_rooted_reflections", ints(&reflected)),
        ("degree_compatible_rooted_reflections", ints(&compatible_rules)),
    ]);
    Ok(J::Obj(vec![
        ("schema_version", J::Int(1)),
        ("input", J::Obj(vec![("path", J::Str("L_42".into())), ("sha256", J::Str(INPUT_SHA256.into()))])),
        ("source_vertex", J::Int(0)),
        ("target_vertex", J::Int(1)),
        ("infinite_upper_bound", J::Null),
        ("position_parents", J::Arr((2..29).map(|i| ints(&[i as i64, U[i], V[i]])).collect())),
        ("oriented_record_charge", ints(&[1, 10])),
        ("basic_records", J::Arr(basics)),
        (
            "oriented_records",
            J::Arr(
                oriented
                    .iter()
                    .map(|&(n, basic, rule, orientation)| {
                        J::Obj(vec![
                            ("number", J::Int(n)),
                            ("basic_record", J::Int(basic)),
                            ("rule", J::Int(rule)),
                            ("orientation", J::Int(orientation)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("rules", J::Arr(normalized)),
        ("summary", summary),
    ]))
}
