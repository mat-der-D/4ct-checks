//! Steinberger の資料 `p<d>_2822` と公開された選択ファイルから、1つの次数に対する木を作る。
//! このプログラムは計算機検査の入力を作るもので、検査自体には含まれない。
//!
//! Steinberger の資料には、基盤の木の分岐、回転や反転によるそれより前の行の再利用（`S`）、
//! 配置の行（`R`）、電荷の行（`H`）がある。選択ファイルは各 `R` 行で用いる配置と、
//! 電荷の行の各式の上限の示し方を指定する。両方を読み込んで組み立てたデータから木を展開する。
//! 再利用箇所も展開し、配置を `R` の末端に、各上限の証明を詳細の木にする。
//!
//! 基盤の木は1つのスレッドで展開する。データ量の大半を占める、電荷で調べる末端は
//! ワーカーで展開し、得られたバイト列を木の順に書き出す。

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use crate::checker::{Checker, Expression};
use crate::inputs::{CertificateRow, Choices, Event, Instruction};
use crate::integer::Integer;
use crate::tree::{Case, Interval, Result, Sink, TreeFile, require};

#[derive(Clone, Copy, Default)]
struct Transform {
    shift: i64,
    reflection: bool,
}

const NONE: u32 = u32::MAX;

/// 組み立てたデータの1頂点。基盤の木（`outer`）の `C` は名前 `p` を `k_cut = k` で分岐し、
/// `upper_first` で順序を指定する。子は `yes` と `no`。`S` は回転 `p` と反転 `k` による再利用。
/// `R` は配置の証明 `begin`、`H` は式の範囲 `begin..begin + size` を持つ。
/// 上限と配置の証明（`proof`）では、`R` は本体 `p`、符号 `k`、対応先の名前の範囲
/// `begin..begin + size` を持つ。`C` は名前 `p` を `k` で分岐し、`k + 1` 以上の側が `yes`、
/// `k` 以下の側が `no`。`L` は `p` が指す区間付き規則の成立を調べ、成立なら `yes`、不成立なら `no`。
/// `E` は見積もり、`X` は空。
#[derive(Clone, Copy)]
struct Node {
    tag: u8,
    upper_first: bool,
    p: i32,
    k: i32,
    yes: u32,
    no: u32,
    begin: u32,
    size: u32,
}

/// 組み立てるデータの値は32ビットのフィールドに格納する。範囲外の値があれば生成を中止する。
fn narrow<T: TryFrom<i64>>(value: impl Into<i128>) -> Result<T> {
    i64::try_from(value.into())
        .ok()
        .and_then(|v| T::try_from(v).ok())
        .ok_or_else(|| "value out of range".to_string())
}

impl Node {
    fn new(tag: u8) -> Self {
        Node { tag, upper_first: false, p: 0, k: 0, yes: NONE, no: NONE, begin: 0, size: 0 }
    }

    fn p(&self) -> i64 {
        self.p.into()
    }

    fn k(&self) -> i64 {
        self.k.into()
    }

    fn yes(&self) -> usize {
        self.yes as usize
    }

    fn no(&self) -> usize {
        self.no as usize
    }

    fn range(&self) -> std::ops::Range<usize> {
        self.begin as usize..(self.begin + self.size) as usize
    }
}

#[derive(Clone)]
struct SourceExpression {
    expression: Expression,
    proof: usize,
}

/// 基盤の木の、電荷で調べる末端を処理する関数。それまでのバイト列、類型、式、変換を受け取る。
type Leaf<'a> = dyn FnMut(&mut Sink, &Case, Vec<SourceExpression>, Transform) -> Result<()> + 'a;

/// 上限を示せたときに `E` の末端を出力する代わりに呼び出す処理。
type Done<'a> = Option<&'a dyn Fn(&mut Case, &mut Sink) -> Result<()>>;

pub struct Rebuild<'a> {
    check: &'a Checker,
    d: i64,
    proof: Vec<Node>,
    outer: Vec<Node>,
    images: Vec<i32>,
    expressions: Vec<SourceExpression>,
}

/// 選択ファイルのイベントを取得する。イベントが足りなければエラーにする。
struct Events(Choices);

impl Events {
    fn next(&mut self) -> Result<Event> {
        self.0.next_event()?.ok_or_else(|| "truncated input".to_string())
    }
}

impl<'a> Rebuild<'a> {
    fn new_node(&mut self, tag: u8) -> usize {
        self.proof.push(Node::new(tag));
        self.proof.len() - 1
    }

    fn image_proof(&mut self, case: &mut Case, events: &mut Events) -> Result<usize> {
        let Event::R { body, image, minus, refinements } = events.next()? else {
            return Err("unexpected choice entry".into());
        };
        let begin = self.images.len();
        let size = image.len();
        for p in image {
            self.images.push(narrow(p)?);
        }
        let mut root = self.new_node(b'R');
        self.proof[root] = Node {
            p: narrow(body)?,
            k: i32::from(minus),
            begin: narrow(begin as i64)?,
            size: narrow(size as i64)?,
            ..Node::new(b'R')
        };
        let mut below = Vec::new();
        let mut cuts = Vec::new();
        for &p in &refinements {
            let p = Integer::from(p);
            let before = case.get(&p)?.clone();
            let hi = before.hi.clone().filter(|hi| before.lo < *hi).ok_or("invalid refinement")?;
            cuts.push(i64::from(hi.as_int()?) - 1);
            case.set(&p, Interval { lo: before.lo.clone(), hi: Some(hi.minus(1)) })?;
            below.push(self.image_proof(case, events)?);
            case.set(&p, before)?;
        }
        for i in (0..refinements.len()).rev() {
            let node = self.new_node(b'C');
            self.proof[node] = Node {
                p: narrow(refinements[i])?,
                k: narrow(cuts[i])?,
                yes: narrow(root as i64)?,
                no: narrow(below[i] as i64)?,
                ..Node::new(b'C')
            };
            root = node;
        }
        Ok(root)
    }

    fn bound_proof(&mut self, case: &mut Case, events: &mut Events) -> Result<usize> {
        let (spoke, column) = match events.next()? {
            Event::Upper => return Ok(self.new_node(b'E')),
            Event::Empty | Event::Contradiction => return Ok(self.new_node(b'X')),
            Event::Fallback => return self.image_proof(case, events),
            Event::Split(spoke, column) => (spoke, column),
            _ => return Err("invalid bound event".into()),
        };
        let term = usize::try_from(spoke)
            .ok()
            .and_then(|s| self.check.term_index.get(s))
            .and_then(|index| index.get(usize::try_from(column).ok()?).copied().flatten())
            .ok_or("column number is absent at this degree")?;
        let mut child = case.clone();
        for &(p, lo, hi) in &self.check.terms[term].demands {
            let p = Integer::from(p);
            let mut interval = child.get(&p)?.clone();
            interval.lo = interval.lo.max(Integer::from(lo));
            if let Some(hi) = hi
                && interval.hi.as_ref().is_none_or(|h| *h > hi)
            {
                interval.hi = Some(hi.into());
            }
            child.set(&p, interval)?;
        }
        let yes = self.bound_proof(&mut child, events)?;
        let no = self.bound_proof(case, events)?;
        let node = self.new_node(b'L');
        self.proof[node] = Node {
            p: narrow(term as i64)?,
            yes: narrow(yes as i64)?,
            no: narrow(no as i64)?,
            ..Node::new(b'L')
        };
        Ok(node)
    }

    /// Steinberger の資料の各行と対応する選択イベントを読み込み、木の生成に使うデータを組み立てる。
    pub fn read(check: &'a Checker, rows: &[CertificateRow], choices: Choices) -> Result<Self> {
        let mut events = Events(choices);
        let mut this = Rebuild {
            check,
            d: check.d,
            proof: Vec::new(),
            outer: Vec::new(),
            images: Vec::new(),
            expressions: Vec::new(),
        };
        let mut pending: Vec<usize> = Vec::new();
        let mut denials: Vec<Case> = Vec::new();
        let mut case = check.root();
        let count = rows.len();
        for (i, row) in rows.iter().enumerate() {
            let line = i as i64 + 2;
            require(row.depth == pending.len() as i64, "pending depth mismatch")?;
            let mut node = Node::new(match row.instruction {
                Instruction::C(..) => b'C',
                Instruction::R => b'R',
                Instruction::H(_) => b'H',
                Instruction::S(..) => b'S',
            });
            match &row.instruction {
                // Steinberger の資料の符号の約束。`cut > 0` なら `[cut, ∞)` の側が先で、
                // `k_cut = cut - 1`。そうでなければ `<= -cut` の側が先で、`k_cut = -cut`。
                &Instruction::C(p, cut) => {
                    node.p = narrow(p)?;
                    node.k = narrow(if cut > 0 { cut - 1 } else { -cut })?;
                    node.upper_first = cut > 0;
                    node.yes = narrow(i as i64 + 1)?;
                    let name = Integer::from(p);
                    let mut denial = case.clone();
                    let current = case.get(&name)?.clone();
                    if node.upper_first {
                        case.set(&name, Interval { lo: cut.into(), hi: current.hi.clone() })?;
                        denial.set(&name, Interval { lo: current.lo, hi: Some((cut - 1).into()) })?;
                    } else {
                        case.set(&name, Interval { lo: current.lo.clone(), hi: Some((-cut).into()) })?;
                        denial.set(&name, Interval { lo: (1 - cut).into(), hi: current.hi })?;
                    }
                    this.outer.push(node);
                    pending.push(i);
                    denials.push(denial);
                    continue;
                }
                // 展開した木では、保存時の深さと行番号は不要。
                &Instruction::S(rotation, reflection, _, _) => {
                    node.p = narrow(rotation)?;
                    node.k = narrow(reflection)?;
                }
                Instruction::R => {
                    match events.next()? {
                        Event::Row(n) => require(n == line, "wrong R physical row")?,
                        _ => return Err("unexpected choice entry".into()),
                    }
                    node.begin = narrow(this.image_proof(&mut case, &mut events)? as i64)?;
                }
                Instruction::H(triples) => {
                    node.begin = narrow(this.expressions.len() as i64)?;
                    node.size = narrow(triples.len() as i64)?;
                    let mut occurrences = [0; 12];
                    for &(a, b, _) in triples {
                        require((0..12).contains(&a) && (0..12).contains(&b), "invalid expression")?;
                        occurrences[a as usize] += 1;
                        if a != b {
                            occurrences[b as usize] += 1;
                        }
                    }
                    // Steinberger の資料には重み `m_ℓ` の指定がない。式が `B_a` だけの場合、
                    // または式に含まれる2つのスポークがどちらもほかの式に現れない場合は `2`、
                    // それ以外は `1` とする。その後、`check.cover` で命題11.20の条件(1)、(2)を
                    // 確かめる（例11.8と図11.12を参照）。
                    let entries: Vec<Expression> = triples
                        .iter()
                        .map(|&(a, b, q)| {
                            let single =
                                a == b || (occurrences[a as usize] == 1 && occurrences[b as usize] == 1);
                            Expression { a, b, q: q.into(), multiplicity: if single { 2 } else { 1 } }
                        })
                        .collect();
                    check.cover(&entries)?;
                    for (j, expression) in entries.into_iter().enumerate() {
                        match events.next()? {
                            Event::Triple(n, k) => {
                                require(n == line && k == j as i64 + 1, "wrong triple position")?
                            }
                            _ => return Err("unexpected choice entry".into()),
                        }
                        let proof = this.bound_proof(&mut case, &mut events)?;
                        this.expressions.push(SourceExpression { expression, proof });
                    }
                }
            }
            this.outer.push(node);
            if let Some(last) = pending.pop() {
                this.outer[last].no = narrow(i as i64 + 1)?;
                case = denials.pop().expect("one denial per pending split");
            } else {
                require(i + 1 == count, "tree ended too early")?;
            }
        }
        require(pending.is_empty() && events.0.next_event()?.is_none(), "incomplete tree or unused choices")?;
        Ok(this)
    }

    fn map_spoke(&self, p: i64, t: Transform) -> i64 {
        let r = self.check.wrap(p - 1 + t.shift);
        if t.reflection { self.d + 1 - r } else { r }
    }

    fn map_position(&self, p: i64, t: Transform, case: &Case) -> Result<i64> {
        let d = self.d;
        if p == 0 {
            return Ok(0);
        }
        if p <= d {
            return Ok(self.map_spoke(p, t));
        }
        if p <= 2 * d {
            let r = self.check.wrap(p - 1 + t.shift);
            return Ok(d + if t.reflection { self.check.prev(d + 1 - r) } else { r });
        }
        let spoke = self.map_spoke(self.check.wrap(p - 1), t);
        let mut fan = (p - 1) / d - 1;
        if t.reflection {
            let range = &case.ordinary[spoke as usize];
            require(range.fixed(), "reflecting an unfixed fan")?;
            fan = i64::from(range.lo.as_int()?) - 4 - fan;
        }
        // この生成プログラムでの扇頂点の添字は3以下。検査側にはこの制限がない。
        // `tree.rs` の `POSITIONS` を参照。
        require((1..=3).contains(&fan), "invalid transformed fan")?;
        Ok((fan + 1) * d + spoke)
    }

    /// `a`、`b` の順に適用する。この式ではスポークの添字を0から数える。
    fn compose(a: Transform, b: Transform) -> Transform {
        Transform {
            shift: a.shift + if a.reflection { -b.shift } else { b.shift },
            reflection: a.reflection != b.reflection,
        }
    }

    /// 名前 `p` の次数区間を `cut` で分け、`upper_first` が示す側を先に処理する。
    /// 分岐の一方の側が空なら `S` を書かず、もう一方の側だけで木を続ける。
    /// 検査では、空でない子が2つある分岐だけを認める。
    #[allow(clippy::too_many_arguments)]
    fn branch(
        &self,
        case: &mut Case,
        out: &mut Sink,
        p: i64,
        cut: i64,
        upper_first: bool,
        first: impl FnOnce(&mut Case, &mut Sink) -> Result<()>,
        second: impl FnOnce(&mut Case, &mut Sink) -> Result<()>,
    ) -> Result<()> {
        let name = Integer::from(p);
        let before = case.get(&name)?.clone();
        let lower_hi = match &before.hi {
            Some(hi) if *hi <= cut => hi.clone(),
            _ => Integer::from(cut),
        };
        let lower = Interval { lo: before.lo.clone(), hi: Some(lower_hi) };
        let upper = Interval { lo: before.lo.clone().max(Integer::from(cut + 1)), hi: before.hi.clone() };
        let (yes, no) = if upper_first { (upper, lower) } else { (lower, upper) };
        let (has_yes, has_no) = (!yes.empty(), !no.empty());
        require(has_yes || has_no, "empty current case")?;
        if has_yes && has_no {
            require(self.check.available(case, &name), "unavailable split in expansion")?;
            out.put(i64::from(b'S'));
            out.integer(&name)?;
            out.integer(&Integer::from(cut))?;
        }
        if has_yes {
            if has_no {
                out.put(i64::from(upper_first));
            }
            case.set(&name, yes)?;
            first(case, out)?;
        }
        if has_no {
            if has_yes {
                out.put(i64::from(!upper_first));
            }
            case.set(&name, no)?;
            second(case, out)?;
        }
        case.set(&name, before)
    }

    fn write_image(&self, node: &Node, case: &Case, t: Transform, out: &mut Sink) -> Result<()> {
        out.put(i64::from(b'R'));
        out.put(node.p() & 255);
        out.put(node.p() >> 8);
        out.put(node.k() ^ i64::from(t.reflection));
        for &p in &self.images[node.range()] {
            out.integer(&self.map_position(p.into(), t, case)?.into())?;
        }
        Ok(())
    }

    fn write_charge(
        &self,
        entries: &[SourceExpression],
        case: &mut Case,
        t: Transform,
        out: &mut Sink,
    ) -> Result<()> {
        out.put(i64::from(b'H'));
        out.put(entries.len() as i64);
        for entry in entries {
            let e = &entry.expression;
            out.put(e.a);
            out.put(e.b);
            out.integer(&e.q)?;
            out.put(e.multiplicity);
        }
        for entry in entries {
            self.expand_bound(entry.proof, case, t, &entry.expression, None, out)?;
        }
        Ok(())
    }

    /// ハブの次数が6以下の場合、類型だけで既に上限を示せる式は飛ばし、残りの式の上限を
    /// 示す分岐を基盤の木そのものに加える。これは木の形の選択であり、どちらの形で作っても
    /// 計算機検査11.2を満たす。実行記録に SHA-256 を記した木はこの形である。
    fn flatten(
        &self,
        entries: &[SourceExpression],
        mut i: usize,
        case: &mut Case,
        t: Transform,
        out: &mut Sink,
    ) -> Result<()> {
        while i < entries.len()
            && entries[i].expression.q >= self.check.estimate(case, &entries[i].expression)?
        {
            i += 1;
        }
        if i == entries.len() {
            return self.write_charge(entries, case, t, out);
        }
        let done = |same: &mut Case, out: &mut Sink| self.flatten(entries, i + 1, same, t, out);
        self.expand_bound(entries[i].proof, case, t, &entries[i].expression, Some(&done), out)
    }

    fn bound_done(&self, case: &mut Case, done: Done, out: &mut Sink) -> Result<()> {
        match done {
            Some(done) => done(case, out),
            None => {
                out.put(i64::from(b'E'));
                Ok(())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn test_list(
        &self,
        node: &Node,
        case: &mut Case,
        t: Transform,
        e: &Expression,
        done: Done,
        j: usize,
        lower_test: bool,
        out: &mut Sink,
    ) -> Result<()> {
        let demands = &self.check.terms[node.p as usize].demands;
        if j == demands.len() {
            return self.expand_bound(node.yes(), case, t, e, done, out);
        }
        let next = j + usize::from(!lower_test);
        let (p, lo, hi) = demands[j];
        if (lower_test && lo == 5) || (!lower_test && hi.is_none()) {
            return self.test_list(node, case, t, e, done, next, !lower_test, out);
        }
        // 列では、扇頂点の組より前に、そのスポークの要求区間が1つの整数だけを含む組がある。
        let p = self.map_position(p, t, case)?;
        let cut = if lower_test { lo - 1 } else { hi.expect("tested") };
        self.branch(
            case,
            out,
            p,
            cut,
            lower_test,
            |case, out| self.test_list(node, case, t, e, done, next, !lower_test, out),
            |case, out| self.expand_bound(node.no(), case, t, e, done, out),
        )
    }

    fn expand_bound(
        &self,
        id: usize,
        case: &mut Case,
        t: Transform,
        e: &Expression,
        done: Done,
        out: &mut Sink,
    ) -> Result<()> {
        if e.q >= self.check.estimate(case, e)? {
            return self.bound_done(case, done, out);
        }
        let node = &self.proof[id];
        match node.tag {
            b'L' => self.test_list(node, case, t, e, done, 0, true, out),
            b'C' | b'R' => self.expand_image(id, case, t, out),
            _ => Err("the certificate's estimate or contradiction does not hold in this case".into()),
        }
    }

    fn expand_image(&self, id: usize, case: &mut Case, t: Transform, out: &mut Sink) -> Result<()> {
        let node = &self.proof[id];
        match node.tag {
            b'R' => self.write_image(node, case, t, out),
            b'C' => {
                let p = self.map_position(node.p(), t, case)?;
                self.branch(
                    case,
                    out,
                    p,
                    node.k(),
                    true,
                    |case, out| self.expand_image(node.yes(), case, t, out),
                    |case, out| self.expand_image(node.no(), case, t, out),
                )
            }
            _ => Err("invalid configuration proof".into()),
        }
    }

    /// 基盤の木を展開する。電荷で調べる末端に着いたら、そこでは展開せず、
    /// それまでのバイト列と、末端の類型および式を `leaf` に渡す。
    fn expand_outer(
        &self,
        id: usize,
        case: &mut Case,
        t: Transform,
        limit: usize,
        out: &mut Sink,
        leaf: &mut Leaf,
    ) -> Result<()> {
        require(id < limit, "reuse did not restrict to earlier certificate rows")?;
        let node = &self.outer[id];
        match node.tag {
            b'C' => {
                let p = self.map_position(node.p(), t, case)?;
                // 2つの子を、同じ `leaf` を使って順に展開する。
                let leaf = std::cell::RefCell::new(leaf);
                self.branch(
                    case,
                    out,
                    p,
                    node.k(),
                    node.upper_first,
                    |case, out| self.expand_outer(node.yes(), case, t, limit, out, &mut **leaf.borrow_mut()),
                    |case, out| self.expand_outer(node.no(), case, t, limit, out, &mut **leaf.borrow_mut()),
                )
            }
            b'R' => self.expand_image(node.begin as usize, case, t, out),
            b'S' => {
                let reuse = Transform { shift: node.p(), reflection: node.k != 0 };
                self.expand_outer(0, case, Self::compose(reuse, t), id, out, leaf)
            }
            _ => {
                let mapped = self.expressions[node.range()]
                    .iter()
                    .map(|entry| {
                        let mut entry = entry.clone();
                        entry.expression.a = self.map_spoke(entry.expression.a, t);
                        entry.expression.b = self.map_spoke(entry.expression.b, t);
                        entry
                    })
                    .collect();
                leaf(out, case, mapped, t)
            }
        }
    }

    /// 電荷で調べる末端のバイト列。
    fn charge(
        &self,
        case: &mut Case,
        entries: &[SourceExpression],
        t: Transform,
        out: &mut Sink,
    ) -> Result<()> {
        if self.d <= 6 {
            self.flatten(entries, 0, case, t, out)
        } else {
            self.write_charge(entries, case, t, out)
        }
    }

    /// 作成直後の空の `file` に木を書き出す。電荷で調べる末端は `threads` 個のワーカーで処理する。
    pub fn generate(&self, file: std::fs::File, threads: usize) -> Result<()> {
        let mut file = TreeFile::new(file);
        let (jobs, job_queue) = mpsc::sync_channel::<Job>(threads * 4);
        // 受信側はワーカーだけが持つ。ワーカーがすべて終了すると受信側が破棄され、`jobs.send` は
        // 止まらずにエラーを返す。
        let job_queue = Arc::new(Mutex::new(job_queue));
        let (ordered, results) = mpsc::sync_channel::<mpsc::Receiver<Result<Vec<u8>>>>(threads * 8);
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let job_queue = Arc::clone(&job_queue);
                scope.spawn(move || {
                    loop {
                        let Ok((segments, reply)) = job_queue.lock().unwrap().recv() else { break };
                        let mut out = Sink::default();
                        let result = segments
                            .into_iter()
                            .try_for_each(|segment| match segment {
                                Segment::Bytes(bytes) => {
                                    out.bytes.extend(bytes);
                                    Ok(())
                                }
                                Segment::Charge(mut case, entries, t) => {
                                    self.charge(&mut case, &entries, t, &mut out)
                                }
                            })
                            .map(|()| out.bytes);
                        let _ = reply.send(result);
                    }
                });
            }
            drop(job_queue);
            let writer = scope.spawn(move || -> Result<()> {
                for result in results {
                    file.write(&result.recv().map_err(|_| "worker stopped".to_string())??)?;
                }
                file.close()
            });
            let mut batch = Batch { segments: Vec::new(), charges: 0, jobs, ordered };
            let mut out = Sink::default();
            for &byte in b"4CT\x02" {
                out.put(i64::from(byte));
            }
            out.put(self.d);
            let mut case = self.check.root();
            let mut leaf = |out: &mut Sink, case: &Case, entries: Vec<SourceExpression>, t: Transform| {
                batch.segments.push(Segment::Bytes(std::mem::take(&mut out.bytes)));
                batch.segments.push(Segment::Charge(Box::new(case.clone()), entries, t));
                batch.charges += 1;
                if batch.charges == 64 { batch.send() } else { Ok(()) }
            };
            let expanded =
                self.expand_outer(0, &mut case, Transform::default(), self.outer.len(), &mut out, &mut leaf);
            let expanded = expanded.map(|()| batch.segments.push(Segment::Bytes(out.bytes)));
            // 基盤の木の展開でエラーが出た場合も、それまでに集めた電荷で調べる末端のバッチを送る
            // （`Checker::check` と同じ）。書き込み側は送った分をファイル順に処理するので、
            // そこにある、ファイル順で先の末端のエラーを、展開のエラーより先に返す。
            let sent = batch.send();
            drop(batch);
            writer.join().expect("writer").and(expanded).and(sent)
        })
    }
}

/// 展開する順に並べた部分と、展開したバイト列の送信先。
type Job = (Vec<Segment>, mpsc::SyncSender<Result<Vec<u8>>>);

/// 基盤の木の連続したバイト列、またはこれから展開する、電荷で調べる末端。
enum Segment {
    Bytes(Vec<u8>),
    Charge(Box<Case>, Vec<SourceExpression>, Transform),
}

struct Batch {
    segments: Vec<Segment>,
    charges: usize,
    jobs: mpsc::SyncSender<Job>,
    ordered: mpsc::SyncSender<mpsc::Receiver<Result<Vec<u8>>>>,
}

impl Batch {
    fn send(&mut self) -> Result<()> {
        let (reply, result) = mpsc::sync_channel(1);
        let segments = std::mem::take(&mut self.segments);
        self.charges = 0;
        self.jobs.send((segments, reply)).map_err(|_| "worker stopped".to_string())?;
        // 書き込み側が停止したときだけ失敗する。その場合は書き込み側のエラーを先に報告する。
        self.ordered.send(result).map_err(|_| "tree writer stopped".to_string())
    }
}
