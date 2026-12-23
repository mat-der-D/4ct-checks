//! オブジェクトのキーの順序を保つ小さなJSON型と、`l42_rules.json` の整形処理。
//! 配列やスカラー値は、整形用の空白なしで120文字以内なら1行に収める。オブジェクトと
//! それより長い配列は1行に1要素ずつ書く。出力のバイト列は `derived.sha256` の
//! ハッシュで固定されている。
//!
//! `serde_json` の `preserve_order` feature は、1つのクレートで有効にすると
//! feature unification によってワークスペース全体で有効になる。他の箇所の `serde_json::Value` でも
//! キーの順序が変わり、正規化後のハッシュ、計算機検査10.1の `--dump`、
//! 計算機検査11.1の区間付き規則の表、合格記録に影響するため、ここで実装する。

pub enum J {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(&'static str, J)>),
}

fn string(s: &str) -> String {
    serde_json::to_string(s).expect("a string serializes")
}

impl J {
    /// 整形用の空白を入れずに出力する。
    pub fn compact(&self) -> String {
        match self {
            J::Null => "null".into(),
            J::Bool(b) => b.to_string(),
            J::Int(n) => n.to_string(),
            J::Str(s) => string(s),
            J::Arr(items) => format!("[{}]", items.iter().map(J::compact).collect::<Vec<_>>().join(",")),
            J::Obj(fields) => format!(
                "{{{}}}",
                fields
                    .iter()
                    .map(|(k, v)| format!("{}:{}", string(k), v.compact()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }

    fn render(&self, depth: usize) -> String {
        let (pad, inside) = ("  ".repeat(depth), "  ".repeat(depth + 1));
        match self {
            J::Obj(fields) if fields.is_empty() => "{}".into(),
            J::Obj(fields) => {
                let rows: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{inside}{}: {}", string(k), v.render(depth + 1)))
                    .collect();
                format!("{{\n{}\n{pad}}}", rows.join(",\n"))
            }
            _ => {
                let compact = self.compact();
                match self {
                    J::Arr(items) if compact.chars().count() > 120 => {
                        let rows: Vec<String> =
                            items.iter().map(|v| format!("{inside}{}", v.render(depth + 1))).collect();
                        format!("[\n{}\n{pad}]", rows.join(",\n"))
                    }
                    _ => compact,
                }
            }
        }
    }

    /// `l42_rules.json` の形式で出力し、末尾に改行を付ける。
    pub fn text(&self) -> String {
        self.render(0) + "\n"
    }
}
