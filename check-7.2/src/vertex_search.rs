//! 拡張できる型を効率よく求める手順（7.3節、A.5節「最初の候補表」の命題A.14）。
use crate::body::{Dart, ring_edges};

/// 命題A.14(1)〜(3)。長さ3の閉路の3頂点の色を固定し、その色を持つ `S_K` の適正な4彩色をすべて列挙する。
/// 各彩色について、環の辺 `e_1, ..., e_ℓ` の色の列を `visit` に渡し、呼び出し元で型番号を求める。
/// 頂点の色は0、1、2、3で、和は XOR で求める。辺の色は1、2、3のいずれかになる。
pub fn extending(
    vertex_count: usize,
    edges: &[Dart],
    ring: &[usize],
    mut visit: impl FnMut(&[u8]),
) -> Result<(), String> {
    let mut adj = vec![Vec::new(); vertex_count];
    for &(u, v) in edges {
        adj[u].push(v);
        adj[v].push(u);
    }
    for row in &mut adj {
        row.sort_unstable();
        row.dedup();
    }
    let ring_edges: Vec<_> = ring_edges(ring).collect();
    let (last, first) = ring_edges[0];
    let seed = adj[last]
        .iter()
        .copied()
        .find(|v| !ring.contains(v) && adj[first].binary_search(v).is_ok())
        .ok_or("missing-e1-body-neighbour")?;

    // 命題A.14(2)。色を固定する3頂点を先頭に置く。以降はすでに並べた頂点に
    // 少なくとも1つ隣接する頂点を、並べた隣接頂点の数が最も多いものから選ぶ。
    // 探索中はこの順序を固定する。
    let mut order = vec![last, first, seed];
    let mut ordered = vec![false; vertex_count];
    for &v in &order {
        ordered[v] = true;
    }
    let mut earlier = vec![Vec::new(); vertex_count];
    while order.len() < vertex_count {
        let next = (0..vertex_count)
            .filter(|&v| !ordered[v])
            .max_by_key(|&v| (adj[v].iter().filter(|&&w| ordered[w]).count(), adj[v].len()))
            .unwrap();
        earlier[next].extend(adj[next].iter().copied().filter(|&w| ordered[w]));
        if earlier[next].is_empty() {
            return Err("disconnected-ring-graph".into());
        }
        order.push(next);
        ordered[next] = true;
    }

    // 命題A.14(1)。`e_1` の両端と `seed` に互いに異なる色0、1、2を割り当てる。
    // 3頂点は互いに隣接するので、どの適正な彩色も色名を付け替えればこの割り当てになる。
    // この3頂点の `earlier` を空にしても、必要な彩色は漏れない。
    let mut colours = vec![0; vertex_count];
    colours[last] = 0;
    colours[first] = 1;
    colours[seed] = 2;
    let mut edge_colours = vec![0; ring.len()];
    search(&order[3..], &earlier, &mut colours, &ring_edges, &mut edge_colours, &mut visit);
    Ok(())
}

/// 命題A.14(2)、(3)。頂点を順に調べ、4色のうち先に塗った隣接頂点と異なる色を試す。
/// 全頂点を塗るたびに環の辺の色の列を渡す。
fn search(
    order: &[usize],
    earlier: &[Vec<usize>],
    colours: &mut [u8],
    ring_edges: &[Dart],
    edge_colours: &mut [u8],
    visit: &mut impl FnMut(&[u8]),
) {
    let Some((&v, rest)) = order.split_first() else {
        for (colour, &(u, v)) in edge_colours.iter_mut().zip(ring_edges) {
            *colour = colours[u] ^ colours[v];
        }
        visit(edge_colours);
        return;
    };
    let mut available = 0b1111u8;
    for &w in &earlier[v] {
        available &= !(1 << colours[w]);
    }
    while available != 0 {
        let colour = available.trailing_zeros() as u8;
        available &= available - 1;
        colours[v] = colour;
        search(rest, earlier, colours, ring_edges, edge_colours, visit);
    }
}
