//! 計算機検査11.2。ハブの次数ごとに Steinberger の資料と選択ファイルから木を作り、
//! 木のファイルで項目(1)〜(4)を確かめ、件数を記録する。
//!
//! 計算機検査7.1と計算機検査11.1の後、リポジトリのルートで実行する。
//!
//! `check-11-2 --ancillary DIR --records DIR [--degrees D ...] [--threads N]`
//!
//! 次数 `d` の木は `.local/tree-<d>.bin` に残す。
//! 書き込み前に木の保存先と必要なディスク容量を標準エラー出力に表示する。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use check_11_2::checker::{Checker, Counts};
use check_11_2::generate::Rebuild;
use check_11_2::inputs;
use serde::Deserialize;
use shared::evidence::{BODY, COLUMNS, COMPLETIONS, WORK, pins, verify};
use shared::{Result, require};

const BASE: &str = "check-11.2";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoicePin {
    certificate_sha256: String,
    choices_sha256: String,
}

struct Options {
    ancillary: PathBuf,
    records: PathBuf,
    degrees: Vec<i64>,
    threads: usize,
}

fn options() -> Result<Options> {
    let usage = "usage: check-11-2 --ancillary DIR --records DIR [--degrees D ...] [--threads N]";
    // `--threads` の指定がなければ、実行環境で利用できる並列度を使う。不明なら1。
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let (mut ancillary, mut records, mut degrees, mut threads) = (None, None, Vec::new(), threads);
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ancillary" => ancillary = args.next().map(PathBuf::from),
            "--records" => records = args.next().map(PathBuf::from),
            "--threads" => {
                threads = args.next().and_then(|n| n.parse().ok()).filter(|&n| n > 0).ok_or(usage)?
            }
            "--degrees" => {
                while let Some(d) = args.next_if(|a| !a.starts_with("--")) {
                    degrees.push(d.parse::<i64>().ok().filter(|d| (5..=11).contains(d)).ok_or(usage)?);
                }
            }
            _ => return Err(usage.into()),
        }
    }
    if degrees.is_empty() {
        degrees = (5..=11).collect();
    }
    let unique: std::collections::BTreeSet<_> = degrees.iter().collect();
    require(unique.len() == degrees.len(), || usage.into())?;
    let (Some(ancillary), Some(records)) = (ancillary, records) else { return Err(usage.into()) };
    Ok(Options { ancillary, records, degrees, threads })
}

/// 公開時の実行で書き出した、ハブの次数ごとの木のファイルのバイト数。
/// 木を書き始める前に表示する。
const TREE_BYTES: [(i64, u64); 7] = [
    (5, 7_362),
    (6, 1_330_075),
    (7, 162_130_194),
    (8, 282_878_503),
    (9, 165_910_665),
    (10, 72_744_088),
    (11, 8_549_300),
];

/// 本書と同様に `1234567` を `1,234,567` と表す。
fn grouped(n: u128) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

/// 書き込み前に木の保存先と必要なディスク容量を表示する。
fn announce(degrees: &[i64]) -> Result<()> {
    let work = std::fs::canonicalize(WORK).map_err(|e| format!("{WORK}: {e}"))?;
    let sizes: Vec<(i64, u64)> = TREE_BYTES.iter().copied().filter(|(d, _)| degrees.contains(d)).collect();
    let total: u64 = sizes.iter().map(|(_, b)| b).sum();
    let largest = sizes.iter().map(|(_, b)| *b).max().unwrap_or(0);
    let each: Vec<String> = sizes.iter().map(|(d, b)| format!("degree {d}: {}", megabytes(*b))).collect();
    eprintln!(
        "check 11.2 writes the base and detail trees to {}/tree-<degree>.bin:\n  \
         about {} in all ({}).\n  \
         While a tree is being written, its previous file (if any) is still there, so up to {} more\n  \
         is needed for a moment. The files are kept after the run and are replaced by the next run.",
        work.display(),
        megabytes(total),
        each.join(", "),
        megabytes(largest),
    );
    Ok(())
}

/// 1つの次数について本書の用語でまとめた集計値（表11.8と、その後の式(11.6)の上限）。
struct Census {
    base_vertices: u128,
    detail_vertices: u128,
    charge_leaves: u128,
    estimate_leaves: u128,
    configuration_leaves: u128,
    /// 式(11.6)の `r_d`。表11.7の合計欄にある、次数 `d` の区間付き規則の数。
    rules: u128,
    bound: u128,
}

/// 検査の集計値 `c` から、表11.8の数と、式(11.6)の和の次数 `d` の項 `2·S_d·r_d·11·2` を求める。
/// `S_d` は見積もりで調べる末端の数、`r_d` は `rules`。
fn census(c: &Counts, rules: u128) -> Census {
    let census = Census {
        base_vertices: u128::from(2 * c.outer_splits + 1),
        detail_vertices: u128::from(2 * c.own_splits + c.own_trees + c.singleton_estimates),
        charge_leaves: u128::from(c.charges),
        estimate_leaves: u128::from(c.estimates + c.singleton_estimates),
        configuration_leaves: u128::from(c.configs + c.own_configs),
        rules,
        bound: 0,
    };
    Census { bound: 2 * census.estimate_leaves * rules * 11 * 2, ..census }
}

/// 証明書と選択ファイルの固定値を読み、検査する次数ごとに、入力がその値と一致することを確かめる。
/// 選択ファイルの固定値と、Steinberger の資料の固定値を返す。
fn verify_pins(
    options: &Options,
    base: &Path,
) -> Result<(BTreeMap<String, ChoicePin>, BTreeMap<String, String>)> {
    // 次数のキーが重複しているか、未知のフィールドがあればエラー。
    let shared::json::UniqueMap(choices): shared::json::UniqueMap<String, ChoicePin> =
        shared::json::read(base.join("choices/pins.json"))?;
    let raw_pins: BTreeMap<String, String> = pins("converters/ancillary.sha256")?.into_iter().collect();
    for &d in &options.degrees {
        let name = format!("p{d}_2822");
        let pin = choices.get(&d.to_string()).ok_or_else(|| format!("no choice pin for degree {d}"))?;
        let raw = raw_pins.get(&name).ok_or_else(|| format!("no pin for {name}"))?;
        require(*raw == pin.certificate_sha256, || format!("inconsistent certificate pin for degree {d}"))?;
        verify(options.ancillary.join(&name), raw)?;
        verify(base.join(format!("choices/degree-{d}.jsonl.gz")), &pin.choices_sha256)?;
    }
    Ok((choices, raw_pins))
}

/// 次数 `d` の証明書と選択ファイルから木を作り、`file` に書き出す。
fn make_tree(checker: &Checker, options: &Options, base: &Path, d: i64, file: std::fs::File) -> Result<()> {
    let certificate = options.ancillary.join(format!("p{d}_2822"));
    let rows = inputs::certificate(&certificate, d)?;
    let choice_file = base.join(format!("choices/degree-{d}.jsonl.gz"));
    let rebuild = Rebuild::read(checker, &rows, inputs::Choices::open(&choice_file)?)?;
    drop(rows);
    rebuild.generate(file, options.threads)
}

/// 記録 `degree-<d>.log` の内容。
fn degree_log(
    d: i64,
    c: &Counts,
    census: &Census,
    tree_sha256: &str,
    bytes: u64,
    certificate_sha256: &str,
    choices_sha256: &str,
) -> String {
    format!(
        "PASS d={d} outer_splits={} configuration={} charge={} own_trees={} own_splits={} \
         own_configuration={} own_estimate={} singleton_estimates={} depth={} own_depth={}\n\
         Items (1)–(4) passed for d={d}.\n\
         Book's census (表11.8), d={d}: base-tree vertices {}, detail-tree vertices {}, \
         base-tree charge leaves {}, detail-tree estimate leaves {}\n\
         Of these, one-vertex detail trees (a lone estimate leaf), d={d}: {}\n\
         Configuration leaves of the base and detail trees, d={d}: {}\n\
         Book's bound 2·S_d·r_d·11·2 on interval endpoint comparisons, d={d}: S_d = {}, r_d = {}, bound {}\n\
         Certificate SHA-256: {}\n\
         Choice SHA-256: {}\n\
         Tree SHA-256: {tree_sha256} (.local/tree-{d}.bin, {bytes} bytes)\n",
        c.outer_splits,
        c.configs,
        c.charges,
        c.own_trees,
        c.own_splits,
        c.own_configs,
        c.estimates,
        c.singleton_estimates,
        c.depth,
        c.own_depth,
        grouped(census.base_vertices),
        grouped(census.detail_vertices),
        grouped(census.charge_leaves),
        grouped(census.estimate_leaves),
        grouped(u128::from(c.singleton_estimates)),
        grouped(census.configuration_leaves),
        grouped(census.estimate_leaves),
        census.rules,
        grouped(census.bound),
        certificate_sha256,
        choices_sha256,
    )
}

/// 検査したすべての次数について、集計値の合計を表示する。
fn print_totals(totals: &[Census]) {
    let sum = |f: fn(&Census) -> u128| grouped(totals.iter().map(f).sum());
    println!(
        "Book's census (表11.8), total of the checked degrees: base-tree vertices {}, detail-tree vertices {}, \
         base-tree charge leaves {}, detail-tree estimate leaves {}",
        sum(|c| c.base_vertices),
        sum(|c| c.detail_vertices),
        sum(|c| c.charge_leaves),
        sum(|c| c.estimate_leaves),
    );
    println!(
        "All vertices of the base and detail trees, checked degrees: {}",
        sum(|c| c.base_vertices + c.detail_vertices)
    );
    println!(
        "Configuration leaves of the base and detail trees, checked degrees: {}",
        sum(|c| c.configuration_leaves)
    );
    println!("Book's bound on interval endpoint comparisons, checked degrees: {}", sum(|c| c.bound));
}

fn run(options: &Options) -> Result<()> {
    let base = Path::new(BASE);
    let (choices, raw_pins) = verify_pins(options, base)?;
    let bodies = Arc::new(inputs::bodies(Path::new(BODY), Path::new(COMPLETIONS))?);
    let (widest, column_counts) = inputs::column_census(Path::new(COLUMNS))?;
    announce(&options.degrees)?;
    println!(
        "Interval rules in the table: at most {widest} (name, interval) pairs in one rule \
         (the book's bound uses 11)."
    );
    let mut totals: Vec<Census> = Vec::new();
    for &d in &options.degrees {
        let columns = inputs::columns(Path::new(COLUMNS), d)?;
        let checker = Checker::new(d, Arc::clone(&bodies), &columns)?;
        // 複数の実行が同じファイルに書き込まないよう、この実行専用の名前を使う。
        let (mut pending, file) =
            Pending::create(Path::new(WORK).join(format!("tree-{d}.bin.{}.new", std::process::id())))?;
        let generated = &pending.path.clone();
        make_tree(&checker, options, base, d, file)?;
        let (c, tree_sha256) = checker.check(generated, options.threads)?;
        let rules = *column_counts.get(&d).unwrap_or(&0) as u128;
        let census = census(&c, rules);
        let bytes = std::fs::metadata(generated).map_err(|e| format!("{}: {e}", generated.display()))?.len();
        let entry = degree_log(
            d,
            &c,
            &census,
            &tree_sha256,
            bytes,
            &raw_pins[&format!("p{d}_2822")],
            &choices[&d.to_string()].choices_sha256,
        );
        print!("{entry}");
        let log = options.records.join(format!("degree-{d}.log"));
        std::fs::write(&log, &entry).map_err(|e| format!("{}: {e}", log.display()))?;
        let tree = Path::new(WORK).join(format!("tree-{d}.bin"));
        std::fs::rename(generated, &tree).map_err(|e| format!("{}: {e}", tree.display()))?;
        pending.installed();
        totals.push(census);
    }
    print_totals(&totals);
    Ok(())
}

fn main() -> ExitCode {
    match options().and_then(|options| run(&options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

/// このプロセスが作成して書き込み中の木のファイル。最終ファイル名への変更前に
/// 実行が止まれば削除する。このプロセスで作成していないファイルは削除しない。
struct Pending {
    path: std::path::PathBuf,
    /// `path` にあるのが、このプロセスが作成した名前変更前のファイルかどうか。
    ours: bool,
}

impl Pending {
    /// ファイルを作成する。`path` に既にファイルがあれば、そのファイルを変更せずにエラーを返す。
    fn create(path: std::path::PathBuf) -> Result<(Pending, std::fs::File)> {
        let file =
            std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| {
                match e.kind() {
                    std::io::ErrorKind::AlreadyExists => format!(
                        "{} already exists (left by another run or an interrupted earlier one); \
                     it was not touched; remove it and run again",
                        path.display()
                    ),
                    _ => format!("cannot create tree {}: {e}", path.display()),
                }
            })?;
        Ok((Pending { path, ours: true }, file))
    }

    /// 最終ファイル名に変更済みなので、削除するものはない。
    fn installed(&mut self) {
        self.ours = false;
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if self.ours {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pending;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("check-11-2-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// そのパスにファイルが既にあれば、名前を報告し、そのまま残す。
    #[test]
    fn a_file_it_did_not_create_is_never_removed() {
        let path = scratch("collision.new");
        std::fs::write(&path, b"someone else's").unwrap();
        let error = Pending::create(path.clone()).err().expect("collision must fail");
        assert!(error.contains(&path.display().to_string()) && error.contains("already exists"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), b"someone else's");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    /// 自分で作成したファイルは、最終ファイル名への変更前なら削除し、変更後なら残す。
    #[test]
    fn its_own_file_is_removed_unless_installed() {
        let path = scratch("own.new");
        drop(Pending::create(path.clone()).unwrap());
        assert!(!path.exists());
        let (mut pending, _file) = Pending::create(path.clone()).unwrap();
        pending.installed();
        drop(pending);
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }
}
