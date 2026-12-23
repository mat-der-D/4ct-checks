//! 計算機検査7.1が出力した環の頂点番号と辺のデータ。
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, HashSet};

pub type Dart = (usize, usize);

/// 環の辺 `e_1, ..., e_ℓ`（7.2.2節）。`e_1` は環の最後と最初の頂点を結び、
/// `e_i` は `(i-1)` 番目と `i` 番目の頂点を結ぶ。
pub fn ring_edges(ring: &[usize]) -> impl Iterator<Item = Dart> + '_ {
    ring.iter().copied().cycle().skip(ring.len() - 1).zip(ring.iter().copied())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageFour {
    position: usize,
    identifier: String,
    stages_passed: usize,
    ring: Vec<usize>,
    edges: Vec<Dart>,
}

pub struct NumberedGraph {
    position: usize,
    identifier: String,
    pub ring: Vec<usize>,
    pub edges: Vec<Dart>,
    pub vertex_count: usize,
}

impl NumberedGraph {
    pub fn identity(&self) -> (usize, &str) {
        (self.position, &self.identifier)
    }
}

pub fn read_numbered(path: &std::path::Path) -> Result<Vec<NumberedGraph>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("stage-4 input: {e}"))?;
    let mut identifiers = HashSet::new();
    text.lines()
        .enumerate()
        .map(|(i, line)| {
            let row: StageFour =
                serde_json::from_str(line).map_err(|e| format!("stage-4 row {}: {e}", i + 1))?;
            if row.position != i + 1
                || row.stages_passed != 4
                || row.identifier.is_empty()
                || !identifiers.insert(row.identifier.clone())
            {
                return Err(format!("invalid stage-4 identity at row {}", i + 1));
            }
            let ring: HashSet<_> = row.ring.iter().copied().collect();
            let vertices: BTreeSet<_> = row.edges.iter().flat_map(|&(a, b)| [a, b]).collect();
            // 入力は環付きグラフ。環はグラフの相異なる頂点からなる閉路なので、
            // 環で連続する2頂点は必ず辺で結ばれている。
            let pairs: HashSet<(usize, usize)> =
                row.edges.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
            if row.ring.len() < 3
                || row.ring.len() != ring.len()
                || vertices.contains(&0)
                || !ring.iter().all(|v| vertices.contains(v))
                || row.edges.iter().any(|(a, b)| a == b)
            {
                return Err(format!("invalid stage-4 graph at row {}", i + 1));
            }
            if !ring_edges(&row.ring).all(|(a, b)| pairs.contains(&(a.min(b), a.max(b)))) {
                return Err(format!("stage-4 row {}: a ring edge is missing from the edge list", i + 1));
            }
            // 環の先頭の頂点と向きに従って、環の頂点から連番を振る。
            // この全単射で変わるのは頂点の番号だけで、辺は1本ずつすべて残す。
            let order =
                row.ring.iter().copied().chain(vertices.iter().copied().filter(|v| !ring.contains(v)));
            let dense: HashMap<_, _> = order.enumerate().map(|(i, v)| (v, i)).collect();
            Ok(NumberedGraph {
                position: row.position,
                identifier: row.identifier,
                ring: row.ring.into_iter().map(|v| dense[&v]).collect(),
                edges: row.edges.into_iter().map(|(a, b)| (dense[&a], dense[&b])).collect(),
                vertex_count: dense.len(),
            })
        })
        .collect()
}
