//! 次数区間 `[low, high]`。上端が `None` なら上端なし。

pub type Interval = (i64, Option<i64>);

pub const ALL_DEGREES: Interval = (5, None);

pub fn intersect(a: Interval, b: Interval) -> Interval {
    let high = match (a.1, b.1) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    };
    (a.0.max(b.0), high)
}

pub fn is_empty((low, high): Interval) -> bool {
    high.is_some_and(|h| h < low)
}
