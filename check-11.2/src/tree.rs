//! 類型（名前ごとの次数区間）と木のファイルのバイナリ形式。
//!
//! 木のファイルには、`4CT\x02` とハブの次数に続けて、初期頂点から深さ優先順に
//! 頂点を記録する。頂点の形式は、分岐 `S`、配置 `R`、電荷 `H`、見積もり `E` のいずれか。
//!
//! - `S` は名前と `k_cut` に続けて、子ごとに `<= k_cut` の側を `0`、
//!   `>= k_cut + 1` の側を `1` の1バイトで示し、その部分木を記録する。
//! - `R` は本体の番号を2バイト、符号を1バイトで示し、本体の各頂点に対応する名前を続ける。
//! - `H` は式の個数と、各式の `a`、`b`、`q`、`m` に続けて、式ごとの詳細の木を記録する。
//! - `E` は見積もりで調べる末端を表す。
//!
//! 名前、`k_cut`、`q` はジグザグ符号化し、128進で下位桁から書く。最終バイト以外は
//! 最上位ビットを立てる。ほかの値は1バイト（本体の番号は2バイト）で書く。

use std::collections::BTreeMap;
use std::io::{Read, Write};

use num_bigint_dig::BigInt;

use crate::integer::Integer;

pub type Result<T> = std::result::Result<T, String>;

pub fn require(condition: bool, reason: &str) -> Result<()> {
    if condition { Ok(()) } else { Err(reason.to_string()) }
}

/// 名前 `0..POSITIONS`（ハブ、スポーク、ハット、添字の小さい扇頂点）は配列で、
/// それより大きい名前はマップで保持する。
///
/// 要求次数が確定しているスポークがすべて次数8以下なら、扇頂点 `w_{i,j}` の名前は
/// `(j + 1) d + i` で `j <= 3` である。`d <= 11` なので、名前は最大でも
/// `4 * 11 + 11 = 55` となる。検査ではこの条件を明示的に確認する
/// （`Checker::configuration` の `small`）。条件を満たせば名前はこの配列と `u64` の
/// マスクに収まり、スポークの次数は骨格のキャッシュキーの5進1桁で表せる
/// （`Checker::skeleton` は次数8以下を前提とする）。条件を満たさない類型は
/// `Checker::compare_large_skeleton` で扱い、配列に収まらない名前はマップで保持する。
///
/// 定義11.2の条件(b)と定義11.3の(2)では、要求次数が9以上に確定したスポークに
/// 第4の扇頂点がありうる。生成側では、Steinberger の資料を扱う際の制限として
/// `(1..=3).contains(&fan)` で第4の扇頂点を拒否する。公開された資料にそれ以上の
/// 扇頂点を要するものはなく、検査側にはこの制限がない。
pub const POSITIONS: usize = 56;

#[derive(Clone, Debug, PartialEq)]
pub struct Interval {
    pub lo: Integer,
    pub hi: Option<Integer>,
}

impl Default for Interval {
    fn default() -> Self {
        Interval { lo: Integer::from(5), hi: None }
    }
}

impl Interval {
    pub fn new(lo: impl Into<Integer>, hi: Option<Integer>) -> Self {
        Interval { lo: lo.into(), hi }
    }

    pub fn fixed(&self) -> bool {
        self.hi.as_ref().is_some_and(|h| *h == self.lo)
    }

    pub fn empty(&self) -> bool {
        self.hi.as_ref().is_some_and(|h| self.lo > *h)
    }
}

/// 類型は名前ごとの次数区間を持つ。記録のない名前の次数区間は `[5, ∞)` とし、
/// 扇頂点の名前が類型にあるかは別に確かめる。
#[derive(Clone, Debug)]
pub struct Case {
    pub ordinary: [Interval; POSITIONS],
    larger: BTreeMap<Integer, Interval>,
}

static UNRESTRICTED: std::sync::LazyLock<Interval> = std::sync::LazyLock::new(Interval::default);

impl Default for Case {
    fn default() -> Self {
        Self::new()
    }
}

impl Case {
    pub fn new() -> Self {
        Case { ordinary: std::array::from_fn(|_| Interval::default()), larger: BTreeMap::new() }
    }

    pub fn get(&self, p: &Integer) -> Result<&Interval> {
        if *p < POSITIONS as i64 {
            let index = usize::try_from(p.as_int()?).map_err(|_| "array index out of range".to_string())?;
            return Ok(&self.ordinary[index]);
        }
        Ok(self.larger.get(p).unwrap_or(&UNRESTRICTED))
    }

    pub fn set(&mut self, p: &Integer, interval: Interval) -> Result<()> {
        if *p < POSITIONS as i64 {
            let index = usize::try_from(p.as_int()?).map_err(|_| "array index out of range".to_string())?;
            self.ordinary[index] = interval;
        } else if interval.lo == 5 && interval.hi.is_none() {
            self.larger.remove(p);
        } else {
            self.larger.insert(p.clone(), interval);
        }
        Ok(())
    }
}

/// 1バイトずつ読み込む木のバイト列。
pub trait Source {
    /// 次のバイト。末尾に達したら `None`。
    fn byte(&mut self) -> Result<Option<u8>>;

    fn get(&mut self) -> Result<u8> {
        self.byte()?.ok_or_else(|| "truncated tree".to_string())
    }

    fn integer(&mut self) -> Result<Integer> {
        let first = self.get()?;
        if first & 128 == 0 {
            let half = i64::from(first / 2);
            return Ok(Integer::from(if first & 1 == 1 { -half - 1 } else { half }));
        }
        let mut digits = vec![first & 127];
        let mut byte = first;
        while byte & 128 != 0 {
            byte = self.get()?;
            digits.push(byte & 127);
        }
        let zigzag = if digits.len() <= 9 {
            let bits = digits.iter().rev().fold(0u64, |acc, &digit| acc * 128 + u64::from(digit));
            let half = Integer::from((bits / 2) as i64);
            return Ok(if bits % 2 == 1 { Integer::from(0).sub(&half).minus(1) } else { half });
        } else {
            digits.iter().rev().fold(BigInt::from(0), |acc, &digit| acc * 128 + BigInt::from(digit))
        };
        let odd = &zigzag % 2 == BigInt::from(1);
        let half: BigInt = zigzag / 2;
        let value = if odd { -half - 1 } else { half };
        Ok(match num_traits::ToPrimitive::to_i64(&value) {
            Some(n) => Integer::from(n),
            None => Integer::Big(std::sync::Arc::new(value)),
        })
    }
}

/// ファイルから読み込む木と、読み込んだバイト列の SHA-256。
/// 部分木を別のスレッドに渡すため、読み込みながらバイト列を保持できる。
pub struct FileSource {
    path: std::path::PathBuf,
    reader: std::io::BufReader<std::fs::File>,
    buffer: Vec<u8>,
    next: usize,
    hasher: sha2::Sha256,
    pub capture: Option<Vec<u8>>,
}

impl FileSource {
    pub fn open(path: &std::path::Path) -> Result<Self> {
        let file =
            std::fs::File::open(path).map_err(|e| format!("cannot open tree {}: {e}", path.display()))?;
        let reader = std::io::BufReader::with_capacity(1 << 20, file);
        let path = path.to_path_buf();
        Ok(FileSource {
            path,
            reader,
            buffer: Vec::new(),
            next: 0,
            hasher: sha2::Digest::new(),
            capture: None,
        })
    }

    /// ここまでに読み込んだバイト列の SHA-256。
    pub fn digest(self) -> String {
        shared::evidence::hex(&sha2::Digest::finalize(self.hasher))
    }
}

impl Source for FileSource {
    fn byte(&mut self) -> Result<Option<u8>> {
        if self.next == self.buffer.len() {
            self.buffer.resize(1 << 16, 0);
            let n = self
                .reader
                .read(&mut self.buffer)
                .map_err(|e| format!("cannot read tree {}: {e}", self.path.display()))?;
            self.buffer.truncate(n);
            self.next = 0;
            if n == 0 {
                return Ok(None);
            }
            sha2::Digest::update(&mut self.hasher, &self.buffer);
        }
        let byte = self.buffer[self.next];
        self.next += 1;
        if let Some(capture) = &mut self.capture {
            capture.push(byte);
        }
        Ok(Some(byte))
    }
}

/// メモリに保持した部分木のバイト列。
pub struct SliceSource<'a> {
    pub bytes: &'a [u8],
}

impl Source for SliceSource<'_> {
    fn byte(&mut self) -> Result<Option<u8>> {
        let Some((&first, rest)) = self.bytes.split_first() else { return Ok(None) };
        self.bytes = rest;
        Ok(Some(first))
    }
}

/// 木を書き出すためにバイトと整数をメモリに格納する。
#[derive(Default)]
pub struct Sink {
    pub bytes: Vec<u8>,
}

impl Sink {
    /// `value` の下位8ビットを1バイトとして書く。
    pub fn put(&mut self, value: i64) {
        self.bytes.push(value as u8);
    }

    pub fn integer(&mut self, value: &Integer) -> Result<()> {
        let mut bits =
            if value.is_negative() { Integer::from(0).sub(&value.mul(2)).minus(1) } else { value.mul(2) };
        while bits >= 128 {
            self.put(bits.rem(128) | 128);
            bits = bits.div(128);
        }
        self.put(i64::from(bits.as_int()?));
        Ok(())
    }
}

/// 木を書き出すファイル。
pub struct TreeFile {
    writer: std::io::BufWriter<std::fs::File>,
}

impl TreeFile {
    /// 呼び出し側がこの木のために作成したばかりの `file` に書き込む。
    pub fn new(file: std::fs::File) -> Self {
        TreeFile { writer: std::io::BufWriter::with_capacity(1 << 20, file) }
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.writer.write_all(bytes).map_err(|e| format!("cannot write tree: {e}"))
    }

    pub fn close(self) -> Result<()> {
        let file = self.writer.into_inner().map_err(|e| format!("cannot finish tree: {}", e.error()))?;
        file.sync_all().map_err(|e| format!("cannot finish tree: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use num_bigint_dig::BigInt;

    use super::{Sink, SliceSource, Source};
    use crate::integer::Integer;

    /// `Sink::integer` と `Source::integer` は互いに逆の処理になる。
    /// 1バイト、複数バイト、64ビット、多倍長の各形式で確かめる。
    #[test]
    fn integers_round_trip() {
        let big = Integer::Big(std::sync::Arc::new(BigInt::from(i64::MAX) * 1000 + 7));
        let negative_big = Integer::from(0).sub(&big);
        let mut values: Vec<Integer> = [0, 1, -1, 63, -63, 64, -64, 1000, -1000, i64::MIN, i64::MAX]
            .into_iter()
            .map(Integer::from)
            .collect();
        values.extend([big, negative_big]);
        let mut sink = Sink::default();
        for value in &values {
            sink.integer(value).unwrap();
        }
        assert_eq!(sink.bytes[0], 0);
        let mut source = SliceSource { bytes: &sink.bytes };
        for value in &values {
            assert_eq!(source.integer().unwrap(), *value);
        }
        assert!(source.byte().unwrap().is_none());
    }
}
