//! 図のパネル1つから放電規則1件を読み取る。検査の枠に挙げた項目を、描かれた図形と文字から求め直す。
//!
//! - 黒丸が各位置を表す。辺は、その両端が入っている2つの黒丸を結ぶ。
//! - 辺の見えている部分は、2つの黒丸の間の線分である。辺の見えている部分どうしが
//!   交差したり接したり、別の黒丸に重なったりしてはならない。
//! - 各位置で、辺が黒丸から出る点を中心の周りに時計回りに並べると、巡回順序が得られる。
//!   面はこの巡回順序から求める。
//! - パネル上の点から半直線を伸ばし、最初に当たる辺の見えている部分と、その辺の
//!   どちら側に点があるかで、点を含む面を求める。
//! - 指定面は無限面であり、塗りは無限面だけを覆う。
//! - 次数ラベルは最も近い黒丸に対応する。矢印はちょうど1本の辺に沿って矢じりの先端を
//!   指す。面の記号は、その中心がある面を表す。

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use crate::plane::{Fields, Interval, Ratio, Walk, cyclic, darts, directed_faces, is_triangle};
use crate::svg::{Disc, Panel, Point, Shading};

/// 三辺面をたどる順に並べた面の記号。
pub const KANA: [char; 10] = ['ア', 'イ', 'ウ', 'エ', 'オ', 'カ', 'キ', 'ク', 'ケ', 'コ'];

// 以下の距離はパネル内で最小の黒丸の半径（`Plane::unit`）を単位とする。
// 図を拡大・縮小しても判定は変わらない。

/// 次数ラベルを最も近い黒丸に対応させるのに必要な、2番目に近い黒丸との距離の差。
const OWNER_MARGIN: f64 = 0.3;
/// 矢印と、その矢印が沿う辺との角度の上限を正弦で表した値。
const ARROW_SLOPE: f64 = 0.05;
/// 矢印が辺に沿うと判定する距離の上限。この値だけは、その辺の両端の黒丸のうち大きい方の半径を単位とする。
const ARROW_REACH: f64 = 2.0;
/// 辺から塗りのサンプル点までの距離。面の記号と辺の間にもこの距離を空ける。
const SAMPLE_OFFSET: f64 = 0.25;
/// 軸の直線から、矢じりの先端と2番目に近い角までの距離の差の下限。
/// 軸の端と矢じりの間の距離の上限にも使う。
const HEAD_MARGIN: f64 = 0.08;
/// 矢じりの面積の下限。距離の単位の2乗で表す。
const HEAD_AREA: f64 = 0.25;
/// テキストのフォントサイズと線幅の下限。
const MIN_FONT: f64 = 0.5;
const MIN_LINE: f64 = 0.1;

/// パネルから求めた比較用のフィールドと、各記号が表す面。
/// 各面は、記号の `KANA` での位置をインデックスとして保持する。
#[derive(Debug)]
pub struct Drawing {
    pub fields: Fields,
    pub labels: BTreeMap<usize, Walk>,
}

fn need(ok: bool, message: impl FnOnce() -> String) -> Result<(), String> {
    ok.then_some(()).ok_or_else(message)
}

fn single<'a, T>(items: &'a [T], what: &str) -> Result<&'a T, String> {
    match items {
        [item] => Ok(item),
        _ => Err(format!("expected one {what}, got {}", items.len())),
    }
}

pub fn read(panel: &Panel, heading: &str) -> Result<Drawing, String> {
    let title = single(&panel.headings, "rule heading")?;
    need(title.content == heading, || format!("unexpected heading {:?}", title.content))?;
    let caption = single(&panel.captions, "designated-face caption")?;
    need(caption.content == "指定面", || {
        format!("unexpected designated-face caption {:?}", caption.content)
    })?;

    let discs = read_vertices(panel)?;
    let plane = Plane::new(&discs, &panel.edges)?;
    check_legibility(panel, &discs, plane.unit)?;
    let designated =
        plane.designated(single(&panel.shadings, "designated-face shading")?, &panel.overlays)?;
    let source_target = plane.arrow(single(&panel.arrows, "arrow")?)?;
    let charge = Ratio::parse(&single(&panel.charges, "transfer amount")?.content)?;
    let degrees = read_degrees(panel, &discs, plane.unit)?;
    let labels = plane.face_labels(panel, &designated)?;
    let edges: Vec<(u32, u32)> = plane.edges.iter().map(|e| (e.u, e.v)).collect();
    let fields = Fields::new(
        discs.keys().copied(),
        source_target,
        &edges,
        plane.orders.clone(),
        plane.faces.clone(),
        designated,
        degrees,
        charge,
    );
    Ok(Drawing { fields, labels })
}

fn read_vertices(panel: &Panel) -> Result<BTreeMap<u32, &Disc>, String> {
    let mut discs: BTreeMap<u32, &Disc> = BTreeMap::new();
    for disc in &panel.vertices {
        need(disc.number.content == disc.pos.to_string(), || {
            format!("disc data-pos={} shows {:?}", disc.pos, disc.number.content)
        })?;
        need(disc.contains(disc.number.center), || {
            format!("position number {} is not inside its disc", disc.pos)
        })?;
        for (other, d) in &discs {
            need(!disc.overlaps(d), || format!("discs of positions {other} and {} overlap", disc.pos))?;
        }
        need(discs.insert(disc.pos, disc).is_none(), || format!("duplicate position {}", disc.pos))?;
    }
    Ok(discs)
}

/// SVGのユーザー座標系でパネルの記号を判読できる条件。
/// `unit` は最小の黒丸の半径（`Plane::unit`）。
fn check_legibility(panel: &Panel, discs: &BTreeMap<u32, &Disc>, unit: f64) -> Result<(), String> {
    // ラベルが黒丸の下に隠れないよう、ラベルの外接矩形の中央部分（幅・高さとも半分）を
    // どの黒丸からも離す。外接矩形はグリフの範囲の概算である。
    // 線幅は黒丸の半径以下とする。
    let labels = [&panel.headings, &panel.captions, &panel.charges, &panel.degrees, &panel.face_labels];
    for text in labels.into_iter().flatten() {
        let core = text.corners.map(|c| text.center.plus(c.minus(text.center).times(0.5)));
        for (i, d) in discs {
            need(!d.meets(&core), || format!("label {:?} touches the disc of position {i}", text.content))?;
        }
    }
    for (i, d) in discs {
        need(2.0 * panel.half_stroke <= d.extent(), || {
            format!("a line is wider than the disc of position {i}")
        })?;
    }
    // すべてのテキストと線が目視できる大きさか確認する。
    let numbers = panel.vertices.iter().map(|d| &d.number);
    for text in labels.into_iter().flatten().chain(numbers) {
        need(text.em >= MIN_FONT * unit, || format!("text {:?} is too small to read", text.content))?;
    }
    need(panel.thinnest >= MIN_LINE * unit, || "a line is too thin to see".into())?;
    Ok(())
}

/// 辺 `u < v`。描画された線分と、`u` の黒丸から `v` の黒丸までの見えている部分。
struct Edge {
    u: u32,
    v: u32,
    line: [Point; 2],
    shown: [Point; 2],
}

struct Plane<'a> {
    discs: &'a BTreeMap<u32, &'a Disc>,
    edges: Vec<Edge>,
    orders: BTreeMap<u32, Walk>,
    faces: BTreeMap<Walk, usize>,
    /// 各有向辺の右側の面。
    right: BTreeMap<(u32, u32), Walk>,
    /// 黒丸の半径の最小値。検査で使う距離の単位。
    unit: f64,
    /// 図の近くのどこから出発しても、すべての辺より先まで届く長さ。
    far: f64,
}

impl<'a> Plane<'a> {
    fn new(discs: &'a BTreeMap<u32, &'a Disc>, lines: &[[Point; 2]]) -> Result<Self, String> {
        let at = |p: Point| {
            discs
                .iter()
                .find(|(_, d)| d.contains(p))
                .map(|(&i, _)| i)
                .ok_or_else(|| format!("edge end at ({:.2}, {:.2}) is not in any disc", p.x, p.y))
        };
        let mut edges = Vec::new();
        for &[p, q] in lines {
            let (mut u, mut v) = (at(p)?, at(q)?);
            need(u != v, || format!("loop at position {u}"))?;
            let (t0, t1) = (discs[&u].exit(p, q), discs[&v].exit(q, p));
            need(t0 + t1 < 1.0, || format!("edge {:?} has no visible part", (u, v)))?;
            let mut shown = [p.plus(q.minus(p).times(t0)), q.plus(p.minus(q).times(t1))];
            let mut line = [p, q];
            if u > v {
                (u, v) = (v, u);
                shown.reverse();
                line.reverse();
            }
            edges.push(Edge { u, v, line, shown });
        }
        for e in &edges {
            for (&w, d) in discs.iter() {
                need(w == e.u || w == e.v || d.clears(e.shown[0], e.shown[1]), || {
                    format!("edge {:?} passes over the disc of position {w}", (e.u, e.v))
                })?;
            }
        }
        for (k, e) in edges.iter().enumerate() {
            for f in &edges[k + 1..] {
                need(!segments_meet(e.shown, f.shown), || {
                    format!("crossing edges {:?} and {:?}", (e.u, e.v), (f.u, f.v))
                })?;
            }
        }
        let mut orders = BTreeMap::new();
        for (&i, d) in discs.iter() {
            let mut around: Vec<(f64, u32)> = edges
                .iter()
                .filter_map(|e| match (e.u == i, e.v == i) {
                    (true, _) => Some((e.shown[0], e.v)),
                    (_, true) => Some((e.shown[1], e.u)),
                    _ => None,
                })
                .map(|(exit, j)| {
                    let r = exit.minus(d.center);
                    (r.y.atan2(r.x), j)
                })
                .collect();
            // SVGでは `y` 軸が下向きなので、角度が増えると時計回りに回る。
            around.sort_by(|a, b| a.0.total_cmp(&b.0));
            need(around.windows(2).all(|w| w[1].0 - w[0].0 > 1e-9), || {
                format!("overlapping edge directions at position {i}")
            })?;
            orders.insert(i, cyclic(&around.iter().map(|&(_, j)| j).collect::<Vec<_>>()));
        }
        let faces = directed_faces(&orders)?;
        let right = faces.keys().flat_map(|f| darts(f).map(move |d| (d, f.clone()))).collect();
        let unit = discs.values().map(|d| d.size()).fold(f64::INFINITY, f64::min);
        let centers: Vec<Point> = discs.values().map(|d| d.center).collect();
        let span = centers.iter().flat_map(|a| centers.iter().map(move |b| a.dist(*b))).fold(0.0, f64::max);
        let far = 4.0 * (span + unit);
        Ok(Plane { discs, edges, orders, faces, right, unit, far })
    }

    /// `p` から `q` の方向へ半直線をたどる。最初に当たる辺まで（辺に当たらなければ `q` まで）に
    /// 黒丸を横切れば `None` を返す。それ以外は、最初に当たる辺と、`p` がそのどちら側にあるかで
    /// 面を求める。辺に当たらなければ `Some(None)` を返す。
    fn look(&self, p: Point, q: Point) -> Option<Option<Walk>> {
        let hit = self
            .edges
            .iter()
            .filter_map(|e| ray_hit(p, q, e.shown).map(|t| (t, e)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let reach = hit.map_or(q, |(t, _)| p.plus(q.minus(p).times(t)));
        if !self.discs.values().all(|d| d.clears(p, reach)) {
            return None;
        }
        let Some((_, e)) = hit else { return Some(None) };
        let [a, b] = e.shown;
        let dart = if b.minus(a).cross(p.minus(a)) > 0.0 { (e.u, e.v) } else { (e.v, e.u) };
        Some(self.right.get(&dart).cloned())
    }

    /// `p` を含む面。複数の方向に半直線を伸ばし、黒丸を横切らずに最初の辺か
    /// 無限遠まで届く方向のうち、最初に見つかったものを使う。
    /// 辺に当たらずに無限遠まで届けば `None` を返す。
    fn face_at(&self, p: Point) -> Result<Option<Walk>, String> {
        need(self.discs.values().all(|d| !d.contains(p)), || {
            format!("({:.2}, {:.2}) is inside a disc", p.x, p.y)
        })?;
        (0..24)
            .find_map(|k| {
                let angle = 0.1234 + k as f64 * PI / 12.0;
                let reach = self.far + self.discs.values().map(|d| p.dist(d.center)).fold(0.0, f64::max);
                self.look(p, p.plus(Point { x: angle.cos(), y: angle.sin() }.times(reach)))
            })
            .ok_or_else(|| format!("cannot tell which face ({:.2}, {:.2}) lies in", p.x, p.y))
    }

    /// 無限面を求める。遠方の点からいずれかの辺の中点へ直進し、出発点を含む面を調べる。
    fn outer(&self) -> Result<Walk, String> {
        self.edges
            .iter()
            .flat_map(|e| [1.0, -1.0].map(|side| (e, side)))
            .find_map(|(e, side)| {
                let [a, b] = e.shown;
                let middle = a.plus(b).times(0.5);
                let normal = Point { x: a.y - b.y, y: b.x - a.x }.times(side / a.dist(b));
                let far = middle.plus(normal.times(self.far));
                self.look(far, middle.minus(normal.times(1e-3 * self.unit))).flatten()
            })
            .ok_or_else(|| "cannot find the outer face".into())
    }

    /// 有向辺のすぐ右側の面に取るサンプル点。
    fn samples(&self, (u, v): (u32, u32)) -> Vec<Point> {
        let e = self.edges.iter().find(|e| (e.u, e.v) == (u.min(v), u.max(v))).expect("dart of an edge");
        let [a, b] = if u < v { e.shown } else { [e.shown[1], e.shown[0]] };
        let d = b.minus(a);
        let right = Point { x: -d.y, y: d.x }.times(SAMPLE_OFFSET * self.unit / d.norm());
        [0.2, 0.35, 0.5, 0.65, 0.8].iter().map(|&t| a.plus(d.times(t)).plus(right)).collect()
    }

    /// 塗りは図全体を囲み、図の外側の境界に沿って穴を設ける。面が1つだけなら穴は不要。
    /// これで無限面だけが塗られる。各辺のそばにサンプル点を取り、無限面だけが塗られ、
    /// 塗りの上に描いた白い装飾で、塗りが辺の端から端まで隠れていないことを確認する。
    fn designated(&self, shading: &Shading, overlays: &[Vec<Point>]) -> Result<Walk, String> {
        let outer = self.outer()?;
        let centers: Vec<Point> = self.discs.values().map(|d| d.center).collect();
        let (boxes, holes): (Vec<&Vec<Point>>, Vec<&Vec<Point>>) =
            shading.rings.iter().partition(|ring| centers.iter().all(|c| winding(*c, ring) != 0));
        need(boxes.len() == 1 && holes.len() <= 1, || {
            "expected one shading ring around the drawing and at most one hole".into()
        })?;
        let ring = boxes[0];
        for e in &self.edges {
            need(ring_segments(ring).all(|s| !segments_meet(s, e.shown)), || {
                format!("the shading ring crosses edge {:?}", (e.u, e.v))
            })?;
        }
        if let Some(hole) = holes.first() {
            let shaded = self.hole_walk(ring, hole, shading.even_odd)?;
            need(shaded == outer, || format!("shaded boundary {shaded:?} differs from exterior {outer:?}"))?;
        } else {
            need(self.faces.values().sum::<usize>() == 1, || "solid shading with multiple faces".into())?;
        }
        self.check_paint(shading, overlays, &outer)?;
        Ok(outer)
    }

    /// 塗りの穴 `hole` の角を順に黒丸の頂点に置き換え、外側を右に見てたどる境界ウォークを返す。
    /// 穴は塗られておらず、描いた頂点を角とする多角形で、塗りの外枠 `ring` とも自分自身とも交わらない。
    fn hole_walk(&self, ring: &[Point], hole: &[Point], even_odd: bool) -> Result<Walk, String> {
        let hole = &simplify(hole);
        need(even_odd || area2(ring) * area2(hole) < 0.0, || "the shading hole is filled".into())?;
        let mut walk =
            hole.iter()
                .map(|p| {
                    self.discs.iter().find(|(_, d)| d.contains(*p)).map(|(&i, _)| i).ok_or_else(|| {
                        format!("shading corner ({:.2}, {:.2}) is not inside a disc", p.x, p.y)
                    })
                })
                .collect::<Result<Vec<u32>, String>>()?;
        need(area2(hole) != 0.0 && walk.iter().collect::<BTreeSet<_>>().len() == walk.len(), || {
            "shading hole is not a polygon of drawn vertices".into()
        })?;
        for (k, s) in ring_segments(hole).enumerate() {
            need(ring_segments(ring).all(|r| !segments_meet(r, s)), || {
                "the shading hole meets its ring".into()
            })?;
            let n = hole.len();
            for (j, t) in ring_segments(hole).enumerate().skip(k + 2) {
                need((j + 1) % n == k || !segments_meet(s, t), || "the shading hole crosses itself".into())?;
            }
        }
        // `y` 軸が下向きなので、符号付き面積が負なら外側が右になる。
        if area2(hole) > 0.0 {
            walk.reverse();
        }
        Ok(cyclic(&walk))
    }

    /// 各面の各辺のそばにサンプル点を取り、無限面 `outer` の側だけが塗られ、無限面の側では
    /// 塗りの上に描いた装飾 `overlays` がサンプル点をすべては隠していないことを確かめる。
    fn check_paint(&self, shading: &Shading, overlays: &[Vec<Point>], outer: &Walk) -> Result<(), String> {
        let painted = |p: Point| {
            let count = |w: i32| if shading.even_odd { w % 2 != 0 } else { w != 0 };
            count(shading.rings.iter().map(|r| winding(p, r)).sum())
        };
        let hidden = |p: Point| overlays.iter().any(|o| winding(p, o) != 0);
        for face in self.faces.keys() {
            for dart in darts(face) {
                let samples = self.samples(dart);
                if face == outer {
                    need(samples.iter().all(|p| painted(*p)), || {
                        format!("the shading does not reach edge {dart:?} of the designated face")
                    })?;
                    need(samples.iter().any(|p| !hidden(*p)), || {
                        format!("decoration hides the shading along edge {dart:?}")
                    })?;
                } else {
                    need(samples.iter().all(|p| !painted(*p)), || {
                        format!("the shading paints face {face:?}")
                    })?;
                }
            }
        }
        Ok(())
    }

    /// 矢じりは三角形で、軸の直線に最も近い角が先端である。矢印は残りの2つの角の中点から
    /// 先端を指す。矢印はちょうど1本の辺に沿い、その辺の両端の黒丸の間に収まる必要がある。
    fn arrow(&self, arrow: &crate::svg::Arrow) -> Result<(u32, u32), String> {
        let [s0, s1] = arrow.shaft;
        let axis = s1.minus(s0).times(1.0 / s1.minus(s0).norm());
        let off_line = |p: &Point| axis.cross(p.minus(s0)).abs();
        let mut corners = arrow.head.clone();
        corners.sort_by(|a, b| off_line(a).total_cmp(&off_line(b)));
        need(area2(&arrow.head).abs() / 2.0 >= HEAD_AREA * self.unit * self.unit, || {
            "the arrowhead is too small to see".into()
        })?;
        need(off_line(&corners[1]) - off_line(&corners[0]) >= HEAD_MARGIN * self.unit, || {
            "the arrowhead has no clear apex".into()
        })?;
        let apex = corners[0];
        let base = corners[1].plus(corners[2]).times(0.5);
        let direction = apex.minus(base);
        let (tail, end) = if s0.dist(base) < s1.dist(base) { (s1, s0) } else { (s0, s1) };
        need(end.minus(tail).dot(direction) > 0.0 && apex.minus(end).dot(direction) > 0.0, || {
            "the arrowhead does not point along its shaft away from the tail".into()
        })?;
        need(
            inside_triangle(end, &arrow.head)
                || distance_to_ring(end, &arrow.head) <= HEAD_MARGIN * self.unit,
            || "arrowhead is detached from shaft".into(),
        )?;
        let mut candidates = Vec::new();
        for e in &self.edges {
            let [a, b] = e.line;
            let length = b.minus(a).norm();
            let along = b.minus(a).times(1.0 / length);
            let (t0, t1) = (tail.minus(a).dot(along), apex.minus(a).dot(along));
            let offset = along.cross(tail.minus(a)).abs().max(along.cross(apex.minus(a)).abs());
            let reach = ARROW_REACH * self.discs[&e.u].extent().max(self.discs[&e.v].extent());
            if 0.0 < t0.min(t1)
                && t0.max(t1) < length
                && along.cross(direction).abs() < ARROW_SLOPE * direction.norm()
                && offset < reach
            {
                candidates.push(if along.dot(direction) > 0.0 { (e.u, e.v) } else { (e.v, e.u) });
            }
        }
        match candidates.as_slice() {
            [root] => Ok(*root),
            _ => Err(format!("arrow matches {} edges: {candidates:?}", candidates.len())),
        }
    }

    /// 面の記号は非指定三辺面の内側にあり、どの辺からも離れていなければならない。
    fn face_labels(&self, panel: &Panel, designated: &Walk) -> Result<BTreeMap<usize, Walk>, String> {
        let mut labels = BTreeMap::new();
        for text in &panel.face_labels {
            let content = &text.content;
            let kana = KANA
                .iter()
                .position(|k| content.chars().eq([*k]))
                .ok_or_else(|| format!("unexpected face label {content:?}"))?;
            let face = self.face_at(text.center)?.unwrap_or_else(|| designated.clone());
            need(face != *designated && is_triangle(&face), || {
                format!("face label {content} is not in a non-designated triangle")
            })?;
            need(
                self.edges
                    .iter()
                    .all(|e| distance_to_segment(text.center, e.shown) >= SAMPLE_OFFSET * self.unit),
                || format!("face label {content} sits on an edge"),
            )?;
            need(labels.insert(kana, face).is_none(), || format!("duplicate face label {content}"))?;
        }
        Ok(labels)
    }
}

/// 次数ラベル `5`、`5〜6`、`6以上` をパースする。本書の図では範囲を「〜」だけで表す。
fn parse_interval(label: &str) -> Result<Interval, String> {
    let bad = || format!("unrecognized degree label {label:?}");
    let number = |s: &str| -> Result<u32, String> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        s.parse().map_err(|_| bad())
    };
    if let Some(low) = label.strip_suffix("以上") {
        return Ok((number(low)?, None));
    }
    match label.split_once('〜') {
        Some((low, high)) => Ok((number(low)?, Some(number(high)?))),
        None => number(label).map(|d| (d, Some(d))),
    }
}

/// 次数ラベルは、ラベルの中心から黒丸の中心までの距離が最小になる黒丸に対応する。
/// 2番目に近い黒丸の中心までの距離との差が十分に大きくなければならない。
fn read_degrees(
    panel: &Panel,
    discs: &BTreeMap<u32, &Disc>,
    unit: f64,
) -> Result<BTreeMap<u32, Interval>, String> {
    let mut degrees = BTreeMap::new();
    for label in &panel.degrees {
        let mut ranked: Vec<(f64, u32)> =
            discs.iter().map(|(&i, d)| (label.center.dist(d.center), i)).collect();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (nearest, owner) = ranked[0];
        need(ranked.get(1).is_none_or(|&(next, _)| next - nearest >= OWNER_MARGIN * unit), || {
            format!("ambiguous owner for degree label {:?}", label.content)
        })?;
        let interval = parse_interval(&label.content)?;
        need(degrees.insert(owner, interval).is_none(), || {
            format!("multiple degree labels at position {owner}")
        })?;
    }
    need(degrees.keys().eq(discs.keys()), || "vertices and degree labels do not match".into())?;
    Ok(degrees)
}

/// 閉じた折れ線から、進行方向が変わらない点と、前後の点と重なる点を取り除く。
/// これらを除いても塗りの範囲は変わらない。
fn simplify(ring: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = ring.to_vec();
    loop {
        let n = out.len();
        let straight = (0..n).find(|&i| {
            let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
            let (u, v) = (b.minus(a), c.minus(b));
            u.cross(v).abs() <= 1e-9 * u.norm() * v.norm() && u.dot(v) >= 0.0
        });
        match straight {
            Some(i) if n > 3 => {
                out.remove(i);
            }
            _ => return out,
        }
    }
}

fn area2(points: &[Point]) -> f64 {
    points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a.cross(*b)).sum()
}

fn ring_segments(ring: &[Point]) -> impl Iterator<Item = [Point; 2]> + '_ {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| [*a, *b])
}

/// 点 `p` の周りでの閉じた折れ線の巻き数。外側では 0。
fn winding(p: Point, ring: &[Point]) -> i32 {
    ring_segments(ring)
        .map(|[a, b]| {
            let side = b.minus(a).cross(p.minus(a));
            match (a.y <= p.y, b.y <= p.y) {
                (true, false) if side > 0.0 => 1,
                (false, true) if side < 0.0 => -1,
                _ => 0,
            }
        })
        .sum()
}

fn inside_triangle(p: Point, t: &[Point]) -> bool {
    winding(p, t) != 0
}

fn distance_to_segment(p: Point, [a, b]: [Point; 2]) -> f64 {
    let ab = b.minus(a);
    let t = (p.minus(a).dot(ab) / ab.dot(ab)).clamp(0.0, 1.0);
    p.dist(a.plus(ab.times(t)))
}

fn distance_to_ring(p: Point, ring: &[Point]) -> f64 {
    ring_segments(ring).map(|s| distance_to_segment(p, s)).fold(f64::INFINITY, f64::min)
}

/// 端点を含む2つの線分に共通点があるかを判定する。
fn segments_meet([p1, p2]: [Point; 2], [p3, p4]: [Point; 2]) -> bool {
    let orient = |a: Point, b: Point, c: Point| b.minus(a).cross(c.minus(a));
    let on = |a: Point, b: Point, c: Point| {
        c.x >= a.x.min(b.x) && c.x <= a.x.max(b.x) && c.y >= a.y.min(b.y) && c.y <= a.y.max(b.y)
    };
    let (d1, d2, d3, d4) = (orient(p3, p4, p1), orient(p3, p4, p2), orient(p1, p2, p3), orient(p1, p2, p4));
    (d1 * d2 < 0.0 && d3 * d4 < 0.0)
        || (d1 == 0.0 && on(p3, p4, p1))
        || (d2 == 0.0 && on(p3, p4, p2))
        || (d3 == 0.0 && on(p1, p2, p3))
        || (d4 == 0.0 && on(p1, p2, p4))
}

/// `p` から `q` の方向に伸ばした半直線が線分 `s` と交わる位置を、`p` からの距離の、線分 `p q` の長さに対する比で返す。
fn ray_hit(p: Point, q: Point, [a, b]: [Point; 2]) -> Option<f64> {
    let (r, s) = (q.minus(p), b.minus(a));
    let denom = r.cross(s);
    if denom == 0.0 {
        return None;
    }
    let t = a.minus(p).cross(s) / denom;
    let u = a.minus(p).cross(r) / denom;
    (t > 0.0 && (0.0..=1.0).contains(&u)).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::parse_interval;

    #[test]
    fn degree_labels() {
        assert_eq!(parse_interval("5"), Ok((5, Some(5))));
        assert_eq!(parse_interval("5〜6"), Ok((5, Some(6))));
        assert_eq!(parse_interval("6以上"), Ok((6, None)));
        for bad in ["5–6", "5-6", "5~6", "5〜", "〜6", "以上", "+5", "５", "5 〜 6", ""] {
            assert!(parse_interval(bad).is_err(), "{bad:?}");
        }
    }
}
