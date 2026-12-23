//! 1つの次数に対する木について、計算機検査11.2の項目(1)〜(4)を確かめる。
//!
//! 基盤の木（コードでは `outer`）は1つのスレッドで読み込み、分岐をたどり（項目(1)）、
//! 配置を照合する（項目(2)）。電荷で調べる末端は、そこに付いた詳細の木
//! （コードとログでは `own`）も含めて、類型のコピーとともにワーカーに渡す。ワーカーは式（項目(3)）、
//! 詳細の木の分岐（項目(1)）、配置（項目(2)）、見積もり（項目(4)）を確かめる。
//!
//! - 項目(1)：[`Checker::root`] が定義11.3の(1)の初期類型を作り、
//!   `Checker::walk` と `Checker::split` が定義11.3の(2)の分岐を確かめる。
//! - 項目(2)：命題11.10の条件(1)〜(3)は、`Checker::read_configuration` と
//!   [`Checker::configuration`] で確かめる。骨格との照合には `Checker::compare_small_skeleton`
//!   （骨格は `Checker::skeleton` が返す）または `Checker::compare_large_skeleton` を使う。
//! - 項目(3)：命題11.20の条件(1)、(2)は `Checker::charge` と [`Checker::cover`] で確かめる。
//! - 項目(4)：定義11.21の「見積もりで調べる末端」の条件は `Detail::leaf`、[`Checker::estimate`]、
//!   `Checker::estimate_spoke` で確かめ、定義11.18の見積もりには表11.2の値を使う。
//!
//! 残りの `Checker::check`、`Checker::work`、`skip_own`、`skip_charge`、`Failures`、`Chained`、
//! `OuterRun` は、処理をスレッドに分配し、ファイル順で最初のエラーを報告するだけである。

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, mpsc};

use crate::inputs::{Body, Column};
use crate::integer::Integer;
use crate::tree::{Case, FileSource, Interval, POSITIONS, Result, SliceSource, Source, require};

/// 列にある名前と要求区間の組 `(name, low, high)`。
pub type Demand = (i64, i64, Option<i64>);

/// 表から取り、スポーク `u_i` に合わせた区間付き規則（定義11.16）。
/// `contribution` は流入なら `+1`、流出なら `-1`。
pub struct Term {
    pub contribution: i64,
    pub demands: Vec<Demand>,
}

/// 類型で名前 `p` に与えた次数区間。
#[inline]
fn interval_of(case: &Case, p: i64) -> Result<&Interval> {
    if (p as usize) < POSITIONS { Ok(&case.ordinary[p as usize]) } else { case.get(&p.into()) }
}

/// 類型の次数区間 `actual` と要求区間 `[lo, hi]` が交わらない。
#[inline]
fn disjoint(actual: &Interval, lo: i64, hi: Option<i64>) -> bool {
    actual.hi.as_ref().is_some_and(|h| *h < lo) || hi.is_some_and(|h| actual.lo > h)
}

/// 類型の次数区間 `actual` が要求区間 `[lo, hi]` に含まれる。
#[inline]
fn contained(actual: &Interval, lo: i64, hi: Option<i64>) -> bool {
    actual.lo >= lo && hi.is_none_or(|h| actual.hi.as_ref().is_some_and(|ah| *ah <= h))
}

/// 電荷で調べる末端の式 `E_ℓ` とその上限 `q`、重み `m`。`a`、`b` はスポークの添字で、`a == b` なら式は `B_a`、異なれば `B_a + B_b`。
#[derive(Clone, Debug)]
pub struct Expression {
    pub a: i64,
    pub b: i64,
    pub q: Integer,
    pub multiplicity: i64,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Counts {
    pub outer_splits: u64,
    pub configs: u64,
    pub charges: u64,
    pub own_trees: u64,
    pub own_splits: u64,
    pub own_configs: u64,
    pub estimates: u64,
    pub singleton_estimates: u64,
    pub depth: i64,
    pub own_depth: i64,
}

impl Counts {
    fn merge(&mut self, other: &Counts) {
        self.outer_splits += other.outer_splits;
        self.configs += other.configs;
        self.charges += other.charges;
        self.own_trees += other.own_trees;
        self.own_splits += other.own_splits;
        self.own_configs += other.own_configs;
        self.estimates += other.estimates;
        self.singleton_estimates += other.singleton_estimates;
        self.depth = self.depth.max(other.depth);
        self.own_depth = self.own_depth.max(other.own_depth);
    }
}

/// 要求次数が確定しているスポークがすべて次数8以下の類型の骨格。
/// 辺をビットマスクで表し、各有向辺の右側の三辺面の第3の頂点を保持する。
struct Graph {
    edges: [u64; POSITIONS],
    third: Box<[[i8; POSITIONS]; POSITIONS]>,
}

impl Graph {
    fn new() -> Self {
        Graph { edges: [0; POSITIONS], third: Box::new([[-1; POSITIONS]; POSITIONS]) }
    }

    fn edge(&mut self, a: usize, b: usize) {
        self.edges[a] |= 1 << b;
        self.edges[b] |= 1 << a;
    }

    fn face(&mut self, a: usize, b: usize, c: usize) {
        self.edge(a, b);
        self.edge(b, c);
        self.edge(c, a);
        self.third[a][b] = c as i8;
        self.third[b][c] = a as i8;
        self.third[c][a] = b as i8;
    }
}

/// 作成済みの骨格を、スポークの確定した要求次数をキーに保持する。
/// キャッシュはスレッドごとに1つで、最大512件。上限に達したら空にする。
#[derive(Default)]
pub struct Skeletons(HashMap<u32, Graph>);

pub struct Checker {
    pub d: i64,
    pub bodies: std::sync::Arc<Vec<Body>>,
    pub terms: Vec<Term>,
    /// スポークごとに、表の順に並べた区間付き規則。
    pub ordinals: [Vec<usize>; 12],
    /// スポークごとに、表の行番号に対応する区間付き規則。対応する規則がない場合もある。
    pub term_index: [Vec<Option<usize>>; 12],
}

impl Checker {
    /// ハブの次数 `d` に対応する表の各区間付き規則をスポークごとに合わせ、`Term` に格納する。
    pub fn new(d: i64, bodies: std::sync::Arc<Vec<Body>>, columns: &[Column]) -> Result<Self> {
        require((5..=11).contains(&d) && bodies.len() == 2822, "input degree or body count")?;
        let mut checker = Checker {
            d,
            bodies,
            terms: Vec::new(),
            ordinals: Default::default(),
            term_index: Default::default(),
        };
        for column in columns {
            require(column.number > 0, "invalid column number")?;
            for spoke in 1..=d {
                let demands = column
                    .demands
                    .iter()
                    .map(|&(p, lo, hi)| (checker.rotate(p, spoke - 1), lo, hi))
                    .collect();
                let index = &mut checker.term_index[spoke as usize];
                if index.len() <= column.number {
                    index.resize(column.number + 1, None);
                }
                require(index[column.number].is_none(), "duplicate column number")?;
                index[column.number] = Some(checker.terms.len());
                checker.ordinals[spoke as usize].push(checker.terms.len());
                checker.terms.push(Term { contribution: column.contribution, demands });
            }
        }
        Ok(checker)
    }

    /// ハブの次数 `d` の初期類型（定義11.3の(1)）。ハブに `[d, d]`、
    /// ほかの名前すべてに `[5, ∞)` を与える。
    pub fn root(&self) -> Case {
        let mut case = Case::new();
        case.ordinary[0] = Interval::new(self.d, Some(Integer::from(self.d)));
        case
    }

    /// `i + 1` を `d` で巡回させたスポークの添字。範囲は `1..=d`。
    pub fn wrap(&self, i: i64) -> i64 {
        i.rem_euclid(self.d) + 1
    }

    /// 名前 `p` をスポーク `shift` 個分ずらす（定義11.16で `shift = i - 1`）。
    /// スポークとハットの添字、および扇頂点の第1の添字に `shift` を足し、
    /// `d` を法として巡回させる。ハブの名前は変えない。
    pub fn rotate(&self, p: i64, shift: i64) -> i64 {
        if p == 0 { 0 } else { ((p - 1) / self.d) * self.d + self.wrap(p - 1 + shift) }
    }

    pub fn prev(&self, i: i64) -> i64 {
        self.wrap(i - 2)
    }

    /// 名前 `p` が類型にあるかを判定する（定義11.2の条件(b)、定義11.3の(2)）。
    /// ハブ、スポーク、ハットは常にあり、扇頂点 `w_{i,j}` の名前 `(j + 1) d + i` は
    /// `u_i` の次数区間が `[k, k]` で `j <= k - 5` のときにある。
    pub fn available_int(&self, case: &Case, p: i64) -> bool {
        if p < 0 {
            return false;
        }
        if p <= 2 * self.d {
            return true;
        }
        let range = &case.ordinary[self.wrap(p - 1) as usize];
        range.fixed() && range.lo.minus(5) >= (p - 1) / self.d - 1
    }

    /// 任意の大きさの名前に対して [`Checker::available_int`] と同じ判定を行う。
    pub fn available(&self, case: &Case, p: &Integer) -> bool {
        if p.is_negative() {
            return false;
        }
        if let Some(small) = p.as_i32().filter(|&n| (n as usize) < POSITIONS) {
            return self.available_int(case, i64::from(small));
        }
        let spoke = p.minus(1).rem(self.d) + 1;
        let range = &case.ordinary[spoke as usize];
        range.fixed() && p.minus(1).div(self.d).minus(1) <= range.lo.minus(5)
    }

    /// 要求次数が確定しているスポークがすべて次数8以下の類型の骨格。
    /// スレッドごとのキャッシュにあればそれを返し、なければ [`Checker::draw_skeleton`] で作る。
    fn skeleton<'a>(&self, case: &Case, cache: &'a mut Skeletons) -> &'a Graph {
        let key = self.skeleton_key(case);
        if cache.0.len() >= 512 && !cache.0.contains_key(&key) {
            cache.0.clear();
        }
        cache.0.entry(key).or_insert_with(|| self.draw_skeleton(case))
    }

    /// 骨格のキャッシュのキー。スポーク `u_1, …, u_d` の確定した要求次数から4を引いた値
    /// （確定していなければ `0`）を、5進数の各桁とする。
    fn skeleton_key(&self, case: &Case) -> u32 {
        let mut key = 0u32;
        for i in 1..=self.d as usize {
            let range = &case.ordinary[i];
            let digit =
                if range.fixed() { range.lo.as_int().expect("degree at most 8") as u32 - 4 } else { 0 };
            key = key * 5 + digit;
        }
        key
    }

    /// 要求次数が確定しているスポークがすべて次数8以下の類型の骨格を作る。
    /// 定義9.7のグラフから、要求次数が確定していないスポークの扇を除く。
    /// 名前が配列と `u64` のマスクに収まり、5進数のキーを使える理由は [`POSITIONS`] を参照。
    fn draw_skeleton(&self, case: &Case) -> Graph {
        let d = self.d as usize;
        let mut g = Graph::new();
        let wrap = |i: usize| self.wrap(i as i64) as usize;
        for i in 1..=d {
            g.face(0, i, wrap(i));
            g.face(i, d + i, wrap(i));
            let range = &case.ordinary[i];
            if range.fixed() {
                let mut last = d + self.prev(i as i64) as usize;
                let fans = range.lo.as_int().expect("degree at most 8") - 5;
                for j in 1..=fans as usize {
                    let fan = (j + 1) * d + i;
                    g.face(i, last, fan);
                    last = fan;
                }
                g.face(i, last, d + i);
            }
        }
        g
    }

    /// 要求次数が8を超える値に確定したスポークがある類型で、
    /// 対応先どうしの辺の有無と非指定三辺面を照合するのに必要な、骨格の三辺面を列挙する。
    fn touched_triangles(&self, case: &Case, image: &[Integer]) -> Vec<[Integer; 3]> {
        let d = self.d;
        let mut triangles: Vec<[Integer; 3]> = Vec::new();
        for i in 1..=d {
            triangles.push([0.into(), i.into(), self.wrap(i).into()]);
            triangles.push([i.into(), (d + i).into(), self.wrap(i).into()]);
            let range = &case.ordinary[i as usize];
            if !range.fixed() {
                continue;
            }
            let fans = range.lo.minus(5);
            let on_path = |j: &Integer| -> Integer {
                if *j == 0 {
                    Integer::from(d + self.prev(i))
                } else if *j == fans.plus(1) {
                    Integer::from(d + i)
                } else {
                    j.plus(1).mul(d).plus(i)
                }
            };
            // 扇の道の両端と、像に含まれる各扇頂点の両側。
            let mut positions_on_path: BTreeSet<Integer> = BTreeSet::from([0.into(), fans.clone()]);
            for name in image {
                if *name <= 2 * d || name.minus(1).rem(d) != i - 1 {
                    continue;
                }
                let j = name.minus(1).div(d).minus(1);
                positions_on_path.insert(j.minus(1));
                positions_on_path.insert(j);
            }
            for j in &positions_on_path {
                triangles.push([i.into(), on_path(j), on_path(&j.plus(1))]);
            }
        }
        triangles
    }

    /// 要求次数が8を超える値に確定したスポークがある場合の、命題11.10の条件(2)の検査。
    /// [`Checker::touched_triangles`] が列挙した骨格の三辺面と照合する。
    fn compare_large_skeleton(&self, case: &Case, body: &Body, minus: bool, image: &[Integer]) -> Result<()> {
        let triangles = self.touched_triangles(case, image);
        for i in 0..image.len() {
            for j in i + 1..image.len() {
                require(
                    has_triangle(&triangles, &image[i], &image[j], None) == (body.edges[i] & (1 << j) != 0),
                    "induced edge disagreement",
                )?;
            }
        }
        for &[a, mut b, mut c] in &body.faces {
            if minus {
                std::mem::swap(&mut b, &mut c);
            }
            require(
                has_triangle(&triangles, &image[a], &image[b], Some(&image[c])),
                "signed triangle disagreement",
            )?;
        }
        Ok(())
    }

    /// 要求次数が確定しているスポークがすべて次数8以下の場合の、命題11.10の条件(2)の検査。
    /// [`Checker::skeleton`] の骨格と照合する。
    fn compare_small_skeleton(
        &self,
        case: &Case,
        body: &Body,
        minus: bool,
        image: &[Integer],
        cache: &mut Skeletons,
    ) -> Result<()> {
        let mut used = 0u64;
        let mut dense = Vec::new();
        for p in image {
            let name = p.as_int()? as usize;
            used |= 1 << name;
            dense.push(name);
        }
        let g = self.skeleton(case, cache);
        for (i, &name) in dense.iter().enumerate() {
            let mut required = 0u64;
            let mut edges = body.edges[i];
            while edges != 0 {
                required |= 1 << dense[edges.trailing_zeros() as usize];
                edges &= edges - 1;
            }
            require(g.edges[name] & used == required, "induced edge disagreement")?;
        }
        for &[a, mut b, mut c] in &body.faces {
            if minus {
                std::mem::swap(&mut b, &mut c);
            }
            require(
                i64::from(g.third[dense[a]][dense[b]]) == dense[c] as i64,
                "signed triangle disagreement",
            )?;
        }
        Ok(())
    }

    /// 配置で調べる末端での項目(2)。リスト `U` の配置の本体 `id` について、
    /// 符号と頂点ごとの対応先の名前 `image` が、類型に対して命題11.10の条件(1)〜(3)を
    /// 満たすことを確かめる。
    pub fn configuration(
        &self,
        case: &Case,
        id: usize,
        minus: bool,
        image: &[Integer],
        cache: &mut Skeletons,
    ) -> Result<()> {
        require(1 <= id && id <= self.bodies.len(), "invalid body id")?;
        let body = &self.bodies[id - 1];
        require(body.degrees.len() == image.len(), "wrong image size")?;
        let d = self.d;
        // `small` は、要求次数が確定しているスポークがすべて次数8以下であることを示す。
        // `POSITIONS` を参照。
        let small = (1..=d).all(|i| {
            let spoke = &case.ordinary[i as usize];
            !spoke.fixed() || spoke.lo <= 8
        });
        for i in 1..=d {
            let spoke = &case.ordinary[i as usize];
            // 命題11.10の条件(3)。両ハットの名前が対応先にあるときは、`u_i` の次数区間は
            // `[5, 5]` に等しいか `[6, ∞)` に含まれる必要がある。下端は5以上なので
            // `hi = 5` なら `[5, 5]` である。
            let both = image.contains(&(d + i).into()) && image.contains(&(d + self.prev(i)).into());
            require(
                !both || spoke.lo >= 6 || spoke.hi.as_ref().is_some_and(|h| *h == 5),
                "(3): with both hats named, the spoke's interval must be [5,5] or inside [6,∞)",
            )?;
        }
        for (i, p) in image.iter().enumerate() {
            // 命題11.10の条件(1)。対応先は重複のない類型の名前で、各名前の次数区間には
            // 対応する頂点の要求次数だけが含まれる。
            require(self.available(case, p), "unavailable configuration position")?;
            let interval = case.get(p)?;
            require(interval.fixed() && interval.lo == body.degrees[i], "configuration degree")?;
            require(!image[..i].contains(p), "configuration image repeats a position")?;
        }
        // 命題11.10の条件(2)。辺の有無と、非指定三辺面の境界の向き（符号が `-` なら逆向き）を
        // 骨格と照合する。
        if small {
            self.compare_small_skeleton(case, body, minus, image, cache)
        } else {
            self.compare_large_skeleton(case, body, minus, image)
        }
    }

    /// 類型でのスポーク `u_i` の `B_i` の見積もり（定義11.18）。表11.2に従い、
    /// 流入は不成立確定（定義11.17の(2)）以外なら `1`、流出は成立確定
    /// （定義11.17の(1)）のときだけ `-1`。それ以外は `0`。
    fn estimate_spoke(&self, case: &Case, spoke: i64) -> Result<i64> {
        let mut sum = 0;
        for &ordinal in &self.ordinals[spoke as usize] {
            let term = &self.terms[ordinal];
            if term.contribution > 0 {
                if !self.refuted(case, term)? {
                    sum += term.contribution;
                }
            } else if self.established(case, term)? {
                sum += term.contribution;
            }
        }
        Ok(sum)
    }

    /// 区間付き規則 `term` が類型で成立確定であるか（定義11.17の(1)）。
    /// 記された名前がすべて類型にあり、そのどの名前の次数区間も要求区間に含まれる。
    #[inline]
    fn established(&self, case: &Case, term: &Term) -> Result<bool> {
        for &(p, lo, hi) in &term.demands {
            // 類型にない名前があれば、規則は成立確定にならない。
            if !self.available_int(case, p) || !contained(interval_of(case, p)?, lo, hi) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 区間付き規則 `term` が類型で不成立確定であるか（定義11.17の(2)）。
    /// 規則と類型の両方にある名前で、次数区間が要求区間と交わらないものがある。
    /// 類型にない名前は不成立確定の根拠にならないので飛ばす。
    #[inline]
    fn refuted(&self, case: &Case, term: &Term) -> Result<bool> {
        for &(p, lo, hi) in &term.demands {
            if self.available_int(case, p) && disjoint(interval_of(case, p)?, lo, hi) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 式の見積もり。`B_a` の見積もり、または `B_a` と `B_b` の見積もりの和（定義11.21）。
    pub fn estimate(&self, case: &Case, e: &Expression) -> Result<i64> {
        let mut sum = self.estimate_spoke(case, e.a)?;
        if e.a != e.b {
            sum += self.estimate_spoke(case, e.b)?;
        }
        Ok(sum)
    }

    /// 項目(3)は命題11.20の条件(1)、(2)の検査。
    /// (1) 各スポーク `u_i` について、`B_i` を含む式の `m_ℓ` の和が `2`。
    /// (2) `Σ m_ℓ q_ℓ <= 20 (d - 6) + 1`。
    /// どの式もいずれかの `B_i` を含むため、`m_ℓ <= 2` は条件(1)から従う。
    pub fn cover(&self, expressions: &[Expression]) -> Result<()> {
        let mut multiplicities = [0i64; 12];
        let mut total = Integer::from(0);
        for e in expressions {
            require(
                (1..=self.d).contains(&e.a)
                    && (1..=self.d).contains(&e.b)
                    && (1..=2).contains(&e.multiplicity),
                "invalid expression",
            )?;
            multiplicities[e.a as usize] += e.multiplicity;
            if e.a != e.b {
                multiplicities[e.b as usize] += e.multiplicity;
            }
            total = total.add(&e.q.mul(e.multiplicity));
        }
        for i in 1..=self.d {
            require(multiplicities[i as usize] == 2, "each spoke must count twice")?;
        }
        require(total <= 20 * (self.d - 6) + 1, "weighted charge bound")
    }

    /// `p` が類型にある名前で、両側が空でないことを確かめる。
    /// `p` の次数区間を `k_cut = cut` で分け、2つの子の類型で `p` に与える次数区間を返す（定義11.3の(2)、定義10.32）。
    /// 子の類型に加わる扇頂点の名前は格納不要である。名前があるかは [`Checker::available`] が
    /// スポークの次数区間から判定し、記録にない名前の次数区間は `[5, ∞)` となる（[`Case`]）。
    fn split(&self, case: &Case, p: &Integer, cut: &Integer) -> Result<[Interval; 2]> {
        require(self.available(case, p), "split names an unavailable vertex")?;
        let parent = case.get(p)?;
        require(
            parent.lo <= *cut && parent.hi.as_ref().is_none_or(|h| cut < h),
            "split must have two nonempty children",
        )?;
        Ok([
            Interval { lo: parent.lo.clone(), hi: Some(cut.clone()) },
            Interval { lo: cut.plus(1), hi: parent.hi.clone() },
        ])
    }

    fn read_configuration(&self, input: &mut impl Source) -> Result<(usize, bool, Vec<Integer>)> {
        let id = usize::from(input.get()?) + 256 * usize::from(input.get()?);
        let sign = input.get()?;
        require(sign <= 1 && 1 <= id && id <= self.bodies.len(), "invalid image id or sign")?;
        let image = (0..self.bodies[id - 1].degrees.len()).map(|_| input.integer()).collect::<Result<_>>()?;
        Ok((id, sign == 1, image))
    }

    /// `walker` の入力から、初期頂点（オペコードは読み込み済みの場合もある）を起点に
    /// 木を1つ読み込み、分岐を確かめる（項目(1)）。末端は `walker` に渡す。
    /// 走査には専用のスタックを使うので、木が深くても再帰は深くならない。
    fn walk<W: Walker>(&self, walker: &mut W, case: &mut Case, root: Option<u8>) -> Result<()> {
        /// 子を読み込み中の分岐。
        struct Open {
            p: Integer,
            parent: Interval,
            sides: [Interval; 2],
            first: u8,
            depth: i64,
            second: bool,
        }
        let mut stack: Vec<Open> = Vec::new();
        let mut next = Some((root, 0));
        loop {
            if let Some((opcode, depth)) = next.take() {
                walker.enter(depth)?;
                let opcode = match opcode {
                    Some(op) => op,
                    None => walker.input().get()?,
                };
                if opcode == b'S' {
                    let input = walker.input();
                    let (p, cut) = (input.integer()?, input.integer()?);
                    let sides = self.split(case, &p, &cut)?;
                    let parent = case.get(&p)?.clone();
                    walker.count_split();
                    let first = walker.input().get()?;
                    require(first <= 1, "unknown split side")?;
                    case.set(&p, sides[usize::from(first)].clone())?;
                    stack.push(Open { p, parent, sides, first, depth, second: false });
                    next = Some((None, depth + 1));
                    continue;
                }
                walker.leaf(self, opcode, case, depth)?;
            }
            // 2番目の子をまだ読み込んでいない最も近い分岐まで戻る。
            loop {
                let Some(top) = stack.last_mut() else { return Ok(()) };
                if !top.second {
                    let second = walker.input().get()?;
                    require(second == 1 - top.first, "duplicate or unknown split side")?;
                    case.set(&top.p, top.sides[usize::from(second)].clone())?;
                    top.second = true;
                    next = Some((None, top.depth + 1));
                    break;
                }
                let top = stack.pop().expect("nonempty");
                case.set(&top.p, top.parent)?;
            }
        }
    }

    /// 電荷で調べる末端の `H` に続いて、式を確かめ（項目(3)）、式ごとの詳細の木を
    /// 検査する（項目(1)、(2)、(4)）。各詳細の木は、この末端の類型から始める。
    /// `walk` が分岐を抜けるたびに `case` を戻すので、詳細の木の検査が終わると、
    /// 次の木の検査に使う末端の類型に戻っている。
    fn charge(
        &self,
        input: &mut impl Source,
        case: &mut Case,
        counts: &mut Counts,
        cache: &mut Skeletons,
    ) -> Result<()> {
        // `N >= 1`。`N <= 2d` は命題11.20の条件(1)から従う。
        // 式 `E_ℓ` に含まれるスポークの数を `r_ℓ`（1か2）とすると、全スポークについて
        // 条件(1)を足し合わせて `Σ r_ℓ m_ℓ = 2d` を得るので、`N <= Σ m_ℓ <= 2d`。
        let n = i64::from(input.get()?);
        require(n >= 1 && n <= 2 * self.d, "invalid expression count")?;
        let mut expressions = Vec::new();
        for _ in 0..n {
            let (a, b) = (i64::from(input.get()?), i64::from(input.get()?));
            let q = input.integer()?;
            let multiplicity = i64::from(input.get()?);
            expressions.push(Expression { a, b, q, multiplicity });
        }
        self.cover(&expressions)?;
        counts.charges += 1;
        for e in &expressions {
            let first = input.get()?;
            if first != b'E' {
                counts.own_trees += 1;
            }
            let mut walker =
                Detail { input: &mut *input, expression: e, counts: &mut *counts, cache: &mut *cache };
            self.walk(&mut walker, case, Some(first))?;
        }
        Ok(())
    }

    /// ワーカーに渡すため、`opcode` で始まる詳細の木の終わりまで読み進める。
    /// ここでは木の形だけを読み取り、ワーカーがすべてを検査する。
    fn skip_own(&self, input: &mut FileSource, opcode: u8) -> Result<()> {
        // 処理中の分岐ごとに、未読の子の数を保持する。
        let mut open: Vec<u8> = Vec::new();
        let mut opcode = opcode;
        loop {
            match opcode {
                b'S' => {
                    input.integer()?;
                    input.integer()?;
                    open.push(2);
                }
                b'R' => {
                    self.read_configuration(input)?;
                }
                b'E' => {}
                // 形式が不正。呼び出し側がこの末端をファイル順に検査し直し、エラーを報告する。
                _ => return Err(stop()),
            }
            loop {
                match open.last_mut() {
                    None => return Ok(()),
                    Some(0) => {
                        open.pop();
                    }
                    Some(left) => {
                        *left -= 1;
                        input.get()?;
                        opcode = input.get()?;
                        break;
                    }
                }
            }
        }
    }

    /// ワーカーに渡すため、電荷で調べる末端を `H` の直後から末尾まで読み進める。
    fn skip_charge(&self, input: &mut FileSource) -> Result<()> {
        let n = input.get()?;
        for _ in 0..n {
            input.get()?;
            input.get()?;
            input.integer()?;
            input.get()?;
        }
        for _ in 0..n {
            let op = input.get()?;
            self.skip_own(input, op)?;
        }
        Ok(())
    }

    /// ワーカー1つの処理。電荷で調べる末端をバッチごとに受け取り、バッチの中を順に検査して、
    /// 送信側が閉じたら集計値を返す。ファイル順でその末端より先にあるエラーが記録済みなら、
    /// バッチの残りは検査しない。末端でエラーになれば、その末端の順番とともに [`Failures`] に
    /// 記録し、バッチの残りは検査しない。
    fn work(&self, receiver: &Mutex<mpsc::Receiver<Vec<Leaf>>>, failures: &Failures) -> Counts {
        let (mut counts, mut cache) = (Counts::default(), Skeletons::default());
        loop {
            let Ok(batch) = receiver.lock().unwrap().recv() else { break };
            for (index, mut case, bytes) in batch {
                if failures.first() < index {
                    break;
                }
                let mut source = SliceSource { bytes: &bytes };
                let result = self.charge(&mut source, &mut case, &mut counts, &mut cache);
                if let Err(error) = result {
                    failures.record(index, error);
                    break;
                }
            }
        }
        counts
    }

    /// `path` の木を `threads` 個のワーカーで検査し、集計値と木のファイルの SHA-256 を返す。
    /// エラーは、1つのスレッドで順に読んだ場合と同じく、ファイル順で最初のものを報告する。
    pub fn check(&self, path: &std::path::Path, threads: usize) -> Result<(Counts, String)> {
        let mut input = FileSource::open(path)?;
        for &byte in b"4CT\x02" {
            require(input.get()? == byte, "wrong tree format/version")?;
        }
        require(i64::from(input.get()?) == self.d, "wrong tree hub degree")?;
        let (sender, receiver) = mpsc::sync_channel::<Vec<Leaf>>(threads * 4);
        // 受信側はワーカーだけが持つ。ワーカーがすべて終了すると受信側が破棄され、`OuterRun::send` は
        // 止まらずにエラーを返す。
        let receiver = Arc::new(Mutex::new(receiver));
        let failures = Failures::default();
        let (counts, input) = std::thread::scope(|scope| {
            let failures = &failures;
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    let receiver = Arc::clone(&receiver);
                    scope.spawn(move || self.work(&receiver, failures))
                })
                .collect();
            drop(receiver);
            let mut run = OuterRun {
                input,
                counts: Counts::default(),
                cache: Skeletons::default(),
                batch: Vec::new(),
                leaves: 0,
                sender,
                failures,
            };
            let mut case = self.root();
            let result = self
                .walk(&mut run, &mut case, None)
                .and_then(|()| require(run.input.byte()?.is_none(), "extra tree bytes"));
            // 基盤の木でエラーに達する前に読み込んだ末端は引き続き検査する。
            let sent = run.send();
            if let Err(error) = result.and(sent) {
                failures.record(run.leaves, error);
            }
            let OuterRun { mut counts, input, sender, .. } = run;
            drop(sender);
            for worker in workers {
                counts.merge(&worker.join().expect("worker"));
            }
            (counts, input)
        });
        match failures.0.into_inner().unwrap() {
            Some((_, error)) => Err(error),
            None => Ok((counts, input.digest())),
        }
    }
}

/// `c` が `Some` なら、境界を `a → b → c` の向きにたどる三辺面が `triangles` にある。
/// `None` なら、辺 `ab` を境界に含む三辺面がある。
fn has_triangle(triangles: &[[Integer; 3]], a: &Integer, b: &Integer, c: Option<&Integer>) -> bool {
    triangles.iter().any(|face| {
        (0..3).any(|j| {
            let (x, y, z) = (&face[j], &face[(j + 1) % 3], &face[(j + 2) % 3]);
            match c {
                Some(c) => x == a && y == b && z == c,
                None => (x == a && y == b) || (x == b && y == a),
            }
        })
    })
}

/// ワーカーに渡す、電荷で調べる末端。末端の中での順番、類型、バイト列を保持する。
type Leaf = (u64, Case, Vec<u8>);

/// ファイル順で先にあるエラーを記録済みのため、基盤の木の読み込みだけを打ち切る
/// エラーのメッセージ。[`Failures`] を参照。
const STOP: &str = "(stopped after an earlier failure)";

/// 読み込みだけを打ち切るエラー。[`Failures::record`] では無視する。
fn stop() -> String {
    STOP.to_string()
}

/// ファイル順で最初のエラー。エラーより前にある電荷で調べる末端の数を記録し、
/// その数が最小のエラーを保持する。[`stop`] は記録しない。
/// `OuterRun::enter` がこれを返すのは、ファイル順で先にあるエラーをワーカーが
/// 記録済みの場合に限る。`skip_own` が返した場合も、呼び出し側が末端をファイル順に
/// 検査し、不正な箇所を報告する。いずれの場合も元のエラーは報告される。
#[derive(Default)]
struct Failures(Mutex<Option<(u64, String)>>);

impl Failures {
    fn first(&self) -> u64 {
        self.0.lock().unwrap().as_ref().map_or(u64::MAX, |(index, _)| *index)
    }

    fn record(&self, index: u64, error: String) {
        let mut first = self.0.lock().unwrap();
        if error == STOP || first.as_ref().is_some_and(|(earlier, _)| *earlier <= index) {
            return;
        }
        *first = Some((index, error));
    }
}

/// ファイルから読み込み済みのバイト列に、ファイルの残りをつなげる。
struct Chained<'a> {
    bytes: &'a [u8],
    input: &'a mut FileSource,
}

impl Source for Chained<'_> {
    fn byte(&mut self) -> Result<Option<u8>> {
        match self.bytes.split_first() {
            Some((&first, rest)) => {
                self.bytes = rest;
                Ok(Some(first))
            }
            None => self.input.byte(),
        }
    }
}

/// 基盤の木を読み込むメインスレッドの状態。
struct OuterRun<'a> {
    input: FileSource,
    counts: Counts,
    cache: Skeletons,
    batch: Vec<Leaf>,
    leaves: u64,
    sender: mpsc::SyncSender<Vec<Leaf>>,
    failures: &'a Failures,
}

impl OuterRun<'_> {
    fn send(&mut self) -> Result<()> {
        let batch = std::mem::take(&mut self.batch);
        if batch.is_empty() {
            return Ok(());
        }
        // 受信側はワーカーだけが持つ。`send` のエラーは、ワーカーがすべて終了して受信側が破棄された場合のもの。
        self.sender.send(batch).map_err(|_| "the worker threads stopped".to_string())
    }
}

/// 1つの木を走査するときの、頂点での処理。
trait Walker {
    type Input: Source;
    fn input(&mut self) -> &mut Self::Input;
    /// 各頂点で、その深さを渡して呼び出す。
    fn enter(&mut self, depth: i64) -> Result<()>;
    fn count_split(&mut self);
    /// 分岐以外の頂点で、オペコードを読み込んだ後の処理。
    fn leaf(&mut self, checker: &Checker, opcode: u8, case: &mut Case, depth: i64) -> Result<()>;
}

/// 1つの式に付く詳細の木。末端は配置で調べる末端（項目(2)）と
/// 見積もりで調べる末端（項目(4)）。
struct Detail<'a, S: Source> {
    input: &'a mut S,
    /// この木を付ける式 `E_ℓ` と、その上限 `q_ℓ`。
    expression: &'a Expression,
    counts: &'a mut Counts,
    cache: &'a mut Skeletons,
}

impl<S: Source> Walker for Detail<'_, S> {
    type Input = S;

    fn input(&mut self) -> &mut S {
        self.input
    }

    fn enter(&mut self, depth: i64) -> Result<()> {
        self.counts.own_depth = self.counts.own_depth.max(depth);
        Ok(())
    }

    fn count_split(&mut self) {
        self.counts.own_splits += 1;
    }

    fn leaf(&mut self, checker: &Checker, opcode: u8, case: &mut Case, depth: i64) -> Result<()> {
        match opcode {
            b'R' => {
                let (id, minus, image) = checker.read_configuration(self.input)?;
                checker.configuration(case, id, minus, &image, self.cache)?;
                self.counts.own_configs += 1;
                Ok(())
            }
            b'E' => {
                // 定義11.21の見積もりで調べる末端。`E_ℓ` の見積もりは `q_ℓ` 以下。
                require(
                    self.expression.q >= checker.estimate(case, self.expression)?,
                    "failed own-tree estimate",
                )?;
                *(if depth != 0 {
                    &mut self.counts.estimates
                } else {
                    &mut self.counts.singleton_estimates
                }) += 1;
                Ok(())
            }
            b'H' => Err("charge may only close an outer case".into()),
            _ => Err("unknown tree opcode".into()),
        }
    }
}

/// メインスレッドで読み込む基盤の木。配置で調べる末端はここで検査し、
/// 電荷で調べる末端はワーカーに渡す。
impl Walker for OuterRun<'_> {
    type Input = FileSource;

    fn input(&mut self) -> &mut FileSource {
        &mut self.input
    }

    fn enter(&mut self, depth: i64) -> Result<()> {
        if self.failures.first() < self.leaves {
            // ワーカーに渡した電荷で調べる末端で検査が失敗したので、以降の検査は不要。
            return Err(stop());
        }
        self.counts.depth = self.counts.depth.max(depth);
        Ok(())
    }

    fn count_split(&mut self) {
        self.counts.outer_splits += 1;
    }

    fn leaf(&mut self, checker: &Checker, opcode: u8, case: &mut Case, _depth: i64) -> Result<()> {
        match opcode {
            b'R' => {
                let (id, minus, image) = checker.read_configuration(&mut self.input)?;
                checker.configuration(case, id, minus, &image, &mut self.cache)?;
                self.counts.configs += 1;
                Ok(())
            }
            b'E' => Err("estimate leaf outside a detail tree".into()),
            b'H' => {
                self.input.capture = Some(Vec::new());
                let skipped = checker.skip_charge(&mut self.input);
                let bytes = self.input.capture.take().expect("capturing");
                if skipped.is_err() {
                    // 末端の形式が不正。ファイルの続きを読みながらここで検査し、
                    // 逐次読み込みで最初に発生するエラーを報告する。
                    let mut source = Chained { bytes: &bytes, input: &mut self.input };
                    let mut counts = Counts::default();
                    checker.charge(&mut source, case, &mut counts, &mut self.cache)?;
                    return Err("malformed charge leaf".into());
                }
                self.batch.push((self.leaves, case.clone(), bytes));
                self.leaves += 1;
                if self.batch.len() == 64 {
                    self.send()?;
                }
                Ok(())
            }
            _ => Err("unknown tree opcode".into()),
        }
    }
}
