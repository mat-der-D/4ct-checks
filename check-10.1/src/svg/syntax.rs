//! SVGファイルの構文解析。最小限のXMLツリー、数値、座標変換を扱う。

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use super::Point;

pub(super) const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// SVGと同じアフィン写像 `(x, y) -> (a x + c y + e, b x + d y + f)`。
#[derive(Debug, Clone, Copy)]
pub(super) struct Affine([f64; 6]);

impl Affine {
    pub(super) const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub(super) fn apply(&self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point { x: a * p.x + c * p.y + e, y: b * p.x + d * p.y + f }
    }

    /// `inner` を適用してから `self` を適用する合成。
    pub(super) fn then(&self, inner: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [p, q, r, s, t, u] = inner.0;
        Affine([
            a * p + c * q,
            b * p + d * q,
            a * r + c * s,
            b * r + d * s,
            a * t + c * u + e,
            b * t + d * u + f,
        ])
    }

    pub(super) fn inverse(&self) -> Result<Affine, String> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det.abs() < 1e-12 {
            return Err("singular transform".into());
        }
        let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
        Ok(Affine([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)]))
    }

    /// 写像による面積の倍率。
    pub(super) fn det(&self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs()
    }

    /// 写像による長さの倍率の最大値。
    pub(super) fn max_stretch(&self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        let (p, q) = ((a * a + b * b + c * c + d * d) / 2.0, a * d - b * c);
        (p + (p * p - q * q).max(0.0).sqrt()).sqrt()
    }

    /// 半径1の円を写したときの、中心から `x` 方向と `y` 方向への広がり。
    pub(super) fn reach(&self) -> Point {
        let [a, b, c, d, ..] = self.0;
        Point { x: a.hypot(c), y: b.hypot(d) }
    }

    pub(super) fn parse(text: &str) -> Result<Affine, String> {
        let mut result = Affine::IDENTITY;
        let mut rest = trim_wsp(text);
        while !rest.is_empty() {
            let (name, tail) = rest.split_once('(').ok_or_else(|| format!("bad transform {text:?}"))?;
            let (args, tail) = tail.split_once(')').ok_or_else(|| format!("bad transform {text:?}"))?;
            let v = numbers(args)?;
            let rad = |deg: f64| deg.to_radians();
            let step = match (trim_wsp(name), v.as_slice()) {
                ("matrix", &[a, b, c, d, e, f]) => Affine([a, b, c, d, e, f]),
                ("translate", &[x]) => Affine([1.0, 0.0, 0.0, 1.0, x, 0.0]),
                ("translate", &[x, y]) => Affine([1.0, 0.0, 0.0, 1.0, x, y]),
                ("scale", &[s]) => Affine([s, 0.0, 0.0, s, 0.0, 0.0]),
                ("scale", &[x, y]) => Affine([x, 0.0, 0.0, y, 0.0, 0.0]),
                ("rotate", &[r]) => Affine::rotation(rad(r)),
                ("rotate", &[r, x, y]) => Affine([1.0, 0.0, 0.0, 1.0, x, y])
                    .then(Affine::rotation(rad(r)))
                    .then(Affine([1.0, 0.0, 0.0, 1.0, -x, -y])),
                ("skewX", &[r]) => Affine([1.0, 0.0, rad(r).tan(), 1.0, 0.0, 0.0]),
                ("skewY", &[r]) => Affine([1.0, rad(r).tan(), 0.0, 1.0, 0.0, 0.0]),
                _ => return Err(format!("bad transform {text:?}")),
            };
            result = result.then(step);
            // 変換指定の間には空白かコンマ1つ、またはその両方が必要。
            // 最後の変換指定の後に区切りは置かない。
            rest = tail.trim_start_matches(is_wsp);
            let mut separated = rest.len() < tail.len();
            if let Some(after) = rest.strip_prefix(',') {
                rest = after.trim_start_matches(is_wsp);
                separated = true;
                if rest.is_empty() || rest.starts_with(',') {
                    return Err(format!("bad transform {text:?}"));
                }
            }
            if !rest.is_empty() && !separated {
                return Err(format!("bad transform {text:?}"));
            }
        }
        Ok(result)
    }

    fn rotation(r: f64) -> Affine {
        Affine([r.cos(), r.sin(), -r.sin(), r.cos(), 0.0, 0.0])
    }
}

/// ユーザー単位での座標や長さ。単位なしの数値か、`px` 付きの数値。
pub(super) fn plain(text: &str) -> Result<f64, String> {
    let text = text.trim();
    match numbers(text.strip_suffix("px").unwrap_or(text))?.as_slice() {
        [v] if v.is_finite() => Ok(*v),
        _ => Err(format!("bad length {text:?} (only plain numbers or px)")),
    }
}

/// レンダラーと同じ方法で `font-size` を求める。絶対単位にはCSSの換算値を使い、
/// `em` と `%` は継承したフォントサイズを基準に換算する。
pub(super) fn font_length(text: &str, inherited: f64) -> Result<f64, String> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value = match numbers(number)?.as_slice() {
        [v] if v.is_finite() && *v > 0.0 => *v,
        _ => return Err(format!("bad font size {text:?}")),
    };
    let scale = match unit {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "em" => inherited,
        "%" => inherited / 100.0,
        _ => return Err(format!("bad font size unit in {text:?}")),
    };
    Ok(value * scale)
}

/// SVGの `wsp` はスペース、タブ、復帰、改行。ほかのUnicode空白文字は含まない。
fn is_wsp(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn trim_wsp(text: &str) -> &str {
    text.trim_matches(is_wsp)
}

/// `viewBox` や変換の引数に使う数値のリスト。SVG 1.1では
/// `number (comma-wsp number)*` の前後に `wsp*` を許す。
/// 数値の間には `comma-wsp`（空白かコンマ1つ、またはその両方）が必要なので、
/// `380+403` は2つの数値として扱えず、エラーになる。すべての数値は有限でなければならない。
/// 文法に合わない入力は読み飛ばさず、エラーにする。
pub(super) fn numbers(text: &str) -> Result<Vec<f64>, String> {
    let bad = || format!("bad number list {text:?}");
    let mut scan = Scanner::new(text);
    let mut out = Vec::new();
    scan.wsp();
    while !scan.done() {
        out.push(scan.bare_number().ok_or_else(bad)?);
        let (separated, comma) = scan.comma_wsp();
        if scan.done() && comma || !scan.done() && !separated {
            return Err(bad());
        }
    }
    Ok(out)
}

/// 多角形の `points`（SVG 1.1の `list-of-points`）。座標の組を `comma-wsp` で区切る。
/// 組の中では `coordinate comma-wsp? coordinate` のとおり、2つ目の数値の符号や
/// 小数点で1つ目の数値が終わる場合に区切りを省ける。`308.39-90.31` は 308.39 と
/// -90.31 の組。すべての数値は有限でなければならない。
pub(super) fn points(text: &str) -> Result<Vec<f64>, String> {
    let bad = || format!("bad points {text:?}");
    let mut scan = Scanner::new(text);
    let mut out = Vec::new();
    scan.wsp();
    while !scan.done() {
        out.push(scan.bare_number().ok_or_else(bad)?);
        scan.comma_wsp();
        out.push(scan.bare_number().ok_or_else(bad)?);
        let (separated, comma) = scan.comma_wsp();
        if scan.done() && comma || !scan.done() && !separated {
            return Err(bad());
        }
    }
    Ok(out)
}

/// SVGの構文に従う有限の数値1つ。前後の空白は許す。
pub(super) fn number(text: &str) -> Result<f64, String> {
    match numbers(text)?.as_slice() {
        &[v] => Ok(v),
        _ => Err(format!("bad number {text:?}")),
    }
}

/// 数値とパスコマンドを読み取る。SVGの `comma-wsp` に従い、コンマは2つの数値の
/// 間に1つだけ置ける。それ以外の場所にコンマがあると `number` は失敗する。
/// パスデータと同様、`1-2` のように2つの数値を区切りなしで書ける。
/// `1e999` のように有限でない数値も `number` はエラーにする。
pub(super) struct Scanner<'a> {
    s: &'a [u8],
    i: usize,
    /// 直前に読み取った項目が数値かを示す。数値の後ならコンマを1つ置ける。
    after_number: bool,
}

impl<'a> Scanner<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Scanner { s: text.as_bytes(), i: 0, after_number: false }
    }
    pub(super) fn done(&self) -> bool {
        self.i >= self.s.len()
    }
    pub(super) fn skip_space(&mut self) {
        self.wsp();
    }
    /// SVGの `wsp` を読み飛ばし、1文字でも読み飛ばしたかを返す。
    fn wsp(&mut self) -> bool {
        let from = self.i;
        while self.s.get(self.i).is_some_and(|&b| is_wsp(b as char)) {
            self.i += 1;
        }
        self.i > from
    }
    /// `comma-wsp` があれば読み飛ばす。読み飛ばしたか、その中にコンマがあったかを返す。
    fn comma_wsp(&mut self) -> (bool, bool) {
        let space = self.wsp();
        let comma = self.s.get(self.i) == Some(&b',');
        if comma {
            self.i += 1;
            self.wsp();
        }
        (space || comma, comma)
    }
    pub(super) fn command(&mut self) -> Option<char> {
        let b = *self.s.get(self.i)?;
        (b.is_ascii_alphabetic() && b != b'e' && b != b'E').then(|| {
            self.i += 1;
            self.after_number = false;
            b as char
        })
    }
    pub(super) fn number(&mut self) -> Option<f64> {
        let before = self.i;
        self.skip_space();
        if self.after_number && self.s.get(self.i) == Some(&b',') {
            self.i += 1;
            self.skip_space();
        }
        let value = self.bare_number();
        match value {
            Some(_) => self.after_number = true,
            None => self.i = before,
        }
        value
    }
    /// 現在位置から始まる数値が有限なら返す。空白やコンマは読み飛ばさない。
    fn bare_number(&mut self) -> Option<f64> {
        let start = self.i;
        let digits = |sc: &mut Self| {
            let from = sc.i;
            while sc.s.get(sc.i).is_some_and(u8::is_ascii_digit) {
                sc.i += 1;
            }
            sc.i > from
        };
        if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
            self.i += 1;
        }
        let mut any = digits(self);
        if self.s.get(self.i) == Some(&b'.') {
            self.i += 1;
            any |= digits(self);
        }
        if any && matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            let mark = self.i;
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !digits(self) {
                self.i = mark;
            }
        }
        let value = any
            .then(|| std::str::from_utf8(&self.s[start..self.i]).ok()?.parse::<f64>().ok())
            .flatten()
            .filter(|v| v.is_finite());
        if value.is_none() {
            self.i = start;
        }
        value
    }
}

/// 最小限の情報を持つXMLの要素ツリー。
#[derive(Debug, Default)]
pub(super) struct Element {
    /// ローカル名。`svg` は、記述に使われた接頭辞にかかわらず、
    /// 要素がSVGの名前空間に属するかを示す。
    pub(super) name: String,
    pub(super) svg: bool,
    pub(super) attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

#[derive(Debug)]
pub(super) enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    pub(super) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// プレゼンテーションプロパティ。`style` に指定があればその値、なければ属性値を返す。
    pub(super) fn prop(&self, name: &str) -> Option<&str> {
        let styled = self.attr("style").and_then(|style| {
            style
                .split(';')
                .filter_map(|item| item.split_once(':'))
                .find(|(k, _)| k.trim() == name)
                .map(|(_, v)| v.trim())
        });
        styled.or_else(|| self.attr(name).map(str::trim))
    }

    pub(super) fn number(&self, name: &str) -> Result<f64, String> {
        let value = self.attr(name).ok_or_else(|| format!("missing {name} on {}", self.describe()))?;
        plain(value).map_err(|e| format!("{e} in {name} on {}", self.describe()))
    }

    pub(super) fn number_attr(&self, name: &str) -> Result<u32, String> {
        let value = self.attr(name).ok_or_else(|| format!("missing {name} on {}", self.describe()))?;
        value.parse().map_err(|_| format!("bad {name}={value:?} on {}", self.describe()))
    }

    pub(super) fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|c| match c {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// 深さを問わず、この要素のすべての子孫要素を列挙する。
    pub(super) fn descendants(&self) -> Box<dyn Iterator<Item = &Element> + '_> {
        Box::new(self.elements().flat_map(|e| std::iter::once(e).chain(e.descendants())))
    }

    pub(super) fn text_content(&self) -> String {
        self.children
            .iter()
            .map(|c| match c {
                Node::Text(t) => t.clone(),
                Node::Element(e) => e.text_content(),
            })
            .collect()
    }

    /// `sodipodi:namedview` など、別の名前空間の要素は描画の対象外。
    pub(super) fn is_foreign(&self) -> bool {
        !self.svg
    }

    pub(super) fn describe(&self) -> String {
        let attrs: String = self.attrs.iter().map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
        format!("<{}{attrs}>", self.name)
    }
}

pub(super) fn parse(source: &str) -> Result<Element, String> {
    let mut reader = Reader::from_str(source);
    let mut stack = vec![Element::default()];
    let error = |e: &dyn std::fmt::Display| format!("XML error: {e}");
    // スコープ内の名前空間宣言を（接頭辞、URI）の組で保持する。
    // 最も内側の宣言が末尾にあり、既定の名前空間の接頭辞は `""` とする。
    let mut scopes: Vec<Vec<(String, String)>> = Vec::new();
    let open = |start: &quick_xml::events::BytesStart, scopes: &mut Vec<Vec<(String, String)>>| {
        let mut attrs = Vec::new();
        let mut declared = Vec::new();
        for a in start.attributes() {
            let a = a.map_err(|e| error(&e))?;
            let key = String::from_utf8_lossy(a.key.as_ref()).into_owned();
            let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(|e| error(&e))?.into_owned();
            if key == "xmlns" {
                declared.push((String::new(), value.clone()));
            } else if let Some(prefix) = key.strip_prefix("xmlns:") {
                declared.push((prefix.to_string(), value.clone()));
            }
            attrs.push((key, value));
        }
        scopes.push(declared);
        let qname = String::from_utf8_lossy(start.name().as_ref()).into_owned();
        let (prefix, local) = qname.split_once(':').unwrap_or(("", &qname));
        let uri = scopes.iter().rev().flatten().find(|(p, _)| p == prefix).map(|(_, u)| u.as_str());
        Ok::<_, String>(Element {
            name: local.to_string(),
            svg: uri == Some(SVG_NS),
            attrs,
            children: Vec::new(),
        })
    };
    fn top(stack: &mut [Element]) -> &mut Vec<Node> {
        &mut stack.last_mut().expect("document node").children
    }
    loop {
        match reader.read_event().map_err(|e| error(&e))? {
            Event::Start(start) => stack.push(open(&start, &mut scopes)?),
            Event::Empty(start) => {
                let el = open(&start, &mut scopes)?;
                scopes.pop();
                top(&mut stack).push(Node::Element(el));
            }
            Event::End(_) => {
                scopes.pop();
                let el = stack.pop().filter(|_| !stack.is_empty()).ok_or("unbalanced XML")?;
                top(&mut stack).push(Node::Element(el));
            }
            Event::Text(t) => {
                top(&mut stack).push(Node::Text(t.decode().map_err(|e| error(&e))?.into_owned()))
            }
            Event::CData(t) => {
                top(&mut stack).push(Node::Text(t.decode().map_err(|e| error(&e))?.into_owned()))
            }
            Event::GeneralRef(r) => {
                let text = match r.resolve_char_ref().map_err(|e| error(&e))? {
                    Some(c) => c.to_string(),
                    None => {
                        let name = r.decode().map_err(|e| error(&e))?;
                        resolve_predefined_entity(&name)
                            .ok_or_else(|| format!("unknown entity &{name};"))?
                            .to_string()
                    }
                };
                top(&mut stack).push(Node::Text(text));
            }
            Event::Decl(_) | Event::Comment(_) => {}
            Event::PI(_) | Event::DocType(_) => {
                return Err("unsupported XML processing instruction or DOCTYPE".into());
            }
            Event::Eof => break,
        }
    }
    let document = stack.pop().filter(|_| stack.is_empty()).ok_or("unclosed XML element")?;
    let mut roots = document.children.into_iter().filter_map(|n| match n {
        Node::Element(e) => Some(e),
        Node::Text(_) => None,
    });
    match (roots.next(), roots.next()) {
        (Some(root), None) => Ok(root),
        _ => Err("expected one root element".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Affine, Scanner, number, numbers, points};

    #[test]
    fn number_lists_accept_svg_separators() {
        assert_eq!(numbers("1,2 3 , 4\t5").unwrap(), vec![1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(numbers(" -1.5e1 ,+2 ").unwrap(), vec![-15.0, 2.0]);
        assert!(numbers("").unwrap().is_empty());
    }

    #[test]
    fn number_lists_reject_stray_commas() {
        for bad in ["1,,2", ",1 2", "1 2,", "1 , , 2", ",", "1 2 ,"] {
            assert!(numbers(bad).is_err(), "{bad:?}");
        }
    }

    /// `viewBox` と変換の引数では数値間の区切りが必要。`viewBox="0 0 380+403"` はエラー。
    #[test]
    fn number_lists_require_separators() {
        for bad in ["0 0 380+403", "0-0", "1-2.5e1.5", "1.5.5", "1e1e1", "3px", "1 2x", "1\u{a0}2"] {
            assert!(numbers(bad).is_err(), "{bad:?}");
        }
    }

    /// 多角形の座標はSVG 1.1の `list-of-points` に従う。矢じりの座標 `308.39-90.31 ...`
    /// のように、組の中では2つ目の数値の符号の前の区切りを省ける。組どうしは区切りが必要。
    #[test]
    fn polygon_points_follow_the_grammar() {
        let arrow = points("308.39-90.31 296.39-83.81 296.39-96.81").unwrap();
        assert_eq!(arrow, vec![308.39, -90.31, 296.39, -83.81, 296.39, -96.81]);
        assert_eq!(points(" 1,2 3 4 , 5+6\n").unwrap(), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(points("1.5.5").unwrap(), vec![1.5, 0.5]);
        assert!(points("").unwrap().is_empty());
        for bad in
            ["1 2-3 4", "1,2,", ",1 2", "1,,2", "1 2,,3 4", "1", "1 2 3", "1 2x", "1e999 2", "1\u{a0}2"]
        {
            assert!(points(bad).is_err(), "{bad:?}");
        }
    }

    /// `viewBox` の寸法に指定した `1e999` など、有限でない数値。
    #[test]
    fn numbers_must_be_finite() {
        for bad in ["0 0 1e999 1e999", "1e999", "-1e999", "inf", "NaN", "infinity"] {
            assert!(numbers(bad).is_err(), "{bad:?}");
        }
        assert!(number("1e999").is_err());
        assert!(Scanner::new("1e999").number().is_none());
        assert!(Affine::parse("translate(1e999)").is_err());
    }

    #[test]
    fn path_data_keeps_implicit_separation() {
        let mut scan = Scanner::new("1-2.5e1.5");
        let read: Vec<f64> = std::iter::from_fn(|| scan.number()).collect();
        assert_eq!(read, vec![1.0, -25.0, 0.5]);
        assert!(scan.done());
    }

    #[test]
    fn transforms_reject_stray_commas() {
        assert!(Affine::parse("translate(1,2) scale(2)").is_ok());
        assert!(Affine::parse("translate(1,2), scale(2)").is_ok());
        assert!(Affine::parse("translate(1,2),scale(2)").is_ok());
        for bad in ["translate(1,,2)", "translate(,1)", "translate(1,2),,scale(2)", "translate(1,2),"] {
            assert!(Affine::parse(bad).is_err(), "{bad:?}");
        }
    }

    /// `translate(0-0)` は数値間、`translate(0)scale(1)` は変換指定間の区切りがなく、
    /// どちらもエラー。
    #[test]
    fn transforms_require_separators() {
        for bad in ["translate(0-0)", "translate(0)scale(1)", "rotate(30 1-2)", "matrix(1 0 0 1 0 0)scale(2)"]
        {
            assert!(Affine::parse(bad).is_err(), "{bad:?}");
        }
        assert!(Affine::parse("translate(0 -0)").is_ok());
        // 空白の区切りに使えるのはSVGの `wsp` だけ。ノーブレークスペース `U+00A0` は使えない。
        assert!(Affine::parse("translate(0)\u{a0}scale(1)").is_err());
        assert!(Affine::parse("translate(0)\tscale(1)").is_ok());
    }
}
