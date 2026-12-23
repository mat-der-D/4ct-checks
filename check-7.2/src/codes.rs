//! 正規化した文字列の型番号と、配列で表した候補表
//! （付録AのA.1節、定義A.11）。
//!
//! Rust のインデックスは0から始まり、本書の辺番号は1から始まる。
//! 辺のインデックス `i` の重みは `λ_{i+1} = 3^i`。
//!
//! 定義A.11の候補であることを示す印と3つの確認欄を、配列の各要素のビットで表す。
//! 値1のビットは候補であることを表す。値2、4、8のビットは
//! それぞれ確認欄 A、B、C に○が入っていることを表す。

/// このプログラムが扱う環サイズの上限は16。公開入力での最大値は
/// `check-7.1/records/run.log` の `ring_vertices` を参照。
/// これより大きい環は `check_record` がエラーにする。
pub const MAX_RING: usize = 16;
/// 1つのマッチングに含まれる組は高々 `ℓ/2` 個。
pub const MAX_PAIRS: usize = MAX_RING / 2;
/// 組数が `k >= 1` のマッチングの代表は `2^(k−1)` 通り（補題A.8）。
/// 空のマッチングの代表は1通りで、型番号は0（命題A.10(1)）。
pub const MAX_CHOICES: usize = 1 << (MAX_PAIRS - 1);
/// 配列の要素で、更新前の候補であることを表すビット（定義A.11）。
pub const IN_OLD_SET: u8 = 1;
/// 確認欄 A の○を表すビット。
pub const MARK_A: u8 = 2;
/// 確認欄 B の○を表すビット。
pub const MARK_B: u8 = 4;
/// 確認欄 C の○を表すビット。
pub const MARK_C: u8 = 8;
/// 3つの確認欄すべてに○が入ったことを表すビットの組合せ。
pub const ALL_MARKS: u8 = MARK_A | MARK_B | MARK_C;
// 固定長の配列に重みをあらかじめ計算しておき、参照ごとの累乗計算を省く。
const WEIGHTS: [i64; MAX_RING + 1] = {
    let mut w = [1; MAX_RING + 1];
    let mut i = 1;
    while i <= MAX_RING {
        w[i] = 3 * w[i - 1];
        i += 1;
    }
    w
};
/// 辺のインデックス `i` の重み `λ_{i+1} = 3^i`（定義A.1）。
pub const fn weight(i: usize) -> i64 {
    WEIGHTS[i]
}
/// 型番号 `0` から `N_ℓ - 1` を添字とする配列の要素数 `N_ℓ`（命題A.3、定義A.11）。
pub fn slots(ring: usize) -> usize {
    ((weight(ring - 1) + 1) / 2) as usize
}
/// 全辺に +1 を割り当てた場合の重み付き和。末尾の色が `d` と異なる場合に
/// 最初の代表の和を求める途中で使う（命題A.10(2)、`before_exchange`）。
pub fn full_weight(ring: usize) -> i64 {
    (weight(ring) - 1) / 2
}

/// 環の辺の色の列 `colours`（色は1、2、3）から型番号を求める（命題A.4(1)）。
/// `λ_ℓ` はそれより前の重みの総和より大きいので、色ごとの重みの和のうち、
/// 末尾の色の和が最大になる。残り2色の和の差の絶対値が `|z|` である。
/// ここでは3色の和を並べ替え、大きい方から2番目の和から最小の和を引く。
pub fn encode(colours: &[u8]) -> usize {
    let mut w = [0; 3];
    for (i, &c) in colours.iter().enumerate() {
        w[usize::from(c - 1)] += weight(i);
    }
    w.sort_unstable();
    (w[1] - w[0]) as usize
}

/// 型番号が `code` の正規化した文字列（文字は A、B、C）を返す（定義A.1、命題A.3）。
/// `decode(encode(c), ℓ)` は `c` を正規化した文字列になる（記録用）。
pub fn decode(mut code: usize, ring: usize) -> String {
    let mut row = Vec::with_capacity(ring);
    for _ in 0..ring {
        match code % 3 {
            0 => {
                row.push(b'A');
                code /= 3;
            }
            1 => {
                row.push(b'B');
                code /= 3;
            }
            _ => {
                row.push(b'C');
                code = code / 3 + 1;
            }
        }
    }
    assert_eq!(code, 0);
    String::from_utf8(row).expect("decoded colours are ASCII A, B, C")
}

/// 定義A.11(3)。候補であり、3つの確認欄すべてに○が入った場所だけを残す。
/// 残す要素を1、それ以外を0にして、次の更新に備えて確認欄を空にし、残った候補の数を返す。
pub fn retain(table: &mut [u8]) -> usize {
    let mut count = 0;
    for slot in table {
        let keep = *slot == (IN_OLD_SET | ALL_MARKS);
        *slot = u8::from(keep);
        count += usize::from(keep);
    }
    count
}

/// 配列と、値が1の要素数を返す。辺の色の和が0となる正規化した文字列の型番号の
/// 場所だけを1にする（命題A.13）。このうち拡張できる型の場所は `check_record` が0にする（命題A.14）。末尾は常に A とし、
/// そこから1文字ずつ決める。初めて使う文字は A、B、C の順にする。
/// A、B、C を置くと、対応する重みの0倍、+1倍、−1倍をそれぞれ型番号に足す。
pub fn proper_table(ring: usize) -> (Vec<u8>, usize) {
    fn fill(table: &mut [u8], n: usize, largest: u8, sum: u8, code: i64, count: &mut usize) {
        if n == 0 {
            if sum == 0 {
                table[code as usize] = IN_OLD_SET;
                *count += 1;
            }
            return;
        }
        for colour in 1..=(largest + 1).min(3) {
            let digit = [0, 1, -1][colour as usize - 1];
            fill(table, n - 1, largest.max(colour), sum ^ colour, code + digit * weight(n - 1), count);
        }
    }
    let mut table = vec![0; slots(ring)];
    let mut count = 0;
    fill(&mut table, ring - 1, 1, 1, 0, &mut count);
    (table, count)
}

#[cfg(test)]
mod tests {
    use super::{IN_OLD_SET, decode, encode, proper_table};

    /// 色1、2、3による環の辺のすべての配色。
    fn colourings(ring: usize) -> Vec<Vec<u8>> {
        (0..3usize.pow(ring as u32))
            .map(|mut n| {
                (0..ring)
                    .map(|_| {
                        let c = (n % 3) as u8 + 1;
                        n /= 3;
                        c
                    })
                    .collect()
            })
            .collect()
    }

    /// 定義7.14の正規化した文字列。末尾から先に現れる色ほど重みの和が大きいので（補題A.2）、
    /// 色ごとの重みの和を降順に並べて A、B、C を割り当てる。
    fn normalized(colours: &[u8]) -> String {
        let mut sums = [(0i64, 1u8), (0, 2), (0, 3)];
        for (i, &c) in colours.iter().enumerate() {
            sums[usize::from(c - 1)].0 += 3i64.pow(i as u32);
        }
        sums.sort_by(|a, b| b.cmp(a));
        let name = |c: u8| b"ABC"[sums.iter().position(|s| s.1 == c).unwrap()];
        String::from_utf8(colours.iter().map(|&c| name(c)).collect()).unwrap()
    }

    #[test]
    fn decode_inverts_encode() {
        for ring in 1..=7 {
            for colours in colourings(ring) {
                assert_eq!(decode(encode(&colours), ring), normalized(&colours), "{colours:?}");
            }
        }
    }

    /// 値が1の要素は、色の XOR が0となる正規化した文字列にちょうど対応する。
    /// A、B、C はそれぞれ1、2、3とする。
    #[test]
    fn proper_table_holds_the_strings_with_colour_sum_zero() {
        for ring in 2..=8 {
            let (table, count) = proper_table(ring);
            let mut wanted: Vec<String> = colourings(ring)
                .iter()
                .filter(|c| c.iter().fold(0, |x, &y| x ^ y) == 0)
                .map(|c| normalized(c))
                .collect();
            wanted.sort();
            wanted.dedup();
            let got: Vec<String> =
                (0..table.len()).filter(|&k| table[k] == IN_OLD_SET).map(|k| decode(k, ring)).collect();
            let mut got_sorted = got.clone();
            got_sorted.sort();
            assert_eq!(got_sorted, wanted, "ring {ring}");
            assert_eq!(count, wanted.len());
        }
    }
}
