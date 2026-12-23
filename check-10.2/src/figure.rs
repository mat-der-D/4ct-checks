//! 手順(2)。各周辺図 `(s, l, r)` の代表を作り、本書と同じ名前を頂点に付ける。
//! 手順(3)でたどる三辺面もここで求める。

use std::collections::{BTreeMap, BTreeSet};

use shared::plane::{cyclic, face_walks};
use shared::{Result, require};

use crate::interval::{ALL_DEGREES, Interval};

pub type Name = String;
pub type Triangle = Vec<Name>;

/// 周辺図の代表。頂点には本書の名前を付ける。
pub struct Figure {
    /// 初期類型（定義10.29）。名前ごとに次数区間を持つ。
    pub initial: BTreeMap<Name, Interval>,
    /// 各有向辺の右側にある、たどる三辺面の第3の頂点。
    pub tau: BTreeMap<(Name, Name), Name>,
    pub names: BTreeSet<Name>,
    /// 選んだ各頂点で、選んだ隣接頂点だけを残した時計回りの巡回順序から求めた、選んだ頂点の間の辺。
    pub edges: BTreeSet<(Name, Name)>,
    /// カートホイールの三辺面のうち、境界の3頂点をすべて選んだ面について、面を右に見てたどる境界ウォーク。
    pub triangles: BTreeSet<Triangle>,
}

/// スポークの要求次数を指定し、第9章のカートホイール全体の時計回りの巡回順序を求める。
/// 頂点はハブ `v`、スポーク `u_i`、ハット `h_i`、扇頂点 `w_i_j`。
fn cartwheel_rotation(degree: &[i64]) -> BTreeMap<Name, Vec<Name>> {
    let d = degree.len();
    let spokes: Vec<Name> = (1..=d).map(|i| format!("u_{i}")).collect();
    let hats: Vec<Name> = (1..=d).map(|i| format!("h_{i}")).collect();
    let paths: Vec<Vec<Name>> = degree
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let fans = (1..k - 4).map(|j| format!("w_{}_{j}", i + 1));
            std::iter::once(hats[(i + d - 1) % d].clone()).chain(fans).chain([hats[i].clone()]).collect()
        })
        .collect();
    // 閉路 `C_2` 上の各頂点について、対応するスポークの添字とハットかどうかを記録する。
    let rim: Vec<(Name, usize, bool)> = paths
        .iter()
        .enumerate()
        .flat_map(|(i, path)| {
            path[..path.len() - 1].iter().enumerate().map(move |(k, x)| {
                if k == 0 { (x.clone(), (i + d - 1) % d, true) } else { (x.clone(), i, false) }
            })
        })
        .collect();
    let mut rotation = BTreeMap::from([("v".to_string(), spokes.clone())]);
    for (i, spoke) in spokes.iter().enumerate() {
        let mut row = vec!["v".to_string(), spokes[(i + d - 1) % d].clone()];
        row.extend(paths[i].iter().cloned());
        row.push(spokes[(i + 1) % d].clone());
        rotation.insert(spoke.clone(), row);
    }
    for (k, (x, j, hat)) in rim.iter().enumerate() {
        let previous = rim[(k + rim.len() - 1) % rim.len()].0.clone();
        let following = rim[(k + 1) % rim.len()].0.clone();
        let mut row = vec![previous, following];
        if *hat {
            row.push(spokes[(j + 1) % d].clone());
        }
        row.push(spokes[*j].clone());
        rotation.insert(x.clone(), row);
    }
    rotation
}

fn third_vertices<'a>(
    triangles: impl IntoIterator<Item = &'a Triangle>,
) -> Result<BTreeMap<(Name, Name), Name>> {
    let mut result = BTreeMap::new();
    for t in triangles {
        for k in 0..3 {
            let (a, b, c) = (&t[k], &t[(k + 1) % 3], &t[(k + 2) % 3]);
            require(result.insert((a.clone(), b.clone()), c.clone()).is_none(), || {
                format!("figure: two faces on the right of {a} -> {b}")
            })?;
        }
    }
    Ok(result)
}

/// カートホイール全体（`d = 8`）の頂点に本書の名前を付ける。
/// スポークとハットの添字、および扇頂点の第1添字では、8 を `d`、7 を `d-1` と書く。
/// `l = 8` のとき、`u_d` の最後とその1つ前の扇頂点（本書の `w_{d,k_d-5}`、`w_{d,k_d-6}`）は
/// `w_d_last`、`w_d_penultimate` と書く。
fn book_name(x: &str, left: i64) -> Name {
    if left == 8 {
        if x == format!("w_8_{}", left - 5) {
            return "w_d_last".into();
        }
        if x == format!("w_8_{}", left - 6) {
            return "w_d_penultimate".into();
        }
    }
    let mut parts: Vec<&str> = x.split('_').collect();
    if parts.len() > 1 {
        parts[1] = match parts[1] {
            "8" => "d",
            "7" => "d-1",
            other => other,
        };
    }
    parts.join("_")
}

/// たどる三辺面（定義10.38）。`rotation` はカートホイール全体の時計回りの巡回順序、
/// `full_tau` はその各有向辺の右側にある三辺面の第3の頂点。
/// `u_1` の隣接頂点を時計回りに `a_0, ..., a_{d_s-1}`（`v, u_d, h_d, ..., h_1, u_2`）とする。
///
/// 1. `u_1` に接するすべての三辺面を取る。
/// 2. `j = 0, 1, d_s-2, d_s-1` では `a_{j+1} -> a_j` の右側の三辺面を取り、
///    その第3の頂点を `x_j` とする。これは図10.8(a)の太線の各辺を横切って取る面である。
/// 3. それぞれからさらに1面進む。`j = 0, d_s-2` では `a_{j+1} -> x_j` の、
///    `j = 1, d_s-1` では `x_j -> a_j` の右側の三辺面を取る。
fn selected_triangles(
    rotation: &BTreeMap<Name, Vec<Name>>,
    full_tau: &BTreeMap<(Name, Name), Name>,
) -> Vec<Triangle> {
    let sender = "u_1".to_string();
    // 隣接頂点は `a_0, ..., a_{d_s-1}` の `d_s = s` 個。
    let a = &rotation[&sender];
    let n = a.len();
    // 定義10.38(1)。
    let mut reached: Vec<Triangle> =
        (0..n).map(|j| vec![sender.clone(), a[j].clone(), a[(j + 1) % n].clone()]).collect();
    for j in [0, 1, n - 2, n - 1] {
        let (a_j, a_next) = (&a[j], &a[(j + 1) % n]);
        // 定義10.38(2)。`a_{j+1} -> a_j` の右側の三辺面。
        let x_j = &full_tau[&(a_next.clone(), a_j.clone())];
        reached.push(vec![a_next.clone(), a_j.clone(), x_j.clone()]);
        // 定義10.38(3)。`j = 0, d_s-2` では `a_{j+1} -> x_j`、
        // `j = 1, d_s-1` では `x_j -> a_j`。
        let dart = if j == 0 || j == n - 2 { (a_next, x_j) } else { (x_j, a_j) };
        let beyond = full_tau[&(dart.0.clone(), dart.1.clone())].clone();
        reached.push(vec![dart.0.clone(), dart.1.clone(), beyond]);
    }
    reached
}

/// 周辺図 `(s, l, r)` の初期類型（定義10.29）。`names` は周辺埋め込みで用いる名前。
fn initial_case<'a>(
    names: impl IntoIterator<Item = &'a Name>,
    s: i64,
    left: i64,
    right: i64,
) -> BTreeMap<Name, Interval> {
    // 定義10.29。`u_1` には `[s, s]`、ハブには `[8, ∞)` を与える。
    // `u_d` には `l ≤ 7` なら `[l, l]`、`l = 8` なら `[8, ∞)` を与えるため、
    // `upper` は 8 のとき上端なしを返す。`u_2` も同様。ほかは `[5, ∞)`。
    let mut initial: BTreeMap<Name, Interval> = names.into_iter().map(|x| (x.clone(), ALL_DEGREES)).collect();
    let upper = |k: i64| if k == 8 { None } else { Some(k) };
    initial.insert("u_1".into(), (s, Some(s)));
    initial.insert("v".into(), (8, None));
    initial.insert("u_d".into(), (left, upper(left)));
    initial.insert("u_2".into(), (right, upper(right)));
    initial
}

/// `(s, l, r)` の代表カートホイール（定義10.23）と、たどる三辺面（定義10.38、
/// [`selected_triangles`]）を求める。ハブの次数は 8、スポーク `u_1`、`u_d`、`u_2` の
/// 要求次数は順に `s`、`l`、`r`、ほかのスポークは 5。
/// たどる三辺面の頂点に [`book_name`] で名前を付ける。
pub fn build(key: (i64, i64, i64)) -> Result<Figure> {
    let (s, left, right) = key;
    let rotation = cartwheel_rotation(&[s, right, 5, 5, 5, 5, 5, left]);
    let triangles: Vec<Triangle> =
        face_walks(&rotation, &[])?.into_iter().filter(|face| face.len() == 3).collect();
    let full_tau = third_vertices(&triangles)?;

    let reached = selected_triangles(&rotation, &full_tau);
    let used: BTreeSet<&Name> = reached.iter().flatten().collect();

    let names: BTreeMap<&Name, Name> =
        rotation.keys().filter(|x| used.contains(x)).map(|x| (x, book_name(x, left))).collect();
    // 名前を付ける頂点は、定義10.21で選ぶ頂点の集合と一致する必要がある。
    // その個数は `s + 1 + side(l) + side(r)`（命題10.40）。
    // 上で取った三辺面の頂点はすべてこの集合に含まれる（補題10.39）ので、個数が等しければ
    // 集合は一致する。補題10.39は本書で示した結果であり、ここでの検査の対象外である。
    let side = |k: i64| match k {
        5 => 2,
        6 => 3,
        _ => 4,
    };
    let distinct: BTreeSet<&Name> = names.values().collect();
    let expected = s + 1 + side(left) + side(right);
    require(distinct.len() == names.len() && names.len() as i64 == expected, || {
        format!("{}: wrong figure names or vertex count", crate::tuple(key))
    })?;
    // 周辺埋め込みの項目(3)。選んだ各頂点で、選んだ隣接頂点だけを残した時計回りの巡回順序を求める。
    let restricted: BTreeMap<Name, Vec<Name>> = names
        .iter()
        .map(|(x, name)| {
            (
                name.clone(),
                cyclic(&rotation[*x].iter().filter_map(|y| names.get(y).cloned()).collect::<Vec<_>>()),
            )
        })
        .collect();
    let mut edges = BTreeSet::new();
    for (name, around) in &restricted {
        for y in around {
            require(restricted[y].contains(name), || format!("{}: one-sided named edge", crate::tuple(key)))?;
            edges.insert(if name < y { (name.clone(), y.clone()) } else { (y.clone(), name.clone()) });
        }
    }
    let rename = |face: &Triangle| -> Option<Triangle> {
        face.iter().map(|x| names.get(x).cloned()).collect::<Option<Vec<_>>>().map(|f| cyclic(&f))
    };
    // たどる三辺面は定義10.38 で選んだものに限る。配置との対応の照合には、周辺埋め込みで選んだ頂点の間のすべての辺と、境界の3頂点をすべて選んだ三辺面の境界ウォークを使う。
    let selected: BTreeSet<Triangle> = reached.iter().filter_map(rename).collect();
    let tau = third_vertices(&selected)?;
    let visible: BTreeSet<Triangle> = triangles.iter().filter_map(rename).collect();
    // 境界ウォークは、選んだ隣接頂点だけを残した巡回順序と一致する。
    // 三辺面を右に見て `(a, b, c)` とたどると、`b` での時計回りの巡回順序で
    // `c` は `a` の直前に来る。
    for face in &visible {
        for i in 0..3 {
            let (a, b, c) = (&face[i], &face[(i + 1) % 3], &face[(i + 2) % 3]);
            let around = &restricted[b];
            let at = around.iter().position(|y| y == a);
            let before = at.map(|k| &around[(k + around.len() - 1) % around.len()]);
            require(before == Some(c), || {
                format!("{}: face walk disagrees with the clockwise orders", crate::tuple(key))
            })?;
        }
    }
    let initial = initial_case(names.values(), s, left, right);
    Ok(Figure { initial, tau, names: names.into_values().collect(), edges, triangles: visible })
}

#[cfg(test)]
mod tests {
    use super::build;

    /// 周辺図 `(d_s, l, r)`（`d_s` は `6..=8`、`l` と `r` は `5..=8`）の代表48個がすべて作成でき、
    /// 頂点数は命題10.40のとおりで、`u_1`、`v`、`u_d`、`h_1` の初期類型の区間は定義10.29のとおりである。
    #[test]
    fn the_48_figures_build() {
        let side = [0, 0, 0, 0, 0, 2, 3, 4, 4];
        for s in 6..=8 {
            for l in 5..=8 {
                for r in 5..=8 {
                    let figure = build((s, l, r)).unwrap();
                    assert_eq!(figure.names.len() as i64, s + 1 + side[l as usize] + side[r as usize]);
                    assert_eq!(figure.initial["u_1"], (s, Some(s)));
                    assert_eq!(figure.initial["v"], (8, None));
                    assert_eq!(figure.initial["u_d"], (l, if l == 8 { None } else { Some(l) }));
                    assert_eq!(figure.initial["h_1"], (5, None));
                }
            }
        }
    }
}
