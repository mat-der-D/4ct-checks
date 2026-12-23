//! 図に使えるSVGのサブセット。レンダラーの描画結果が検査で読み取る情報だけで
//! 決まるよう、この範囲を外れるSVGは受け付けない。CSSによる座標変換、破線、
//! クリッピング、フィルター、非表示要素、テキストの一部分へのスタイル指定、
//! グリフごとの位置指定は使用不可。
//!
//! - 要素はルートの `svg`、`title`、`desc`、`metadata`、空の `defs`、`g`、
//!   `path`、`line`、`polygon`、`rect`、`circle`、`text`。`text` 内には、`id` と
//!   別の名前空間の属性のほかに属性を持たない `tspan` を1つまで置ける。Inkscapeの `sodipodi:namedview` など、
//!   別の名前空間の要素は、SVG要素を含まなければ使用できる。
//! - 属性は要素ごとの形状・位置を指定する属性、`transform`、`id`、`data-role`、
//!   `data-rule`、`data-pos`、名前空間宣言、別の名前空間の属性
//!   （`inkscape:label`、`sodipodi:role`）、および下記のプロパティ。
//! - 使用できるプロパティと値は `PROPERTIES` に示す。属性でも `style` でも指定できるが、
//!   `!important` は使用不可。

use super::syntax::{Element, font_length, number, plain};

/// 図で指定できるフォント。一覧にないフォントでは文字が描画されないことがある。
/// 追加するフォントですべてのラベルを描画できることを確認してから、一覧に加える。
const FONTS: &[&str] = &[
    "Noto Sans CJK JP",
    "Noto Serif CJK JP",
    "Noto Sans JP",
    "Noto Serif JP",
    "IPAexGothic",
    "IPAexMincho",
    "sans-serif",
    "serif",
];

/// 要素ごとに使用できる、形状や位置を指定する属性。
const GEOMETRY: &[(&str, &[&str])] = &[
    ("svg", &["viewBox", "width", "height", "version", "role"]),
    ("g", &[]),
    ("path", &["d"]),
    ("line", &["x1", "y1", "x2", "y2"]),
    ("polygon", &["points"]),
    ("rect", &["x", "y", "width", "height", "rx", "ry"]),
    ("circle", &["cx", "cy", "r"]),
    ("text", &["x", "y"]),
];

/// 描画の対象外として扱い、内容の検査を省く要素。
const INERT: &[&str] = &["title", "desc", "metadata"];

/// 使用できるプロパティと、それぞれの値の検査。
type ValueTest = fn(&str) -> bool;

const PROPERTIES: &[(&str, ValueTest)] = &[
    ("fill", color),
    ("stroke", color),
    ("fill-opacity", unit_number),
    ("stroke-opacity", unit_number),
    ("opacity", unit_number),
    ("stroke-width", plain_length),
    ("stroke-linecap", |v| matches!(v, "butt" | "round" | "square")),
    ("stroke-linejoin", |v| matches!(v, "miter" | "round" | "bevel")),
    ("stroke-miterlimit", |v| number(v).is_ok_and(|x| x >= 1.0)),
    ("stroke-dasharray", |v| v == "none"),
    ("fill-rule", |v| matches!(v, "nonzero" | "evenodd")),
    ("font-family", font_family),
    ("font-size", |v| font_length(v, 16.0).is_ok()),
    ("font-weight", |v| {
        matches!(v, "normal" | "bold")
            || v.parse::<u32>().is_ok_and(|w| (100..=900).contains(&w) && w % 100 == 0)
    }),
    ("font-style", |v| matches!(v, "normal" | "italic" | "oblique")),
    ("font-variant", |v| v == "normal"),
    ("font-stretch", |v| v == "normal"),
    ("text-anchor", |v| matches!(v, "start" | "middle" | "end")),
    // Inkscapeが出力する。1行のSVGテキストの描画には影響しない。
    ("text-align", |v| matches!(v, "start" | "center" | "end")),
    ("line-height", |v| v == "normal" || number(v).is_ok() || font_length(v, 16.0).is_ok()),
    ("letter-spacing", |v| matches!(v, "0" | "0px" | "normal")),
    ("word-spacing", |v| matches!(v, "0" | "0px" | "normal")),
    ("writing-mode", |v| matches!(v, "lr-tb" | "lr" | "horizontal-tb")),
    ("-inkscape-font-specification", |_| true),
];

fn color(v: &str) -> bool {
    super::rgb(v).is_some() || v == "none"
}

fn unit_number(v: &str) -> bool {
    number(v).is_ok_and(|x| (0.0..=1.0).contains(&x))
}

/// CSSの構文に従う `font-family` のリスト。フォントファミリー名をコンマ1つで区切る。
/// 名前は同じ種類の引用符（`"` または `'`）で囲むか、引用符なしで書く。
/// 名前の中に引用符は使えず、各名前は `FONTS` に含まれていなければならない。
/// 総称ファミリー（`serif`、`sans-serif`）は引用符なしで指定する。
/// 引用符で囲むと個別のフォント名になる。
fn font_family(v: &str) -> bool {
    let generic = |f: &str| matches!(f, "serif" | "sans-serif");
    let mut rest = v.trim();
    loop {
        let (family, tail) = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let Some((name, tail)) = rest[1..].split_once(q) else { return false };
                if name.contains(['"', '\'']) || generic(name) {
                    return false;
                }
                (name, tail.trim_start())
            }
            _ => {
                let (name, tail) = rest.split_at(rest.find(',').unwrap_or(rest.len()));
                if name.contains(['"', '\'']) {
                    return false;
                }
                (name.trim(), tail)
            }
        };
        if !FONTS.contains(&family) {
            return false;
        }
        if tail.is_empty() {
            return true;
        }
        let Some(after) = tail.strip_prefix(',') else { return false };
        rest = after.trim_start();
    }
}

fn plain_length(v: &str) -> bool {
    plain(v).is_ok_and(|x| x >= 0.0)
}

/// ツリー全体が図で使えるSVGの範囲内に収まるかを検査する。
pub(in crate::svg) fn check(root: &Element) -> Result<(), String> {
    element(root, true)
}

fn element(el: &Element, root: bool) -> Result<(), String> {
    let bad = |why: String| Err(format!("outside the figure dialect: {why}: {}", el.describe()));
    if el.is_foreign() {
        return match el.descendants().any(|d| !d.is_foreign()) {
            true => bad("SVG element inside a foreign element".into()),
            false => Ok(()),
        };
    }
    let name = el.name.as_str();
    if INERT.contains(&name) || (name == "defs" && el.elements().next().is_none()) {
        return Ok(());
    }
    if name == "svg" && !root {
        return bad("nested <svg>".into());
    }
    let Some((_, geometry)) = GEOMETRY.iter().find(|(n, _)| *n == name) else {
        return bad(format!("element <{name}>"));
    };
    let mut given: Vec<&str> = Vec::new();
    for (key, value) in &el.attrs {
        let key = key.as_str();
        if PROPERTIES.iter().any(|(k, _)| *k == key) {
            given.push(key);
        }
        let allowed = geometry.contains(&key)
            || key == "id"
            || key == "xmlns"
            || key.contains(':') && !key.starts_with("xlink:") && key != "xml:base"
            || (key == "transform" && !root)
            || (matches!(key, "data-role" | "data-rule" | "data-pos") && !root)
            || (key == "style" && !root)
            || (!root && property(key, value)?);
        if !allowed {
            return bad(format!("attribute {key}"));
        }
    }
    if let Some(style) = el.attr("style") {
        for item in style.split(';').filter(|s| !s.trim().is_empty()) {
            let (key, value) = item.split_once(':').ok_or_else(|| format!("bad style {style:?}"))?;
            if !property(key.trim(), value.trim())? {
                return bad(format!("style property {}", key.trim()));
            }
            if given.contains(&key.trim()) {
                return bad(format!("property {} given twice", key.trim()));
            }
            given.push(key.trim());
        }
    }
    if name == "text" {
        let spans: Vec<&Element> = el.elements().collect();
        let plain = |s: &Element| {
            s.name == "tspan"
                && !s.is_foreign()
                && s.elements().next().is_none()
                && s.attrs.iter().all(|(k, _)| k == "id" || k.contains(':') && !k.starts_with("xlink:"))
        };
        if spans.len() > 1 || !spans.iter().all(|s| plain(s)) {
            return bad("text may hold at most one <tspan>, with no attributes".into());
        }
        let content = el.text_content();
        if content.trim().is_empty()
            || content.trim() != content
            || content.contains("  ")
            || content.contains(['\t', '\n', '\r'])
        {
            return bad("text must be one line without leading, trailing or repeated spaces".into());
        }
        return Ok(());
    }
    el.elements().try_for_each(|child| element(child, false))
}

/// `key` が使用可能なプロパティで、値も許容範囲かを判定する。
/// 既知のプロパティに不正な値を指定するとエラー。
fn property(key: &str, value: &str) -> Result<bool, String> {
    let Some((_, ok)) = PROPERTIES.iter().find(|(k, _)| *k == key) else { return Ok(false) };
    let value = value.trim();
    if value.contains('!') || !ok(value) {
        return Err(format!("outside the figure dialect: {key}: {value:?}"));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::font_family;

    #[test]
    fn font_family_lists() {
        for good in
            ["Noto Serif CJK JP, serif", "'Noto Serif CJK JP', serif", "\"IPAexMincho\",serif", "serif"]
        {
            assert!(font_family(good), "{good:?}");
        }
        // 閉じていない引用符など、構文が不正なリストや一覧にない名前を含むリスト。
        for bad in [
            "'Noto Serif CJK JP, serif",
            "Noto Serif CJK JP', serif",
            "\"Noto Serif CJK JP', serif",
            "'Noto Serif CJK JP'', serif",
            "Noto Serif CJK JP,, serif",
            "Noto Serif CJK JP, serif,",
            ", serif",
            "'serif'",
            "Noto Serif CJK JP 'x', serif",
            "Comic Sans MS, serif",
            "",
        ] {
            assert!(!font_family(bad), "{bad:?}");
        }
    }
}
