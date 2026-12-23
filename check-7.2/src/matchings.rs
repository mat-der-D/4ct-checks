//! 付録Aの整数による手順で候補表を更新する（定義7.31(2)）。
//! 釣り合ったマッチング（定義7.25、命題A.16）ごとに、代表の和（命題A.10）から
//! 型番号と確認欄を求め、定義A.11(2)の判定と○の記入を行う（命題A.9）。
//! マッチングは更新のたびに同じ順で列挙し、候補表に収まらなかったものを
//! 次回から判定の対象外にするため、1個につき1ビットを保持する（命題A.12）。
//!
//! 辺のインデックスは0始まり。本書の辺 `e_i` はインデックス `i - 1` に対応する。
use crate::codes::{self, IN_OLD_SET, MARK_A, MARK_B, MARK_C, MAX_CHOICES, MAX_PAIRS};

/// マッチングの1組 `{i, j}`（`i > j`）と、最初の代表の和や別の代表の和を求めるための
/// 2辺の項の差（命題A.10(2)、(3)）。各差は符号ごとに保持し、インデックス0が「同」、1が「異」。
#[derive(Clone, Copy, Default, Debug)]
pub struct Pair {
    /// 大きい方の辺のインデックス `i`。
    pub high: usize,
    /// 小さい方の辺のインデックス `j`。
    pub low: usize,
    /// 2辺とも色 `d` とした場合から、最初の代表の割り当てに変えたときの項の差。
    pub initial: [i64; 2],
    /// 最初の代表からこの組の割り当てだけを変えたときの項の差。第1組以外では命題A.10(3)の `Δ_F`。
    pub exchange: [i64; 2],
}

/// 最後の辺 `e_ℓ` が組に属するかどうか。属するなら第1組に入る（定義A.7）。
/// これにより、末尾の色 `x` が `d` と等しいかが決まる（命題A.6、命題A.10）。
pub fn uses_last(pairs: &[Pair], ring: usize) -> bool {
    pairs.first().is_some_and(|p| p.high == ring - 1)
}

/// 組の2辺 `(e_i, e_j)` の色に割り当てる数の対（命題A.10）。
/// `all_d` は仮に2辺とも色 `d` とした場合、`before` と `after` は各符号での2通りの割り当てに対応する。
struct PairNumbers {
    all_d: (i64, i64),
    before: [(i64, i64); 2],
    after: [(i64, i64); 2],
}

/// 末尾の辺がどの組にも属さないときは `x = d` なので、`d, u, v` に順に `0, +1, -1` を割り当てる。
const LAST_EDGE_FREE: PairNumbers =
    PairNumbers { all_d: (0, 0), before: [(1, 1), (1, -1)], after: [(-1, -1), (-1, 1)] };
/// 末尾の辺が第1組に属するときは `x = u` なので、`d, u, v` に順に `+1, 0, -1` を割り当てる。
const LAST_EDGE_PAIRED: PairNumbers =
    PairNumbers { all_d: (1, 1), before: [(0, 0), (0, -1)], after: [(-1, -1), (-1, 0)] };

/// 2辺の色に対応する数が `from` から `to` に変わるときの、重み付き和の2辺分の差（命題A.10）。
fn change(lambda: (i64, i64), from: (i64, i64), to: (i64, i64)) -> i64 {
    lambda.0 * (to.0 - from.0) + lambda.1 * (to.1 - from.1)
}

/// 組 `{high, low}` について、末尾の色に応じた数の割り当てから2辺の項の差を求める。
fn pair(high: usize, low: usize, uses_last: bool) -> Pair {
    let lambda = (codes::weight(high), codes::weight(low));
    let row = if uses_last { LAST_EDGE_PAIRED } else { LAST_EDGE_FREE };
    let initial = [0, 1].map(|s| change(lambda, row.all_d, row.before[s]));
    let exchange = [0, 1].map(|s| change(lambda, row.before[s], row.after[s]));
    Pair { high, low, initial, exchange }
}

/// 環の辺の非交差マッチング（定義A.15）を空のマッチングから重複なく列挙する。
///
/// 状態は、辺のインデックスの区間を順に並べたリストとする。区間どうしは重ならない。
/// `[lo, hi]` は本書の辺番号 `lo + 1` から `hi + 1` に当たる。
/// まず現在のマッチングを渡す。これはどの区間にも組を追加しない場合である。
/// 組を追加する場合は、追加する組に使う最大のインデックス `i` とその相手 `j` を選ぶ。
/// 選んだ区間より前の区間は引き続き使え、後ろの区間と `i` より大きい位置は使わずに残す。
/// 選んだ区間を `[lo, j-1]`、`[j+1, i-1]` に置き換える。命題A.16(2)の2区間への分解を、
/// 追加する組のうち最大の辺が大きい順に1組ずつ選ぶ手順に直したもの。追加する組の最大の辺は
/// 一意なので重複はない。各組の大きい方の辺が降順に並び、`pairs[0]` は
/// 組に属する辺のうち番号が最大の辺を含むので、定義A.7の第1組になる。
pub fn enumerate(ring: usize, mut visit: impl FnMut(&[Pair])) {
    fn descend(
        pairs: &mut [Pair; MAX_PAIRS],
        depth: usize,
        intervals: &[(usize, usize)],
        ring: usize,
        visit: &mut impl FnMut(&[Pair]),
    ) {
        visit(&pairs[..depth]);
        for (pos, &(lo, hi)) in intervals.iter().enumerate() {
            for i in lo + 1..=hi {
                for j in lo..i {
                    let uses_last = if depth == 0 { i == ring - 1 } else { uses_last(pairs, ring) };
                    pairs[depth] = pair(i, j, uses_last);
                    let mut next = [(0, 0); MAX_PAIRS];
                    next[..pos].copy_from_slice(&intervals[..pos]);
                    let mut len = pos;
                    if j >= lo + 2 {
                        next[len] = (lo, j - 1);
                        len += 1;
                    }
                    if i >= j + 3 {
                        next[len] = (j + 1, i - 1);
                        len += 1;
                    }
                    descend(pairs, depth + 1, &next[..len], ring, visit);
                }
            }
        }
    }
    descend(&mut [Pair::default(); MAX_PAIRS], 0, &[(0, ring - 1)], ring, &mut visit);
}

/// `k` 組のマッチングの符号。組 `r` の符号はビット `r` で表す（0は「同」、1は「異」）。
/// 先頭の `k - 1` 個は `free` で指定し、最後は `ℓ + k_1` が偶数になるように決める（定義7.25、命題A.16）。
pub fn signs(free: usize, k: usize, ring: usize) -> usize {
    if k == 0 { 0 } else { free | (((free.count_ones() as usize + ring) % 2) << (k - 1)) }
}

/// 最初の代表の重み付き和 `z` と各組の項の差を返す（命題A.10(1)〜(3)）。
/// まず命題A.10の数の割り当てのまま全辺を色 `d` とした場合の和（`d = x` なら0、`d ≠ x` なら全辺の重みの和）を置き、
/// 各組を最初の代表の割り当てに変えたときの2辺の項の差を足して `z` を得る。
/// 第1組以外では、`steps[r]` が組 `F` の割り当てを変えたときの `Δ_F` に当たる。
/// 第1組の色は交換しないため、`steps[0]` は使わない（[`exchange_steps`] を参照）。
#[inline]
pub fn before_exchange(pairs: &[Pair], signing: usize, ring: usize) -> (i64, [i64; MAX_PAIRS]) {
    let mut z0 = if uses_last(pairs, ring) { codes::full_weight(ring) } else { 0 };
    let mut steps = [0; MAX_PAIRS];
    for (i, p) in pairs.iter().enumerate() {
        let s = (signing >> i) & 1;
        z0 += p.initial[s];
        steps[i] = p.exchange[s];
    }
    (z0, steps)
}

/// 第1組を除く各組 `F` の `Δ_F`（定義A.7、命題A.10(3)）。
pub fn exchange_steps(steps: &[i64; MAX_PAIRS], pairs: usize) -> &[i64] {
    &steps[usize::from(pairs > 0)..pairs]
}

/// 代表の和 `z`（`value`）から、対応する確認欄の○を表すビットを求める（命題A.6、命題A.9）。
/// 末尾の辺が組に属さなければ `d = x` なので確認欄 A。属する場合は `d ≠ x` であり、
/// `z > 0` なら確認欄 B、`z < 0` なら確認欄 C、`z = 0` なら B と C。
#[inline]
pub fn mark_for(value: i64, uses_last: bool) -> u8 {
    if !uses_last {
        MARK_A
    } else if value < 0 {
        MARK_C
    } else if value > 0 {
        MARK_B
    } else {
        MARK_B | MARK_C
    }
}

/// 釣り合ったマッチング1つについて定義A.11(2)を行う。
/// 最初の代表の和 `base` から、第1組以外の各組 `F` の `Δ_F`（`steps`）を使って
/// 求めた和の個数を倍々に増やす。空のマッチングで得る和は0だけである（命題A.10(1)、(4)）。
/// 型番号 `|z|` の場所が1つでも更新前の候補の集合 `I_j` になければ、その時点で判定を打ち切る。
/// すべて候補なら各代表に対応する確認欄に○を入れる（命題A.9）。候補を示すビットは変えない。
// `round` 内の大きなクロージャにインライン展開すると、コンパイラがループ変数を
// レジスタでなくメモリに置いたため、インライン展開を抑止する。
#[inline(never)]
pub fn mark(base: i64, steps: &[i64], uses_last: bool, table: &mut [u8]) -> bool {
    if table[base.unsigned_abs() as usize] & IN_OLD_SET == 0 {
        return false;
    }
    let mut values = [0i64; MAX_CHOICES];
    values[0] = base;
    let mut len = 1;
    for &delta in steps {
        let (old, new) = values.split_at_mut(len);
        for (v, &u) in new.iter_mut().zip(old.iter()) {
            *v = u + delta;
            if table[v.unsigned_abs() as usize] & IN_OLD_SET == 0 {
                return false;
            }
        }
        len *= 2;
    }
    for &v in &values[..len] {
        table[v.unsigned_abs() as usize] |= mark_for(v, uses_last);
    }
    true
}

/// 釣り合ったマッチングの個数を数える。各 `k ≥ 1` について、使う `2k` 辺の選び方、
/// それらをすべて組にする非交差マッチングの個数、釣り合う符号の付け方 `2^(k-1)` を掛けて足す。
/// 組の作り方は、先頭の辺の相手を選んでその組の内側と外側に分けることで数える。
/// `ℓ` が偶数なら、組が0個の場合の1を足す（符号と空の場合の条件は命題A.16）。
pub fn count(ring: usize) -> usize {
    let mut nu = [1usize; MAX_PAIRS + 1];
    for k in 1..=MAX_PAIRS {
        nu[k] = (0..k).map(|i| nu[i] * nu[k - 1 - i]).sum();
    }
    let mut binomial = 1;
    let mut sum = usize::from(ring.is_multiple_of(2));
    for j in 1..=ring {
        binomial = binomial * (ring + 1 - j) / j;
        if j % 2 == 0 {
            let k = j / 2;
            sum += binomial * nu[k] * (1 << (k - 1));
        }
    }
    sum
}

/// まだ候補表に収まる可能性のある釣り合ったマッチングを記録する（定義7.27）。
/// 一度収まらなかったものは次回から判定を省ける（命題A.12）ので、そのビットを落としたままにする。
/// ビット位置は、調査を省くものも含め、[`enumerate`] と [`signs`] の一定の順序で決まる。
/// マッチングは保存せず、更新のたびに列挙し直す。
/// 付随する文字列も保持しない。
pub struct StillUsable {
    /// 釣り合ったマッチング1つにつき1ビット。
    bits: Vec<u8>,
    pub total: usize,
}
impl StillUsable {
    pub fn new(ring: usize) -> Self {
        let total = count(ring);
        Self { bits: vec![255; total.div_ceil(8)], total }
    }
    /// まだ判定の対象である釣り合ったマッチングについて定義A.11(2)を行い、
    /// 更新前の候補表に収まった個数を返す。確認欄は初期状態と `codes::retain` の直後に空である。
    pub fn round(
        &mut self,
        ring: usize,
        table: &mut [u8],
        mut trace: Option<&mut Vec<crate::output::Matching>>,
    ) -> usize {
        let mut index = 0;
        let mut usable = 0;
        enumerate(ring, |pairs| {
            if pairs.is_empty() && !ring.is_multiple_of(2) {
                return;
            }
            for free in 0..1usize << pairs.len().saturating_sub(1) {
                let (byte, bit) = (index / 8, 1 << (index % 8));
                index += 1;
                if self.bits[byte] & bit == 0 {
                    continue;
                }
                let signing = signs(free, pairs.len(), ring);
                let (z0, steps) = before_exchange(pairs, signing, ring);
                if mark(z0, exchange_steps(&steps, pairs.len()), uses_last(pairs, ring), table) {
                    usable += 1;
                    if let Some(t) = trace.as_deref_mut() {
                        t.push(trace_matching(pairs, signing, ring));
                    }
                } else {
                    self.bits[byte] &= !bit;
                }
            }
        });
        assert_eq!(index, self.total);
        usable
    }
}

/// 候補表に収まるマッチングの `configuration-1-integer.jsonl` での記録形式。
/// 各組の辺番号（本書の番号）と符号、および各代表の和、型番号、文字列、確認欄の○を表すビットを記録する。
pub fn trace_matching(pairs: &[Pair], signing: usize, ring: usize) -> crate::output::Matching {
    use crate::output::{Associated, Matching};
    let (z0, steps) = before_exchange(pairs, signing, ring);
    let mut values = vec![z0];
    for &delta in exchange_steps(&steps, pairs.len()) {
        let n = values.len();
        for i in 0..n {
            values.push(values[i] + delta);
        }
    }
    Matching {
        pairs: pairs.iter().enumerate().map(|(i, p)| [p.low + 1, p.high + 1, (signing >> i) & 1]).collect(),
        associated: values
            .iter()
            .map(|&v| Associated {
                code: v.unsigned_abs(),
                value: v,
                string: codes::decode(v.unsigned_abs() as usize, ring),
                marks: mark_for(v, uses_last(pairs, ring)),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{count, enumerate, pair};

    /// `count` が、`enumerate` の非交差マッチング（定義A.15）に命題A.16の方法で符号を付けた場合の個数と一致することを確かめる。
    /// 組が `k ≥ 1` 個なら釣り合う符号の付け方を `2^(k-1)` 通り、0個なら `ℓ` が偶数のときだけ1通りと数える。
    #[test]
    fn count_agrees_with_the_enumeration() {
        for ring in 2..=12 {
            let mut listed = 0;
            enumerate(ring, |pairs| match pairs.len() {
                0 => listed += usize::from(ring % 2 == 0),
                k => listed += 1 << (k - 1),
            });
            assert_eq!(listed, count(ring), "ring {ring}");
        }
    }

    /// `d ≠ x` の場合の2辺の項の差を確かめる（命題A.10）。
    /// 「異」の組 `{2,1}` では、2辺とも色 `d` とした状態から最初の割り当てへは−5、もう一方へはさらに−2。
    /// 「同」の組 `{4,3}` の交換では−36、組 `{2,1}` の交換では−4（後者は例A.3の2つの和の差）。
    #[test]
    fn pair_differences() {
        let p = pair(1, 0, true);
        assert_eq!((p.initial[1], p.exchange[1]), (-5, -2));
        assert_eq!(pair(3, 2, true).exchange[0], -36);
        assert_eq!(pair(1, 0, true).exchange[0], -4);
    }
}
