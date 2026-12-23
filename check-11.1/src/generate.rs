//! 定義11.24の手順で表を作る。ハブの次数 `d` を `5` から `11` まで取り、各符号付き規則を
//! 根の辺の両方向（流入では終点、流出では始点をハブとする）について骨格上でたどる。
//! スポークの要求次数が確定したら扇を加え、スポークの扇の三辺面が見つからなければ
//! そのスポークの要求区間を分ける。
//!
//! 表を作るときは、スポークの要求次数によらない部分に扇を加えて骨格を作り、規則の位置ごとに次数区間を持つ。
//! 検査側（`columns.rs`）ではカートホイールから両ハットを結ぶ辺を除いて骨格を作り、
//! 名前ごとに区間を持つ。

use std::collections::BTreeMap;

use shared::rules::{Rule, Sign, Signed};
use shared::{Result, require};

use crate::table::Column;
use crate::table::Decision;

/// 三辺面を加えるたびに、その三辺面を右側に見る有向辺をキーとして骨格を組み立てる。
struct Skeleton {
    d: i64,
    third: BTreeMap<(i64, i64), i64>,
    fixed: Vec<i64>,
}

impl Skeleton {
    fn new(d: i64) -> Result<Self> {
        let mut skeleton = Skeleton { d, third: BTreeMap::new(), fixed: Vec::new() };
        for i in 1..=d {
            let following = i % d + 1;
            skeleton.triangle(0, i, following)?;
            skeleton.triangle(following, i, d + i)?;
        }
        Ok(skeleton)
    }

    fn triangle(&mut self, a: i64, b: i64, c: i64) -> Result<()> {
        for (edge, vertex) in [((a, b), c), ((b, c), a), ((c, a), b)] {
            require(self.third.insert(edge, vertex).is_none(), || {
                format!("two right triangles on {edge:?}")
            })?;
        }
        Ok(())
    }

    fn draw_fan(&mut self, i: i64, k: i64) -> Result<()> {
        require(!self.fixed.contains(&i), || format!("spoke {i} fixed twice"))?;
        self.fixed.push(i);
        let d = self.d;
        let path: Vec<i64> = std::iter::once(d + (i - 2).rem_euclid(d) + 1)
            .chain((2..k - 3).map(|block| block * d + i))
            .chain([d + i])
            .collect();
        for pair in path.windows(2) {
            self.triangle(i, pair[0], pair[1])?;
        }
        Ok(())
    }
}

type Intervals = BTreeMap<i64, (i64, Option<i64>)>;

struct Walk<'a> {
    d: i64,
    record: i64,
    signed: Signed,
    inflow: bool,
    spoke: i64,
    order: &'a [i64],
    parents: BTreeMap<i64, (i64, i64)>,
    columns: Vec<Column>,
}

impl Walk<'_> {
    fn drawing(&self, image: &[(i64, i64)], intervals: &Intervals) -> Result<Skeleton> {
        let mut result = Skeleton::new(self.d)?;
        for (i, name) in image {
            let (lo, hi) = intervals[i];
            if (1..=self.d).contains(name) && Some(lo) == hi {
                result.draw_fan(*name, lo)?;
            }
        }
        Ok(result)
    }

    /// `image` には、対応先が決まった順に位置を並べる。
    fn walk(
        &mut self,
        index: usize,
        image: Vec<(i64, i64)>,
        intervals: Intervals,
        splits: Vec<[i64; 2]>,
    ) -> Result<()> {
        let d = self.d;
        let at = |p: i64| image.iter().find(|(q, _)| *q == p).map(|(_, x)| *x).expect("placed");
        if index == self.order.len() {
            let requirements = std::iter::once(&self.spoke)
                .chain(self.order)
                .map(|i| (at(*i), intervals[i].0, intervals[i].1))
                .collect();
            let mut map: Vec<[i64; 2]> = image.iter().map(|&(i, x)| [i, x]).collect();
            map.sort();
            self.columns.push(Column {
                degree: d,
                record: self.record,
                signed: self.signed,
                inflow: self.inflow,
                splits,
                requirements,
                representative_map: map,
            });
            return Ok(());
        }
        let i = self.order[index];
        let (a, b) = self.parents[&i];
        let dart = if self.signed.sign == Sign::Plus { (at(a), at(b)) } else { (at(b), at(a)) };
        if let Some(&third) = self.drawing(&image, &intervals)?.third.get(&dart) {
            // 第3の名前がハブの名前か、すでに列に記した名前なら、列を捨てる（定義11.24の(3)）。
            if !image.iter().any(|(_, x)| *x == third) {
                let mut next = image.clone();
                next.push((i, third));
                self.walk(index + 1, next, intervals, splits)?;
            }
            return Ok(());
        }
        // スポークの扇の三辺面が見つからないので、そのスポークの要求区間を分ける。
        let (u, v) = dart;
        let previous_hat = |s: i64| d + (s - 2).rem_euclid(d) + 1;
        let name = if (1..=d).contains(&u) && v == previous_hat(u) { u } else { v };
        require(
            (1..=d).contains(&name) && (dart == (name, previous_hat(name)) || dart == (d + name, name)),
            || format!("no right triangle at position {i} on {dart:?}"),
        )?;
        let pos =
            image.iter().find(|(_, x)| *x == name).map(|(p, _)| *p).expect("a spoke on the dart is placed");
        let (lo, hi) = intervals[&pos];
        let hi = hi
            .filter(|&h| h != lo)
            .ok_or_else(|| format!("cannot split the requirement at position {pos}"))?;
        for k in lo..=hi {
            let mut child = intervals.clone();
            child.insert(pos, (k, Some(k)));
            let mut more = splits.clone();
            more.push([pos, k]);
            self.walk(index, image.clone(), child, more)?;
        }
        Ok(())
    }
}

/// ハブの次数が条件を満たすかどうかの判定結果と、得られた列。
pub fn generate(rules: &BTreeMap<i64, Rule>) -> Result<(Vec<Decision>, Vec<Column>)> {
    let (mut decisions, mut columns) = (Vec::new(), Vec::new());
    for d in 5..=11 {
        for (record, signed) in crate::table::signed_rules() {
            let rule = &rules[&signed.number];
            let degrees: Intervals = rule.degree_intervals.iter().map(|&(i, lo, hi)| (i, (lo, hi))).collect();
            for (inflow, hub, spoke) in [(true, rule.target, rule.source), (false, rule.source, rule.target)]
            {
                let (lo, hi) = degrees[&hub];
                let eligible = lo <= d && hi.is_none_or(|h| d <= h);
                decisions.push((d, record, inflow, eligible));
                if !eligible {
                    continue;
                }
                let mut walk = Walk {
                    d,
                    record,
                    signed,
                    inflow,
                    spoke,
                    order: &rule.addition_order,
                    parents: rule.parents.iter().map(|&(i, a, b)| (i, (a, b))).collect(),
                    columns: Vec::new(),
                };
                walk.walk(0, vec![(hub, 0), (spoke, 1)], degrees.clone(), Vec::new())?;
                columns.extend(walk.columns);
            }
        }
    }
    Ok((decisions, columns))
}
