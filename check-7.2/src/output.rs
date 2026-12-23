//! JSON Lines の出力型。各フィールドの意味は `README.md` を参照。
use serde::Serialize;

/// 定義7.31の2つの判定結果。合格（`D-reducible`）と不合格（`not established`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Verdict {
    #[serde(rename = "D-reducible")]
    DReducible,
    #[serde(rename = "not established")]
    NotEstablished,
}
#[derive(Serialize)]
pub struct Output {
    pub record: usize,
    pub id: String,
    #[serde(flatten)]
    pub result: CheckResult,
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum CheckResult {
    Passed(Box<Passed>),
    Rejected { error: String },
}
#[derive(Serialize)]
pub struct Passed {
    pub ring_size: usize,
    pub normalized_types_total: usize,
    pub storage_slots: usize,
    pub proper_types: usize,
    pub updates: usize,
    pub extending: usize,
    pub remaining_colourings: Vec<usize>,
    pub remaining_balanced_signed_matchings: Vec<usize>,
    pub balanced_signed_matchings_total: usize,
    pub verdict: Verdict,
    pub structure: String,
    pub edges: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceOutput>,
}
#[derive(Serialize)]
pub struct TraceOutput {
    pub extending: Vec<String>,
    pub iterations: Vec<Round>,
    pub final_table: Vec<String>,
}
#[derive(Serialize)]
pub struct Round {
    pub old_table: Option<Vec<String>>,
    pub usable_matchings: Vec<Matching>,
    pub marks: Vec<Mark>,
}
#[derive(Serialize)]
pub struct Mark {
    pub code: usize,
    pub string: String,
    pub marks: u8,
}
#[derive(Serialize)]
pub struct Matching {
    pub pairs: Vec<[usize; 3]>,
    pub associated: Vec<Associated>,
}
#[derive(Serialize)]
pub struct Associated {
    pub code: u64,
    pub value: i64,
    pub string: String,
    pub marks: u8,
}
#[derive(Serialize)]
pub struct SummaryLine {
    pub summary: Summary,
}
#[derive(Serialize)]
pub struct Summary {
    pub records_read: usize,
    pub d_reducible: usize,
    pub rejected: usize,
    pub threads: usize,
}
