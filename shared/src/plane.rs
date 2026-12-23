//! 平面埋め込みの各面の巡回列（7.9.1節）。定義7.35に従い、次の有向辺をたどる。
//! 有向辺は `(u, v)` で表す。
//! `u` から `v` に着いたら、面を右に見て進むには、
//! `v` での時計回りの巡回順序で `u` の1つ前の隣接頂点へ進む。

use std::collections::{BTreeMap, BTreeSet};

use crate::Result;

/// 各有向辺 `(u, v)` から右側の面に沿って進む、定義7.35の次の有向辺。
pub fn successors<V: Ord + Clone>(clockwise: &BTreeMap<V, Vec<V>>) -> BTreeMap<(V, V), (V, V)> {
    let mut successor = BTreeMap::new();
    for (v, neighbours) in clockwise {
        for (i, u) in neighbours.iter().enumerate() {
            let previous = &neighbours[(i + neighbours.len() - 1) % neighbours.len()];
            successor.insert((u.clone(), v.clone()), (v.clone(), previous.clone()));
        }
    }
    successor
}

/// それぞれの巡回列を求める。まず `first` にある有向辺を順に、
/// 次に残りの有向辺を昇順に起点としてたどる。列には各有向辺の始点を並べる。
/// 隣接関係が対称でない場合（`v` の列に `u` があり、`u` の列に `v` がない場合）は、
/// パニックを起こさずエラーを返す。
pub fn face_walks<V: Ord + Clone + std::fmt::Debug>(
    clockwise: &BTreeMap<V, Vec<V>>,
    first: &[(V, V)],
) -> Result<Vec<Vec<V>>> {
    let successor = successors(clockwise);
    let mut remaining: BTreeSet<(V, V)> = successor.keys().cloned().collect();
    let mut faces = Vec::new();
    for start in first.iter().chain(successor.keys()) {
        if !remaining.contains(start) {
            continue;
        }
        let (mut dart, mut walk) = (start.clone(), Vec::new());
        while remaining.remove(&dart) {
            walk.push(dart.0.clone());
            // `dart` は `remaining` から取り出せたので、`successor` のキーにある。
            // 隣接関係が対称でなければ、次の有向辺がキーにないことがある。
            // その場合はループを抜け、下の判定で巡回列が閉じていないことが分かる。
            dart = successor[&dart].clone();
        }
        if dart != *start {
            return Err(format!("inconsistent rotation at dart {dart:?}"));
        }
        faces.push(walk);
    }
    Ok(faces)
}

/// 始点をずらして最小になる列を返す。同じ巡回列であれば同じ結果になる。
pub fn cyclic<V: Ord + Clone>(walk: &[V]) -> Vec<V> {
    (0..walk.len()).map(|i| [&walk[i..], &walk[..i]].concat()).min().unwrap_or_default()
}

/// 閉ウォークで連続する頂点の対。末尾と先頭の対も含む。
pub fn darts<V: Clone>(walk: &[V]) -> impl Iterator<Item = (V, V)> + '_ {
    walk.iter().zip(walk.iter().cycle().skip(1)).map(|(a, b)| (a.clone(), b.clone()))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::face_walks;

    #[test]
    fn a_triangle_has_two_walks_and_an_asymmetric_rotation_fails() {
        let triangle = BTreeMap::from([(1, vec![2, 3]), (2, vec![3, 1]), (3, vec![1, 2])]);
        let walks = face_walks(&triangle, &[(1, 3)]).unwrap();
        assert_eq!(walks.len(), 2);
        assert_eq!(walks[0], vec![1, 3, 2]);
        // 頂点1の列に2があり、頂点2の列に1がない。
        let asymmetric = BTreeMap::from([(1, vec![2, 3]), (2, vec![3]), (3, vec![1, 2])]);
        assert!(face_walks(&asymmetric, &[]).is_err());
    }
}
