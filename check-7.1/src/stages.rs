//! 1件のレコードの構造検査（定義7.43）。本書の順に1段階を1関数で実装する。
//! (1) [`read_body`]、(2) [`right_hand_faces`]、
//! (3) [`ring_parameters`]、(4) [`complete_ring`]。
//! 各エラーメッセージは不合格になった段階の番号で始まる。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use shared::{Result, require};

/// 第1段階に合格した本体。各頂点の時計回りの隣接リストと要求次数 `γ_K` を持つ。
/// 行はレコードに記載された順に並ぶ。
/// 指定面の目印も持つ。
pub struct Body {
    order: Vec<i64>,
    rotation: BTreeMap<i64, Vec<i64>>,
    required_degree: BTreeMap<i64, i64>,
    marker: (i64, i64),
}

fn positive_integer(value: &Value) -> Option<i64> {
    value.as_i64().filter(|&n| n > 0)
}

fn has_keys(value: &Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|map| map.len() == keys.len() && keys.iter().all(|k| map.contains_key(*k)))
}

/// 連結成分の数。`removed` が指定されていれば、削除してから数える。
fn component_count(rotation: &BTreeMap<i64, Vec<i64>>, removed: Option<i64>) -> usize {
    let mut remaining: BTreeSet<i64> = rotation.keys().copied().filter(|&v| Some(v) != removed).collect();
    let mut components = 0;
    while let Some(start) = remaining.pop_first() {
        components += 1;
        let mut stack = vec![start];
        while let Some(v) = stack.pop() {
            for w in &rotation[&v] {
                if remaining.remove(w) {
                    stack.push(*w);
                }
            }
        }
    }
    components
}

/// 第1段階（定義7.43(1)）。レコード（定義7.33）の記載項目の形式と本体の行を検査し、
/// 隣接関係が対称で、グラフが辺を持つ連結単純グラフであることを確かめる。
/// 識別番号の形式は呼び出し元（main.rs の `check`）で確かめる。
pub fn read_body(record: &Value) -> Result<Body> {
    require(has_keys(record, &["identifier", "face_marker", "vertices"]), || {
        "stage 1: invalid record fields".into()
    })?;
    let marker: Vec<i64> = record["face_marker"]
        .as_array()
        .map_or_else(Vec::new, |m| m.iter().map_while(positive_integer).collect());
    let marker = match (record["face_marker"].as_array().map(Vec::len), &marker[..]) {
        (Some(2), &[a, b]) => (a, b),
        _ => return Err("stage 1: invalid marker format".into()),
    };
    let rows = record["vertices"]
        .as_array()
        .filter(|rows| rows.len() >= 2)
        .ok_or("stage 1: body must have an edge")?;
    let (mut order, mut rotation, mut required_degree) = (Vec::new(), BTreeMap::new(), BTreeMap::new());
    for row in rows {
        require(has_keys(row, &["number", "required_degree", "clockwise_neighbors"]), || {
            "stage 1: invalid body row fields".into()
        })?;
        let vertex = positive_integer(&row["number"]).filter(|v| !rotation.contains_key(v));
        let required = row["required_degree"].as_i64();
        let (Some(vertex), Some(required)) = (vertex, required) else {
            return Err("stage 1: invalid or repeated vertex number or noninteger required degree".into());
        };
        let neighbours: Option<Vec<i64>> = row["clockwise_neighbors"]
            .as_array()
            .and_then(|list| list.iter().map(positive_integer).collect());
        let neighbours = neighbours
            .filter(|n| !n.contains(&vertex) && n.iter().collect::<BTreeSet<_>>().len() == n.len())
            .ok_or_else(|| format!("stage 1: invalid adjacency row at vertex {vertex}"))?;
        order.push(vertex);
        rotation.insert(vertex, neighbours);
        required_degree.insert(vertex, required);
    }
    for &vertex in &order {
        let symmetric =
            rotation[&vertex].iter().all(|w| rotation.get(w).is_some_and(|row| row.contains(&vertex)));
        require(symmetric, || format!("stage 1: unknown or asymmetric neighbor at vertex {vertex}"))?;
    }
    require(component_count(&rotation, None) == 1, || "stage 1: disconnected body".into())?;
    Ok(Body { order, rotation, required_degree, marker })
}

/// 第2段階（定義7.43(2)）。定義7.35に従って、まず目印から、次いで残りの巡回列を求める。
/// オイラーの公式の `V - E + F` が2で、指定面以外はすべて三辺面であることを確かめる。
/// 指定面の境界ウォークを返す。
pub fn right_hand_faces(body: &Body) -> Result<Vec<i64>> {
    let successor = shared::plane::successors(&body.rotation);
    require(successor.contains_key(&body.marker), || "stage 2: marker is not a body dart".into())?;
    let faces = shared::plane::face_walks(&body.rotation, &[body.marker])
        .map_err(|_| "stage 2: face trace does not return to its start".to_string())?;
    let (vertices, edges) = (body.rotation.len() as i64, successor.len() as i64 / 2);
    require(vertices - edges + faces.len() as i64 == 2, || "stage 2: Euler count differs from 2".into())?;
    require(faces[1..].iter().all(|f| f.len() == 3 && f.iter().collect::<BTreeSet<_>>().len() == 3), || {
        "stage 2: non-designated face is not a triangle".into()
    })?;
    Ok(faces.into_iter().next().expect("the marker starts a walk"))
}

/// 頂点 `v` から本体の外へ出る辺の数 `γ_K(v) - d_{G_K}(v)`。
/// 要求次数に対する不足分に当たる。
fn outside_edges(body: &Body, v: i64) -> i64 {
    body.required_degree[&v] - body.rotation[&v].len() as i64
}

/// `v` を削除すると連結成分が2つになるかどうか。その場合、`v` は切断点である。
fn is_cut_vertex(body: &Body, v: i64) -> bool {
    component_count(&body.rotation, Some(v)) == 2
}

/// 第3段階（定義7.43(3)）。第2段階の指定面の境界ウォークを使い、すべての頂点で
/// 定義6.4(1)〜(3)の条件を確かめる。定義6.4(3)の環サイズ `ρ_K` を返す。
pub fn ring_parameters(body: &Body, boundary: &[i64]) -> Result<i64> {
    let components: BTreeMap<i64, usize> =
        body.order.iter().map(|&v| (v, component_count(&body.rotation, Some(v)))).collect();
    let boundary_vertices: BTreeSet<i64> = boundary.iter().copied().collect();
    for &vertex in &body.order {
        let (count, outside) = (components[&vertex], outside_edges(body, vertex));
        // 定義6.4(1)。`v` を除くと連結成分は高々2つ。切断点では `γ = d + 2`。
        require(count <= 2 && (count != 2 || outside == 2), || {
            format!("stage 3: cut-vertex condition at {vertex}")
        })?;
        // 定義6.4(2)。`γ ≥ 5`。内部頂点では `γ = d`、境界頂点では `γ > d`。
        let on_boundary = boundary_vertices.contains(&vertex);
        require(
            body.required_degree[&vertex] >= 5 && if on_boundary { outside > 0 } else { outside == 0 },
            || format!("stage 3: required-degree condition at {vertex}"),
        )?;
    }
    // 定義6.4(3)。切断点でない境界頂点についての和 `ρ_K`。
    let ring_size: i64 =
        boundary_vertices.iter().filter(|v| components[v] == 1).map(|&v| outside_edges(body, v) - 1).sum();
    require(ring_size >= 3, || "stage 3: ring size is smaller than 3".into())?;
    Ok(ring_size)
}

/// 辺を順に並べた列。多重辺は1本ずつ記録する。
pub type Edges = Vec<(i64, i64)>;

/// 第4段階（定義7.43(4)）。6.3節の手順で環付きグラフ `S_K` を構成する。
///
/// 手順1。指定面の境界ウォークの `j` 番目の通過（頂点 `b_j`）に、
/// 環の頂点を `q_j` 個並べた列を用意する。切断点なら `q_j = 1`、
/// それ以外なら `q_j = γ_K(b_j) - d_{G_K}(b_j)`（6.3節）。
/// 手順2。各列の末尾と次の列の先頭を1つの頂点にまとめる。列が環をちょうど1周する
/// 条件は `Σ (q_j - 1) = ρ_K`（命題6.8(1)）。定義7.43にはないが、ここで確認する。
/// `p_{1,1}` から環の頂点に、本体で未使用の正の整数を小さい順に付ける。
///
/// 辺は本体の辺、環の辺、各 `b_j` と対応する列の頂点を結ぶ辺（手順4）の順に並べる。
/// 多重辺は別々に記録する。手順3では各列の連続する2頂点を結ぶ。
/// 列どうしは端を共有して環を1周するため、手順3で加える辺は
/// 環を順にたどる1つの閉路の辺に一致する。ここでは閉路の順に記録する。
/// 最後に、`S_K` で本体の各頂点の次数が要求次数に等しいことを確かめる
/// （命題6.8(3)。これも定義7.43には記載がない）。
pub fn complete_ring(body: &Body, boundary: &[i64], ring_size: i64) -> Result<(Vec<i64>, Edges)> {
    let q: Vec<i64> =
        boundary.iter().map(|&v| if is_cut_vertex(body, v) { 1 } else { outside_edges(body, v) }).collect();
    require(q.iter().map(|l| l - 1).sum::<i64>() == ring_size, || {
        "stage 4: endpoint identifications disagree with the ring size".into()
    })?;
    let ring: Vec<i64> = (1..).filter(|n| !body.rotation.contains_key(n)).take(ring_size as usize).collect();
    let mut edges: Vec<(i64, i64)> = Vec::new();
    for (&v, neighbours) in &body.rotation {
        let mut sorted = neighbours.clone();
        sorted.sort();
        edges.extend(sorted.into_iter().filter(|&w| v < w).map(|w| (v, w)));
    }
    edges.extend(shared::plane::darts(&ring));
    let mut start = 0;
    for (&vertex, &length) in boundary.iter().zip(&q) {
        edges.extend((0..length).map(|offset| (vertex, ring[((start + offset) % ring_size) as usize])));
        start += length - 1;
    }
    let mut degrees: BTreeMap<i64, i64> = BTreeMap::new();
    for &(a, b) in &edges {
        *degrees.entry(a).or_default() += 1;
        *degrees.entry(b).or_default() += 1;
    }
    require(
        body.order.iter().all(|v| degrees.get(v).copied().unwrap_or(0) == body.required_degree[v]),
        || "stage 4: body degree differs after completion".into(),
    )?;
    Ok((ring, edges))
}
