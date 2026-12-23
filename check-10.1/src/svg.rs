//! 付録Bのシートを読み込む。各パネルで役割が指定された要素をシートのユーザー座標系で
//! 取り出し、読み取った内容が実際の描画と一致することを確認する。
//!
//! シートはまず図に使えるSVGのサブセット（`dialect`）に従う必要がある。
//! 描画を決める情報はすべてここで読み取る。マークアップから採用するのは
//! 役割（`data-role`）と番号（`data-rule`、`data-pos`）だけで、
//! 2つの番号は描画される文字列とも照合する。残りは `figure` が座標と文字列だけから求める。
//! 次のいずれかに該当するシートはエラーとする。
//! - 描画される要素に役割がなく、`<g data-role="decoration">` の中にもない。
//! - 役割が指定された要素がはっきり見えない。描画色がない、背景になり得る色（位置番号なら黒丸）との
//!   コントラストが不足している、または線幅がない場合が該当する。
//! - 装飾に、パネルの記号の下に敷く白い矩形以外のものが含まれている。
//!   パネル内の装飾は、そのパネルのラベルの外接矩形のいずれかに収まる必要もある。
//! - 2つのパネルの領域が重なるか、パネルがシートの表示領域からはみ出す。

mod dialect;
mod syntax;

use syntax::{Affine, Element, Scanner, numbers, parse};

const CONTAINERS: &[&str] = &["g"];
const GRAPHICS: &[&str] = &["path", "line", "polygon", "rect", "circle", "text"];
/// 記号のコントラストの下限。背景になり得る各色について、RGB各成分の差の和に不透明度を掛ける。
const MIN_CONTRAST: f64 = 150.0;
type Color = [f64; 3];
const WHITE: Color = [255.0; 3];
/// 指定面の塗りは意図的に淡くしているが、白と区別できなければならない。
const MIN_SHADING_CONTRAST: f64 = 30.0;
/// ラベルの下地がグリフからはみ出してよい距離の上限。ラベルの `size` を単位とする。
const BACKING_MARGIN: f64 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn minus(self, o: Point) -> Point {
        Point { x: self.x - o.x, y: self.y - o.y }
    }
    pub fn plus(self, o: Point) -> Point {
        Point { x: self.x + o.x, y: self.y + o.y }
    }
    pub fn times(self, k: f64) -> Point {
        Point { x: self.x * k, y: self.y * k }
    }
    pub fn cross(self, o: Point) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn dot(self, o: Point) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn norm(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: Point) -> f64 {
        self.minus(o).norm()
    }
}

/// テキストと、描画するグリフの外接矩形の概算。矩形の頂点はユーザー座標系で、
/// フォントサイズはユーザー単位で保持する。
#[derive(Debug, Clone)]
pub struct Text {
    pub content: String,
    pub center: Point,
    pub corners: [Point; 4],
    pub size: f64,
    /// フォントサイズに座標変換による平均伸縮率を掛けた値。
    pub em: f64,
}

/// 位置番号付きの黒丸。ローカル座標系では円で、座標変換によって
/// ユーザー座標系では楕円になることがある。点や線分との判定はローカル座標系で厳密に行う。
#[derive(Debug, Clone)]
pub struct Disc {
    pub pos: u32,
    pub center: Point,
    radius: f64,
    to_user: Affine,
    to_local: Affine,
    pub number: Text,
}

impl Disc {
    fn local(&self, p: Point) -> Point {
        self.to_local.apply(p)
    }
    fn local_center(&self) -> Point {
        self.local(self.center)
    }
    pub fn contains(&self, p: Point) -> bool {
        self.local(p).dist(self.local_center()) < self.radius
    }
    /// ユーザー座標系での黒丸の中心から輪郭までの最大距離。
    pub fn extent(&self) -> f64 {
        self.radius * self.to_user.max_stretch()
    }
    /// 2つの黒丸が共通点を持つかを判定する。同じ座標変換なら、同じローカル座標系で円として
    /// 厳密に判定する。座標変換が異なる場合は、それぞれ最大半径の円で近似するため、
    /// 不合格と判定する範囲が広がることがある。
    pub fn overlaps(&self, other: &Disc) -> bool {
        let probes = [Point { x: 0.0, y: 0.0 }, Point { x: 1.0, y: 0.0 }, Point { x: 0.0, y: 1.0 }];
        let same = probes.iter().all(|p| self.local(*p).dist(other.local(*p)) < 1e-9);
        if same {
            self.local_center().dist(other.local_center()) <= self.radius + other.radius
        } else {
            self.center.dist(other.center) <= self.extent() + other.extent()
        }
    }
    /// 多角形 `ring`（テキストの外接矩形）が、境界も含め黒丸と共通点を持つかを判定する。
    pub fn meets(&self, ring: &[Point]) -> bool {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        let center = self.center;
        let inside = sides
            .clone()
            .map(|(a, b)| b.minus(*a).cross(center.minus(*a)))
            .fold((true, true), |(pos, neg), c| (pos && c >= 0.0, neg && c <= 0.0));
        inside.0 || inside.1 || sides.into_iter().any(|(a, b)| !self.clears(*a, *b))
    }
    /// ユーザー座標系で黒丸と面積が等しい円の半径。検査で使う距離の単位とし、
    /// 図を拡大・縮小しても判定が変わらないようにする。
    pub fn size(&self) -> f64 {
        self.radius * self.to_user.det().sqrt()
    }
    /// 黒丸の周上の点をユーザー座標系で返す。
    pub fn boundary(&self, n: usize) -> Vec<Point> {
        let c = self.local_center();
        (0..n)
            .map(|i| {
                let a = i as f64 * 2.0 * std::f64::consts::PI / n as f64;
                self.to_user.apply(Point { x: c.x + self.radius * a.cos(), y: c.y + self.radius * a.sin() })
            })
            .collect()
    }
    /// 線分 `a b` が黒丸の外側だけを通るかを判定する。
    pub fn clears(&self, a: Point, b: Point) -> bool {
        let (a, b, c) = (self.local(a), self.local(b), self.local_center());
        let ab = b.minus(a);
        let t = (c.minus(a).dot(ab) / ab.dot(ab)).clamp(0.0, 1.0);
        a.plus(ab.times(t)).dist(c) > self.radius
    }
    /// `inside` から `outside` に向かう線分が黒丸から出る位置を表すパラメータ
    /// `t`（`[0, 1]`）。
    pub fn exit(&self, inside: Point, outside: Point) -> f64 {
        let (a, b, c) = (self.local(inside), self.local(outside), self.local_center());
        let (d, f) = (b.minus(a), a.minus(c));
        let (qa, qb, qc) = (d.dot(d), 2.0 * f.dot(d), f.dot(f) - self.radius * self.radius);
        ((-qb + (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone)]
pub struct Arrow {
    pub shaft: [Point; 2],
    pub head: Vec<Point>,
}

/// 指定面の塗り。閉じた折れ線の列で表す。
#[derive(Debug, Clone)]
pub struct Shading {
    pub rings: Vec<Vec<Point>>,
    pub even_odd: bool,
}

/// 1つのパネル（1つの規則）の要素を役割ごとに保持する。
#[derive(Debug, Default)]
pub struct Panel {
    pub rule: u32,
    pub headings: Vec<Text>,
    pub captions: Vec<Text>,
    pub shadings: Vec<Shading>,
    pub edges: Vec<[Point; 2]>,
    pub vertices: Vec<Disc>,
    pub arrows: Vec<Arrow>,
    pub charges: Vec<Text>,
    pub degrees: Vec<Text>,
    pub face_labels: Vec<Text>,
    /// 指定面の塗りの上に描くラベルの下地。覆ってよいのは指定面の塗りだけである。
    pub overlays: Vec<Vec<Point>>,
    /// 直前に読み取った要素の描画レイヤー（`layer` を参照）。
    layer: Option<usize>,
    /// ストローク幅の最大値の半分。ユーザー単位で保持する。
    pub half_stroke: f64,
    /// パネルの描画範囲を見積もるための点。装飾の矩形は含まない。
    ink: Vec<Point>,
    /// 記号の背景になり得る色。白、指定面の塗り、塗りの上に描く各ラベルの下地の色。
    grounds: Vec<Color>,
    shading_color: Option<Color>,
    /// 各線の幅に座標変換による平均伸縮率を掛けた値の最小値。
    pub thinnest: f64,
    area: Area,
}

/// パネル内の装飾用矩形の描画領域。
struct Cover {
    panel: usize,
    region: Vec<Point>,
}

/// パネルの描画レイヤーを下から上へ並べる。必要な箇所だけを覆うよう、要素は
/// この順で出現する必要がある。指定面の塗りの上に下地、下地の上にラベルと線、
/// 辺の端の上に黒丸、黒丸の上に位置番号を描く。
fn layer(role: &str) -> usize {
    match role {
        "designated-face" => 0,
        "decoration" => 1,
        "vertex" => 3,
        "face-label" => 4,
        _ => 2,
    }
}

/// ユーザー座標系で座標軸に平行な矩形。
#[derive(Debug, Clone, Copy)]
struct Area {
    min: Point,
    max: Point,
}

impl Default for Area {
    fn default() -> Self {
        let inf = f64::INFINITY;
        Area { min: Point { x: inf, y: inf }, max: Point { x: -inf, y: -inf } }
    }
}

impl Area {
    fn of(points: &[Point]) -> Area {
        let mut area = Area::default();
        points.iter().for_each(|p| area.add(*p));
        area
    }
    fn add(&mut self, p: Point) {
        self.min = Point { x: self.min.x.min(p.x), y: self.min.y.min(p.y) };
        self.max = Point { x: self.max.x.max(p.x), y: self.max.y.max(p.y) };
    }
    fn grow(&self, by: f64) -> Area {
        self.widen(Point { x: by, y: by })
    }
    fn widen(&self, by: Point) -> Area {
        Area { min: self.min.minus(by), max: self.max.plus(by) }
    }
    fn overlaps(&self, o: &Area) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }
    fn contains(&self, o: &Area) -> bool {
        self.min.x <= o.min.x && o.max.x <= self.max.x && self.min.y <= o.min.y && o.max.y <= self.max.y
    }
}

/// シート全体を検査した後、全パネルを文書内での出現順に読み込む。
pub fn read_sheet(source: &str) -> Result<Vec<Panel>, String> {
    let root = parse(source)?;
    if root.is_foreign() || root.name != "svg" {
        return Err("unsupported SVG root (expected <svg> in the SVG namespace)".into());
    }
    dialect::check(&root)?;
    let view = match root.attr("viewBox") {
        Some(v) => match numbers(v)?.as_slice() {
            &[x, y, w, h] => Some(Area { min: Point { x, y }, max: Point { x: x + w, y: y + h } }),
            _ => return Err("bad viewBox".into()),
        },
        None => None,
    };
    if let Some(view) = &view {
        let (w, h) = (view.max.x - view.min.x, view.max.y - view.min.y);
        let size = |name| root.attr(name).map(syntax::plain).transpose();
        let ok = w > 0.0
            && h > 0.0
            && match (size("width")?, size("height")?) {
                (None, None) => true,
                (Some(a), Some(b)) => a > 0.0 && b > 0.0 && (a * h - b * w).abs() <= 1e-6 * a * h,
                (Some(a), None) => a > 0.0,
                (None, Some(b)) => b > 0.0,
            };
        if !ok {
            return Err("the sheet's width, height and viewBox must be positive and of one aspect".into());
        }
    }
    let mut reader = Walker { panels: Vec::new(), covers: Vec::new(), view };
    for child in root.elements() {
        reader.walk(child, &Context::default(), None)?;
    }
    reader.finish()
}

struct Walker {
    panels: Vec<Panel>,
    covers: Vec<Cover>,
    view: Option<Area>,
}

impl Walker {
    fn walk(&mut self, el: &Element, parent: &Context, panel: Option<usize>) -> Result<(), String> {
        if el.is_foreign() || !GRAPHICS.contains(&el.name.as_str()) && !CONTAINERS.contains(&el.name.as_str())
        {
            return Ok(()); // `title`、`desc`、`metadata`、空の `defs`、別の名前空間の要素
        }
        let ctx = parent.enter(el)?;
        match (el.attr("data-role"), panel) {
            (Some("decoration"), _) => self.decoration(el, &ctx, panel),
            (Some("panel"), None) if el.name == "g" => {
                let rule = el.number_attr("data-rule")?;
                self.panels.push(Panel {
                    rule,
                    grounds: vec![WHITE],
                    thinnest: f64::INFINITY,
                    ..Panel::default()
                });
                let index = self.panels.len() - 1;
                el.elements().try_for_each(|child| self.walk(child, &ctx, Some(index)))
            }
            (Some(role), Some(index)) if role != "panel" => self.part(index, role, el, &ctx),
            (Some(role), _) => Err(format!("misplaced data-role=\"{role}\" on {}", el.describe())),
            (None, _) if el.name == "g" => el.elements().try_for_each(|child| self.walk(child, &ctx, panel)),
            (None, _) => Err(format!("drawn element without a role: {}", el.describe())),
        }
    }

    /// 装飾はストロークのない白い矩形。
    fn decoration(&mut self, el: &Element, ctx: &Context, panel: Option<usize>) -> Result<(), String> {
        for (shape, c) in leaves(el, ctx)? {
            if shape.name != "rect"
                || c.stroke.is_some()
                || c.fill.as_deref().is_some_and(|f| rgb(f) != Some([255; 3]))
            {
                return Err(format!(
                    "a decoration may only be an unstroked white rect: {}",
                    shape.describe()
                ));
            }
            let (vw, vh) = self.view.map_or((f64::NAN, f64::NAN), |v| (v.max.x - v.min.x, v.max.y - v.min.y));
            // レンダラーと同じく、パーセント指定は `viewBox` を基準に換算する。
            let size = |name, of: f64| match shape.attr(name) {
                None => Ok(0.0),
                Some(v) => match v.trim().strip_suffix('%') {
                    Some(p) => syntax::plain(p).map(|p| p * of / 100.0),
                    None => syntax::plain(v),
                },
            };
            let (x, y, w, h) = (size("x", vw)?, size("y", vh)?, size("width", vw)?, size("height", vh)?);
            let region = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
                .map(|(dx, dy)| c.transform.apply(Point { x: x + dx, y: y + dy }))
                .to_vec();
            match panel {
                None if !self.panels.is_empty() => {
                    return Err("a sheet-level decoration is painted after a rule's figure".into());
                }
                None => {}
                Some(index) => {
                    let p = &mut self.panels[index];
                    if !matches!(p.layer, Some(0 | 1)) {
                        return Err(format!(
                            "a decoration of rule {} must come after the shading and before the other parts",
                            p.rule
                        ));
                    }
                    p.layer = Some(1);
                    if let Some(shading) = p.shading_color {
                        p.grounds.push(c.over(c.fill.as_deref(), c.fill_opacity, shading));
                    }
                    self.covers.push(Cover { panel: index, region });
                }
            }
        }
        Ok(())
    }

    /// パネルで役割が指定された要素1つを変換する。要素は図形か図形のグループ。
    fn part(&mut self, index: usize, role: &str, el: &Element, ctx: &Context) -> Result<(), String> {
        let shapes = leaves(el, ctx)?;
        let one = |tag| only(&shapes, tag, role, el);
        let pair = |first, second| two(&shapes, [first, second], role, el);
        let panel = &mut self.panels[index];
        let rank = layer(role);
        if panel.layer.is_some_and(|l| l > rank) || (rank == 0 && panel.layer.is_some()) {
            return Err(format!("rule {}: data-role=\"{role}\" is painted out of order", panel.rule));
        }
        panel.layer = Some(rank);
        for (shape, c) in &shapes {
            if shape.name != "line" && c.stroke.is_some() {
                return Err(format!("only lines may be stroked: {}", shape.describe()));
            }
            if c.stroke.is_some() {
                // ストロークは線から幅の半分まではみ出す。四角い線端では角がさらに出る。
                // 座標変換による伸縮も考慮する。
                let half = c.stroke_width / 2.0;
                panel.half_stroke = panel.half_stroke.max(half * c.transform.max_stretch());
                panel.thinnest = panel.thinnest.min(c.stroke_width * c.transform.det().sqrt());
                let reach = c.transform.reach().times(half * std::f64::consts::SQRT_2);
                for end in read_line(shape, c)? {
                    for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                        panel.ink.push(end.plus(Point { x: sx * reach.x, y: sy * reach.y }));
                    }
                }
            }
        }
        match role {
            "heading" | "designated-face-caption" | "face-label" | "degree" | "charge" => {
                let (text, c) = one("text")?;
                c.show(text, c.fill.as_deref(), c.fill_opacity, MIN_CONTRAST, &panel.grounds)?;
                let text = read_text(text, c)?;
                panel.ink.extend(text.corners);
                match role {
                    "heading" => panel.headings.push(text),
                    "designated-face-caption" => panel.captions.push(text),
                    "face-label" => panel.face_labels.push(text),
                    "degree" => panel.degrees.push(text),
                    _ => panel.charges.push(text),
                }
            }
            "edge" => {
                let (line, c) = one("line")?;
                c.show_stroke(line, &panel.grounds)?;
                panel.edges.push(read_line(line, c)?);
            }
            "designated-face" => {
                let (path, c) = one("path")?;
                c.show(path, c.fill.as_deref(), c.fill_opacity, MIN_SHADING_CONTRAST, &[WHITE])?;
                panel.shading_color = Some(c.over(c.fill.as_deref(), c.fill_opacity, WHITE));
                panel.grounds.extend(panel.shading_color);
                let shading = read_path(path, c)?;
                panel.ink.extend(shading.rings.iter().flatten());
                panel.shadings.push(shading);
            }
            "vertex" => {
                let [(circle, cc), (text, tc)] = pair("circle", "text")?;
                cc.show(circle, cc.fill.as_deref(), cc.fill_opacity, MIN_CONTRAST, &panel.grounds)?;
                // 位置番号は黒丸の上に描く。黒丸が不透明になるのは不透明に塗った場合だけ。
                let discs: Vec<Color> =
                    panel.grounds.iter().map(|g| cc.over(cc.fill.as_deref(), cc.fill_opacity, *g)).collect();
                tc.show(text, tc.fill.as_deref(), tc.fill_opacity, MIN_CONTRAST, &discs)?;
                let transform = cc.transform;
                let disc = Disc {
                    pos: el.number_attr("data-pos")?,
                    center: transform.apply(point(circle, "cx", "cy")?),
                    radius: circle.number("r")?,
                    to_user: transform,
                    to_local: transform.inverse()?,
                    number: read_text(text, tc)?,
                };
                panel.ink.extend(disc.boundary(64));
                panel.ink.extend(disc.number.corners);
                panel.vertices.push(disc);
            }
            "arrow" => {
                let [(line, lc), (polygon, pc)] = pair("line", "polygon")?;
                lc.show_stroke(line, &panel.grounds)?;
                pc.show(polygon, pc.fill.as_deref(), pc.fill_opacity, MIN_CONTRAST, &panel.grounds)?;
                let head = pairs(&syntax::points(polygon.attr("points").unwrap_or(""))?)?;
                if head.len() != 3 {
                    return Err(format!("arrowhead must be a triangle: {}", polygon.describe()));
                }
                let head: Vec<Point> = head.into_iter().map(|p| pc.transform.apply(p)).collect();
                panel.ink.extend(&head);
                panel.arrows.push(Arrow { shaft: read_line(line, lc)?, head });
            }
            _ => return Err(format!("unknown data-role=\"{role}\": {}", el.describe())),
        }
        Ok(())
    }

    /// パネル同士の領域、シートの表示領域、装飾の関係を検査する。
    fn finish(mut self) -> Result<Vec<Panel>, String> {
        for panel in &mut self.panels {
            panel.area = panel_area(panel);
            if let Some(view) = &self.view
                && !view.contains(&panel.area)
            {
                return Err(format!("rule {} reaches outside the visible sheet", panel.rule));
            }
        }
        for (k, a) in self.panels.iter().enumerate() {
            for b in &self.panels[k + 1..] {
                if a.area.overlaps(&b.area) {
                    return Err(format!("the areas of rules {} and {} overlap", a.rule, b.rule));
                }
            }
        }
        for cover in self.covers {
            let panel = &mut self.panels[cover.panel];
            let area = Area::of(&cover.region);
            let labels =
                [&panel.headings, &panel.captions, &panel.charges, &panel.degrees, &panel.face_labels];
            let backs_a_label = labels
                .into_iter()
                .flatten()
                .any(|t| Area::of(&t.corners).grow(BACKING_MARGIN * t.size).contains(&area));
            if !backs_a_label {
                return Err(format!("a decoration of rule {} is not behind one of its labels", panel.rule));
            }
            panel.overlays.push(cover.region);
        }
        Ok(self.panels)
    }
}

/// ストロークのはみ出しも見込んで `panel.ink` に集めた点をすべて囲む、座標軸に平行な最小の矩形。
fn panel_area(panel: &Panel) -> Area {
    Area::of(&panel.ink)
}

fn only<'s, 'a>(
    shapes: &'s [(&'a Element, Context)],
    tag: &str,
    role: &str,
    el: &Element,
) -> Result<(&'a Element, &'s Context), String> {
    match shapes {
        [(shape, c)] if shape.name == tag => Ok((shape, c)),
        _ => Err(format!("data-role=\"{role}\" must draw exactly one <{tag}>: {}", el.describe())),
    }
}

fn two<'s, 'a>(
    shapes: &'s [(&'a Element, Context)],
    tags: [&str; 2],
    role: &str,
    el: &Element,
) -> Result<[(&'a Element, &'s Context); 2], String> {
    match shapes {
        [(a, ac), (b, bc)] if a.name == tags[0] && b.name == tags[1] => Ok([(*a, ac), (*b, bc)]),
        _ => Err(format!(
            "data-role=\"{role}\" must draw one <{}> and then one <{}>: {}",
            tags[0],
            tags[1],
            el.describe()
        )),
    }
}

/// 要素の中の描画対象となる図形。要素自体が図形ならその要素を返す。
/// 役割が指定された要素や装飾の中に、さらに役割が指定された要素があるとエラー。
fn leaves<'a>(el: &'a Element, ctx: &Context) -> Result<Vec<(&'a Element, Context)>, String> {
    if GRAPHICS.contains(&el.name.as_str()) {
        return Ok(vec![(el, ctx.clone())]);
    }
    let mut out = Vec::new();
    for child in el.elements().filter(|c| !c.is_foreign()) {
        if !GRAPHICS.contains(&child.name.as_str()) && !CONTAINERS.contains(&child.name.as_str()) {
            continue;
        }
        if let Some(role) = child.attr("data-role") {
            return Err(format!("data-role=\"{role}\" nested inside another role: {}", child.describe()));
        }
        out.extend(leaves(child, &ctx.enter(child)?)?);
    }
    Ok(out)
}

/// このSVGサブセットでは、テキストの位置は `x` と `y` で指定する1か所だけ。
/// テキストの一部分にスタイルを指定することはできない。
fn read_text(el: &Element, ctx: &Context) -> Result<Text, String> {
    let at = point(el, "x", "y")?;
    let content = el.text_content().trim().to_string();
    let size = ctx.font_size;
    // グリフの送り幅の概算。ASCIIは約 0.55 `em`、仮名と漢字は 1 `em`。
    let width: f64 = content.chars().map(|c| if c.is_ascii() { 0.55 } else { 1.0 }).sum::<f64>() * size;
    let left = match ctx.anchor.as_str() {
        "middle" => at.x - width / 2.0,
        "end" => at.x - width,
        _ => at.x,
    };
    // グリフはベースラインの上に約 0.85 `em`、下に約 0.15 `em` 広がる。
    let (top, bottom) = (at.y - 0.85 * size, at.y + 0.15 * size);
    let corners = [(left, top), (left + width, top), (left + width, bottom), (left, bottom)]
        .map(|(x, y)| ctx.transform.apply(Point { x, y }));
    let center = ctx.transform.apply(Point { x: left + width / 2.0, y: at.y - 0.35 * size });
    let em = size * ctx.transform.det().sqrt();
    let size = size * ctx.transform.max_stretch();
    Ok(Text { content, center, corners, size, em })
}

fn read_line(el: &Element, ctx: &Context) -> Result<[Point; 2], String> {
    Ok([point(el, "x1", "y1")?, point(el, "x2", "y2")?].map(|p| ctx.transform.apply(p)))
}

/// 閉じた多角形だけを許す。各サブパスは `moveto`、`lineto`（絶対または相対指定の
/// `L`、`H`、`V`）、`closepath` からなる。`closepath` の後に続けられるのは次の
/// `moveto` だけ。各サブパスの面積は 0 であってはならない。
fn read_path(el: &Element, ctx: &Context) -> Result<Shading, String> {
    let bad = |why: &str| format!("path {why}: {}", el.describe());
    let mut scan = Scanner::new(el.attr("d").unwrap_or(""));
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let mut current = Point::default();
    loop {
        scan.skip_space();
        if scan.done() {
            break;
        }
        let relative = match scan.command() {
            Some('M') => false,
            Some('m') => true,
            _ => return Err(bad("subpaths must start with a moveto")),
        };
        let take = |scan: &mut Scanner| scan.number().ok_or_else(|| bad("has bad numbers"));
        let base = if relative { current } else { Point::default() };
        current = Point { x: base.x + take(&mut scan)?, y: base.y + take(&mut scan)? };
        let mut ring = vec![current];
        let mut command = if relative { 'l' } else { 'L' };
        loop {
            scan.skip_space();
            if let Some(c) = scan.command() {
                command = c;
            }
            if command.eq_ignore_ascii_case(&'z') {
                break;
            }
            if scan.done() {
                return Err(bad("subpaths must end with a closepath"));
            }
            let relative = command.is_ascii_lowercase();
            let base = if relative { current } else { Point::default() };
            current = match command.to_ascii_uppercase() {
                'L' => Point { x: base.x + take(&mut scan)?, y: base.y + take(&mut scan)? },
                'H' => Point { x: base.x + take(&mut scan)?, y: current.y },
                'V' => Point { x: current.x, y: base.y + take(&mut scan)? },
                _ => return Err(bad("may only use M, L, H, V and Z")),
            };
            ring.push(current);
        }
        current = ring[0];
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        let ring: Vec<Point> = ring.into_iter().map(|p| ctx.transform.apply(p)).collect();
        let area: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.cross(*b)).sum();
        let span = Area::of(&ring);
        let size = span.max.minus(span.min).norm();
        if ring.len() < 3 || area.abs() <= 1e-9 * size * size {
            return Err(bad("has a subpath with no area"));
        }
        rings.push(ring);
    }
    Ok(Shading { rings, even_odd: ctx.fill_rule == "evenodd" })
}

fn point(el: &Element, x: &str, y: &str) -> Result<Point, String> {
    Ok(Point { x: el.number(x)?, y: el.number(y)? })
}

fn pairs(values: &[f64]) -> Result<Vec<Point>, String> {
    if !values.len().is_multiple_of(2) {
        return Err("odd number of coordinates".into());
    }
    Ok(values.chunks(2).map(|c| Point { x: c[0], y: c[1] }).collect())
}

/// 図に使える色の指定。`#rgb`、`#rrggbb`、`rgb(r, g, b)`、`white`、`black`。
fn rgb(color: &str) -> Option<[u8; 3]> {
    let c = color.trim().to_ascii_lowercase();
    let hex = |s: &str| u8::from_str_radix(s, 16).ok();
    // `#` の後はASCIIの16進数字だけを許す。`from_str_radix` が受け付ける符号を弾き、
    // 下のバイト単位のスライスが文字境界で区切られるようにする。
    let digits = c.strip_prefix('#').filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()));
    match c.as_str() {
        "white" => Some([255; 3]),
        "black" => Some([0; 3]),
        _ if c.starts_with('#') => match digits? {
            d if d.len() == 6 => Some([hex(&d[0..2])?, hex(&d[2..4])?, hex(&d[4..6])?]),
            d if d.len() == 3 => {
                let one = |i: usize| hex(&d[i..i + 1]).map(|v| v * 17);
                Some([one(0)?, one(1)?, one(2)?])
            }
            _ => None,
        },
        _ => {
            let inner = c.strip_prefix("rgb(")?.strip_suffix(')')?;
            let v: Vec<u8> = inner.split(',').map(|s| s.trim().parse().ok()).collect::<Option<_>>()?;
            <[u8; 3]>::try_from(v).ok()
        }
    }
}

/// 要素が祖先要素から引き継ぐ描画色、不透明度、座標変換、テキストの設定。
#[derive(Debug, Clone)]
struct Context {
    transform: Affine,
    font_size: f64,
    anchor: String,
    /// `none` の場合は `None`。
    fill: Option<String>,
    stroke: Option<String>,
    fill_opacity: f64,
    stroke_opacity: f64,
    stroke_width: f64,
    fill_rule: String,
    /// 要素とその祖先すべての `opacity` の積。
    opacity: f64,
}

impl Default for Context {
    fn default() -> Self {
        Context {
            transform: Affine::IDENTITY,
            font_size: 16.0,
            anchor: "start".into(),
            fill: Some("black".into()),
            stroke: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            fill_rule: "nonzero".into(),
            opacity: 1.0,
        }
    }
}

impl Context {
    /// すべてのプロパティと値が使用可能であることは検査済み。
    fn enter(&self, el: &Element) -> Result<Context, String> {
        let number = |name: &str, inherited: f64| el.prop(name).map_or(Ok(inherited), syntax::number);
        let bad = |name: &str| format!("bad {name} in {}", el.describe());
        let mut next = self.clone();
        if let Some(t) = el.attr("transform") {
            next.transform = self.transform.then(Affine::parse(t)?);
        }
        if let Some(size) = el.prop("font-size") {
            next.font_size = syntax::font_length(size, self.font_size)?;
        }
        if let Some(anchor) = el.prop("text-anchor") {
            next.anchor = anchor.to_string();
        }
        if let Some(rule) = el.prop("fill-rule") {
            next.fill_rule = rule.to_string();
        }
        let paint = |name: &str, inherited: &Option<String>| match el.prop(name) {
            None => inherited.clone(),
            Some("none") => None,
            Some(v) => Some(v.to_string()),
        };
        next.fill = paint("fill", &self.fill);
        next.stroke = paint("stroke", &self.stroke);
        next.fill_opacity = number("fill-opacity", self.fill_opacity).map_err(|_| bad("fill-opacity"))?;
        next.stroke_opacity =
            number("stroke-opacity", self.stroke_opacity).map_err(|_| bad("stroke-opacity"))?;
        next.opacity = self.opacity * number("opacity", 1.0).map_err(|_| bad("opacity"))?;
        if let Some(w) = el.prop("stroke-width") {
            next.stroke_width = syntax::plain(w)?;
        }
        Ok(next)
    }

    /// 役割が指定された記号の描画色は、背景色とはっきり区別できなければならない。
    /// `grounds` は背景になり得るすべての色。
    fn show(
        &self,
        el: &Element,
        paint: Option<&str>,
        alpha: f64,
        min: f64,
        grounds: &[Color],
    ) -> Result<(), String> {
        let color =
            paint.and_then(rgb).ok_or_else(|| format!("marked element is not painted: {}", el.describe()))?;
        let contrast = grounds
            .iter()
            .map(|g| color.iter().zip(g).map(|(a, b)| (*a as f64 - b).abs()).sum::<f64>())
            .fold(f64::INFINITY, f64::min);
        if contrast * alpha * self.opacity < min {
            return Err(format!("marked element is too faint against its background: {}", el.describe()));
        }
        Ok(())
    }

    fn show_stroke(&self, el: &Element, grounds: &[Color]) -> Result<(), String> {
        if self.stroke_width <= 0.0 {
            return Err(format!("marked line has no stroke width: {}", el.describe()));
        }
        self.show(el, self.stroke.as_deref(), self.stroke_opacity, MIN_CONTRAST, grounds)
    }

    /// `paint` の色（指定がなければ白）を、不透明度 `alpha * self.opacity` で `under` に重ねた色。
    fn over(&self, paint: Option<&str>, alpha: f64, under: Color) -> Color {
        let c = paint.and_then(rgb).unwrap_or([255; 3]);
        let a = alpha * self.opacity;
        [0, 1, 2].map(|i| a * c[i] as f64 + (1.0 - a) * under[i])
    }
}

#[cfg(test)]
mod tests {
    use super::rgb;

    #[test]
    fn colours_of_the_dialect() {
        assert_eq!(rgb("#1a2B3c"), Some([0x1a, 0x2b, 0x3c]));
        assert_eq!(rgb(" #fff "), Some([255; 3]));
        assert_eq!(rgb("#08f"), Some([0, 0x88, 0xff]));
        assert_eq!(rgb("rgb(1, 2, 3)"), Some([1, 2, 3]));
        assert_eq!(rgb("WHITE"), Some([255; 3]));
        assert_eq!(rgb("black"), Some([0; 3]));
    }

    /// 不正な色指定はパニックせずにエラーにする。16進数字に混じる符号、
    /// `#` の後のマルチバイト文字、桁数の誤りが該当する。
    #[test]
    fn malformed_colours_are_refused() {
        for bad in [
            "#+12345", "#12+456", "#+ab", "#ééé", "#aé", "#12345", "#1234567", "#", "#ggg", "red", "rgb(1,2)",
        ] {
            assert_eq!(rgb(bad), None, "{bad:?}");
        }
    }
}
