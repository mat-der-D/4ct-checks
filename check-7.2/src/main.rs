//! 計算機検査7.2（第7章の7.10節、付録Aの整数による手順）。
//!
//! 計算機検査7.1に合格したリスト `U` の各レコードについて、第4段階で記録した
//! 環の頂点番号と各辺の端点の番号を読み込み、付録Aの整数による手順で
//! 可約性検査（定義7.31）を行う。拡張できない型から最初の候補表を作り、
//! 空になるか変化しなくなるまで更新する。2822件すべてで候補表が空になれば合格。
//! 各段階の候補の番号の集合が、定義7.31の候補表の行の型番号の集合に一致することは系A.18による。
//!
//! `RECORDS` に `integer.jsonl` と `configuration-1-integer.jsonl` を出力し、集計値を表示する。
//! 前者は配置ごとに判定結果と各段階の候補表の行数を1行に記録し、最後に集計行を置く。
//! 後者は配置1について同じ内容に加え、各候補表と、各更新で確認欄に入った○を記録する。
//!
//! 使い方: `check-7-2 STAGE4.jsonl RECORDS [--threads N] [--sample]`
//! `--sample` を指定すると配置1だけを検査する。

#[cfg(not(target_pointer_width = "64"))]
compile_error!("this program requires a 64-bit target");

mod body;
mod codes;
mod matchings;
mod output;
mod vertex_search;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use output::*;
use rayon::prelude::*;

/// `integer.jsonl` の1行分。1件のレコードに対する [`check_record`] の結果に
/// レコードの位置と識別番号を添える。
fn check(input: &body::NumberedGraph, trace: bool) -> Output {
    let (number, id) = input.identity();
    Output {
        record: number,
        id: id.to_owned(),
        result: match check_record(input, trace) {
            Ok(passed) => CheckResult::Passed(Box::new(passed)),
            Err(error) => CheckResult::Rejected { error },
        },
    }
}

/// 1件のレコードに対する定義7.31に沿った手順。
///
/// 1. 環サイズが実装の上限 `codes::MAX_RING`（16）を超える場合はエラーとする。
/// 2. 定義7.31(1)。辺の色の和が0になる正規化した文字列の型番号の場所を1にする（命題A.13）。
///    次に、`S_K` に拡張できる型に対応する場所を0にして、最初の候補表 `T_0` に対応する
///    候補の番号の集合 `I_0` を得る（命題A.14、定義A.11）。
/// 3. 定義7.31(2)。候補表が空になるか変化しなくなるまで定義A.11と命題A.12に従って更新する
///    （[`iterate`]）。
fn check_record(input: &body::NumberedGraph, trace: bool) -> Result<Passed, String> {
    let (ring, edges, vertex_count) = (&input.ring, &input.edges, input.vertex_count);
    let length = ring.len();
    if length > codes::MAX_RING {
        return Err("this program supports at most 16 ring vertices".into());
    }
    let (mut table, proper) = codes::proper_table(length);
    let mut observer = Trace::new(trace);
    let mut extended = Vec::new();
    let mut extending = 0;
    vertex_search::extending(vertex_count, edges, ring, |raw| {
        let code = codes::encode(raw);
        if table[code] != 0 {
            table[code] = 0;
            extending += 1;
            if observer.enabled {
                extended.push(codes::decode(code, length));
            }
        }
    })?;
    extended.sort_unstable();
    let mut active = matchings::StillUsable::new(length);
    let Iteration { remaining, usable, verdict } = iterate(length, &mut table, &mut active, &mut observer);
    Ok(Passed {
        ring_size: length,
        normalized_types_total: table.len(),
        storage_slots: table.len(),
        proper_types: proper,
        extending,
        updates: remaining.len() - 1,
        remaining_balanced_signed_matchings: usable,
        // 最初の更新で調べるマッチングの数。`T_0` が空なら0。
        balanced_signed_matchings_total: if remaining[0] == 0 { 0 } else { active.total },
        remaining_colourings: remaining,
        verdict,
        structure: "passed".into(),
        edges: edges.len(),
        trace: observer.enabled.then(|| TraceOutput {
            final_table: Trace::candidate_rows(length, &table),
            extending: extended,
            iterations: observer.rounds,
        }),
    })
}

/// 各候補表 `T_0, T_1, ...` の行数、各更新で候補表に収まったマッチングの数、
/// 定義7.31の判定結果。合格は `DReducible`、不合格は `NotEstablished`。
struct Iteration {
    remaining: Vec<usize>,
    usable: Vec<usize>,
    verdict: Verdict,
}
/// 定義7.31(2)。空になるか変化しなくなるまで、定義A.11と命題A.12に従って候補表を更新する。
/// 空になれば合格、変化しなくなれば不合格。
fn iterate(
    ring: usize,
    table: &mut [u8],
    active: &mut matchings::StillUsable,
    observer: &mut Trace,
) -> Iteration {
    let mut remaining = vec![table.iter().filter(|v| **v & codes::IN_OLD_SET != 0).count()];
    let mut usable = Vec::new();
    loop {
        let old = *remaining.last().expect("remaining starts with T_0");
        if old == 0 {
            return Iteration { remaining, usable, verdict: Verdict::DReducible };
        }
        observer.before(ring, table);
        usable.push(active.round(ring, table, observer.witnesses()));
        observer.after(ring, table);
        let next = codes::retain(table);
        remaining.push(next);
        // 定義7.31(2)では集合を比べる。候補表の行は増えない（`I_{j+1} ⊂ I_j`、命題A.12の証明）。
        // したがって、行数が等しければ集合も等しい。
        if next == old {
            return Iteration { remaining, usable, verdict: Verdict::NotEstablished };
        }
    }
}

struct Trace {
    enabled: bool,
    old: Option<Vec<String>>,
    witnesses: Vec<Matching>,
    rounds: Vec<Round>,
}
impl Trace {
    fn new(enabled: bool) -> Self {
        Self { enabled, old: None, witnesses: Vec::new(), rounds: Vec::new() }
    }
    fn candidate_rows(ring: usize, table: &[u8]) -> Vec<String> {
        table
            .iter()
            .enumerate()
            .filter(|(_, v)| **v & codes::IN_OLD_SET != 0)
            .map(|(k, _)| codes::decode(k, ring))
            .collect()
    }
    fn before(&mut self, ring: usize, table: &[u8]) {
        if self.enabled {
            self.old = Some(Self::candidate_rows(ring, table));
            self.witnesses.clear();
        }
    }
    fn witnesses(&mut self) -> Option<&mut Vec<Matching>> {
        self.enabled.then_some(&mut self.witnesses)
    }
    fn after(&mut self, ring: usize, table: &[u8]) {
        if self.enabled {
            let marks: Vec<_> = table
                .iter()
                .enumerate()
                .filter(|(_, v)| **v != 0)
                .map(|(k, v)| Mark { code: k, string: codes::decode(k, ring), marks: v & codes::ALL_MARKS })
                .collect();
            self.rounds.push(Round {
                old_table: std::mem::take(&mut self.old),
                usable_matchings: std::mem::take(&mut self.witnesses),
                marks,
            });
        }
    }
}

struct Args {
    graphs: PathBuf,
    records: PathBuf,
    threads: usize,
    sample: bool,
}

fn args() -> Result<Args, String> {
    let usage = || "usage: check-7-2 STAGE4.jsonl RECORDS [--threads N] [--sample]".to_string();
    let (mut positional, mut threads, mut sample) = (Vec::new(), None, false);
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--threads" => {
                threads = Some(it.next().and_then(|n| n.parse().ok()).filter(|&n| n > 0).ok_or_else(usage)?)
            }
            "--sample" => sample = true,
            _ if !arg.starts_with('-') => positional.push(PathBuf::from(arg)),
            _ => return Err(usage()),
        }
    }
    let [graphs, records] = <[PathBuf; 2]>::try_from(positional).map_err(|_| usage())?;
    let threads = threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    Ok(Args { graphs, records, threads, sample })
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = args()?;
    let graphs = body::read_numbered(&args.graphs)?;
    if graphs.len() != 2822 {
        return Err("7.2 requires all 2822 stage-4 graphs".into());
    }
    let selected = &graphs[..if args.sample { 1 } else { graphs.len() }];
    let outputs = check_all(selected, args.threads, false, &args.records.join("integer.jsonl"))?;
    validate(&outputs, selected, "integer.jsonl")?;
    let trace = check_all(&graphs[..1], 1, true, &args.records.join("configuration-1-integer.jsonl"))?;
    validate(&trace, &graphs[..1], "configuration-1-integer.jsonl")?;
    if !passed(&trace[0]).and_then(|p| p.trace.as_ref()).is_some_and(|t| t.final_table.is_empty()) {
        return Err("Configuration 1 trace has a nonempty final table".into());
    }
    let rows: Vec<&Passed> = outputs.iter().filter_map(passed).collect();
    let largest = rows.iter().map(|row| row.remaining_colourings[0]).max().unwrap_or(0);
    let attempts: u64 = rows
        .iter()
        .map(|row| {
            let usable = &row.remaining_balanced_signed_matchings;
            row.balanced_signed_matchings_total as u64
                + usable[..usable.len().saturating_sub(1)].iter().map(|&n| n as u64).sum::<u64>()
        })
        .sum();
    println!("PASS {} numbered graphs, all reached empty tables", rows.len());
    println!("Candidate stages: {}", rows.iter().map(|row| row.updates + 1).sum::<usize>());
    println!("Largest initial table: {largest}. Matching membership tests: {attempts}.");
    Ok(())
}

/// 全レコードが入力順に並び、すべて合格し、段階ごとの件数が整合することを確認する。
/// 候補表の行数は毎回減って0になり、最初の行数は拡張できない適正な彩色の型の数に一致する。
/// 最初の候補表以降は1段階につき1回の更新がある。
fn validate(outputs: &[Output], graphs: &[body::NumberedGraph], name: &str) -> Result<(), String> {
    if outputs.len() != graphs.len() {
        return Err(format!("incomplete {name}"));
    }
    for (output, graph) in outputs.iter().zip(graphs) {
        if (output.record, output.id.as_str()) != graph.identity() {
            return Err(format!("wrong record order in {name}"));
        }
        let failed = || format!("failed record {} in {name}", output.record);
        let CheckResult::Passed(row) = &output.result else { return Err(failed()) };
        let lengths = &row.remaining_colourings;
        if row.verdict != Verdict::DReducible || lengths.last() != Some(&0) {
            return Err(failed());
        }
        if row.proper_types - row.extending != lengths[0] {
            return Err(format!("wrong T_0 size: record {} in {name}", output.record));
        }
        if lengths.len() - 1 != row.updates || row.updates != row.remaining_balanced_signed_matchings.len() {
            return Err(format!("wrong stage count: record {} in {name}", output.record));
        }
        if !lengths.windows(2).all(|w| w[0] > w[1]) {
            return Err(format!("non-decreasing table: record {} in {name}", output.record));
        }
    }
    Ok(())
}

/// レコードを並列に検査し、入力順に1件ずつ JSON の行を出力してから集計行を出力する。
/// 最初の不合格が出たら、新たなレコードの検査を始めない。
fn check_all(
    graphs: &[body::NumberedGraph],
    threads: usize,
    trace: bool,
    path: &Path,
) -> Result<Vec<Output>, String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = std::io::BufWriter::new(file);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let (mut outputs, mut reducible, mut errors) = (Vec::new(), 0, 0);
    // ワーカーは検査を終えたレコードを送り、このスレッドが入力順に並べ直す。
    // 前のレコードの検査が遅くてもワーカーが止まらないよう、受信を続ける。
    let (sender, receiver) = std::sync::mpsc::sync_channel(threads.saturating_mul(2));
    std::thread::scope(|scope| -> Result<(), String> {
        let stop = &stop;
        scope.spawn(move || {
            pool.install(|| {
                graphs.par_iter().for_each_with(sender, |tx, graph| {
                    use std::sync::atomic::Ordering::Relaxed;
                    if stop.load(Relaxed) {
                        return;
                    }
                    let output = check(graph, trace);
                    if !matches!(&output.result, CheckResult::Passed(p) if p.verdict == Verdict::DReducible) {
                        stop.store(true, Relaxed);
                    }
                    let _ = tx.send(output);
                })
            })
        });
        let mut pending = std::collections::BTreeMap::new();
        let mut next = 1;
        let mut emit_record = |output: Output| -> Result<(), String> {
            errors += usize::from(matches!(output.result, CheckResult::Rejected { .. }));
            reducible += usize::from(
                matches!(&output.result, CheckResult::Passed(p) if p.verdict == Verdict::DReducible),
            );
            emit(&mut out, &output)?;
            outputs.push(output);
            Ok(())
        };
        for output in receiver {
            pending.insert(output.record, output);
            while let Some(output) = pending.remove(&next) {
                emit_record(output)?;
                next += 1;
            }
        }
        for output in pending.into_values() {
            emit_record(output)?;
        }
        Ok(())
    })?;
    let summary = Summary { records_read: graphs.len(), d_reducible: reducible, rejected: errors, threads };
    emit(&mut out, &SummaryLine { summary })?;
    out.flush().map_err(|e| e.to_string())?;
    Ok(outputs)
}

fn passed(output: &Output) -> Option<&Passed> {
    match &output.result {
        CheckResult::Passed(passed) => Some(passed),
        CheckResult::Rejected { .. } => None,
    }
}

fn emit(out: &mut impl Write, value: &impl serde::Serialize) -> Result<(), String> {
    serde_json::to_writer(&mut *out, value).map_err(|e| e.to_string())?;
    writeln!(out).map_err(|e| e.to_string())
}
