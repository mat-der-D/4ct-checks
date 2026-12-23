//! 任意精度の整数。木では小さい整数を使うが、`i64` の範囲外の値は多倍長整数で保持し、
//! オーバーフローによる入力の読み違いを防ぐ。除算では商を0に向かって丸め、剰余もその商に基づく。

use std::cmp::Ordering;
use std::sync::Arc;

use num_bigint_dig::BigInt;
use num_traits::ToPrimitive;

#[derive(Clone, Debug)]
pub enum Integer {
    Small(i64),
    /// 常に `i64` の範囲外の値。
    Big(Arc<BigInt>),
}

use Integer::{Big, Small};

impl Integer {
    fn from_big(value: BigInt) -> Self {
        match value.to_i64() {
            Some(n) => Small(n),
            None => Big(Arc::new(value)),
        }
    }

    fn big(&self) -> BigInt {
        match self {
            Small(n) => BigInt::from(*n),
            Big(b) => (**b).clone(),
        }
    }

    /// `i32` で表せる場合はその値、範囲外なら `None`。
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Small(n) => i32::try_from(*n).ok(),
            Big(_) => None,
        }
    }

    /// 検査で名前や次数に使う `i32` として取り出した値。
    pub fn as_int(&self) -> Result<i32, String> {
        self.as_i32().ok_or_else(|| "integer outside the 32-bit range".into())
    }

    pub fn is_negative(&self) -> bool {
        match self {
            Small(n) => *n < 0,
            Big(b) => b.sign() == num_bigint_dig::Sign::Minus,
        }
    }

    pub fn add(&self, other: &Integer) -> Integer {
        match (self, other) {
            (Small(a), Small(b)) if let Some(s) = a.checked_add(*b) => Small(s),
            _ => Self::from_big(self.big() + other.big()),
        }
    }

    pub fn sub(&self, other: &Integer) -> Integer {
        match (self, other) {
            (Small(a), Small(b)) if let Some(s) = a.checked_sub(*b) => Small(s),
            _ => Self::from_big(self.big() - other.big()),
        }
    }

    /// 0以上の値を掛けた積。
    pub fn mul(&self, factor: i64) -> Integer {
        debug_assert!(factor >= 0);
        match self {
            Small(a) if let Some(p) = a.checked_mul(factor) => Small(p),
            _ => Self::from_big(self.big() * BigInt::from(factor)),
        }
    }

    /// 正の除数で割った商を0に向かって丸めた値。
    pub fn div(&self, divisor: i64) -> Integer {
        debug_assert!(divisor > 0);
        match self {
            Small(a) => Small(a / divisor),
            Big(b) => Self::from_big(&**b / BigInt::from(divisor)),
        }
    }

    /// 正の除数で割った余り。符号は `self` に従う。
    pub fn rem(&self, divisor: i64) -> i64 {
        debug_assert!(divisor > 0);
        match self {
            Small(a) => a % divisor,
            Big(b) => (&**b % BigInt::from(divisor)).to_i64().expect("remainder below the divisor"),
        }
    }

    pub fn plus(&self, n: i64) -> Integer {
        self.add(&Small(n))
    }

    pub fn minus(&self, n: i64) -> Integer {
        self.sub(&Small(n))
    }
}

impl From<i64> for Integer {
    fn from(n: i64) -> Self {
        Small(n)
    }
}

impl From<i32> for Integer {
    fn from(n: i32) -> Self {
        Small(n.into())
    }
}

impl PartialEq for Integer {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Integer {}

impl PartialOrd for Integer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Integer {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Small(a), Small(b)) => a.cmp(b),
            _ => self.big().cmp(&other.big()),
        }
    }
}

impl PartialEq<i64> for Integer {
    fn eq(&self, other: &i64) -> bool {
        matches!(self, Small(n) if n == other)
    }
}

impl PartialOrd<i64> for Integer {
    fn partial_cmp(&self, other: &i64) -> Option<Ordering> {
        Some(match self {
            Small(n) => n.cmp(other),
            Big(_) if self.is_negative() => Ordering::Less,
            Big(_) => Ordering::Greater,
        })
    }
}
