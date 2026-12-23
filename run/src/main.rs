//! ハッシュを固定したローカルの入力で、指定された計算機検査を1つ実行し、合格すればその記録を残す。
//!
//! 使い方は次のとおり。
//! `target/release/run CHECK [--sample] [--threads N] [--ancillary DIR] [--degrees D ...] [--publish]`
//! `CHECK` は7.1、7.2、10.1、10.2、11.1、11.2のいずれか。`--sample` は7.2と10.2で使える。
//! `--ancillary` は11.2では必須で、ほかの検査では使えない。`--degrees` は11.2で使える。`--threads N` は
//! 7.2と11.2のワーカースレッド数を指定する。省略時は実行環境で利用できる並列度を使う。
//! 取得できなければ1とする。合否と記録内容は、スレッド数そのものの記載を除き、
//! スレッド数に依存しない。
//!
//! 記録は `.local/records/check-<CHECK>/` に置き、リポジトリに収録した記録は変更しない。
//! `--publish` を付けたときだけ、収録した `check-<CHECK>/records/` を置き換える。
//! 前提とする検査の記録も同じ側から読む。一部だけの実行には `--publish` を使えない。
//!
//! 実行するプログラムが記録対象のソースからビルドされるよう、最初に
//! `cargo build --release --locked` でワークスペースをビルドする。各検査のプログラムは、
//! 記録と出力を `.local/` 内の一時ディレクトリに書き出す。合格時は記録の置き場所
//! （一部だけを実行した場合はその下の `sample/`）から前回までの記録を削除し、今回の
//! 記録を置く。`pass.json`（一部だけなら `sample.json`）には、コマンドとツールチェーンを
//! 記録する。実行した全プログラム、入出力、記録、ソース、および前提とする検査の
//! 合格記録については、それぞれのSHA-256を記録する。

mod execute;
mod options;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use run::{portable, source_files};
use serde_json::{Map, Value, json};
use shared::evidence::{WORK, digest};
use shared::{Result, require};

use execute::{Execution, executable, records_dir};
use options::Options;

const BUILD: &str = "cargo build --release --locked";

/// リポジトリのルート。実行ファイルから上にたどって最初に固定ハッシュの
/// ファイルが見つかるディレクトリ。
fn root() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors()
        .find(|dir| dir.join("converters/derived.sha256").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot find the repository root above the program".into())
}

/// 実行するプログラムが合格記録に載せるソースから作られるよう、ワークスペースの
/// 全プログラムをビルドする。検査ランナー自身のビルドが古ければエラーにする。
/// 検査ランナーのSHA-256を返す。
fn build() -> Result<String> {
    let runner = executable("run");
    let before = digest(&runner)?;
    let status = Command::new("cargo")
        .args(BUILD.split(' ').skip(1))
        .stdout(Stdio::null())
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("cargo: {e}"))?;
    require(status.success(), || {
        // Windows では実行中のプログラムを上書きできず、`run` 自身の再ビルドは失敗する。
        let hint = format!("; if the runner is out of date, run `{BUILD}` and then run it again");
        format!("cargo build failed{}", if cfg!(windows) { &hint } else { "" })
    })?;
    require(digest(&runner)? == before, || {
        "the runner was out of date and has been rebuilt; run it again".into()
    })?;
    Ok(before)
}

/// `.local/` 内の一時ディレクトリ。`Drop` 時に削除する。
struct Scratch(PathBuf);

impl Scratch {
    fn create(name: &str) -> Result<Scratch> {
        let path = Path::new(WORK).join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(WORK).map_err(|e| format!("{WORK}: {e}"))?;
        std::fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Scratch(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn version(tool: &str) -> Result<String> {
    let output = Command::new(tool).arg("--version").output().map_err(|e| format!("{tool}: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// `dir` の直下にあるファイル。名前順。
fn files_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.contains(&e))
}

/// 今回の記録を `scratch` から `records` に移し、合格記録に載せる名前とSHA-256を返す。
/// 今回の記録だけを置くため、前回までの実行記録と合格記録を先に削除する。
fn install_records(scratch: &Path, records: &Path) -> Result<Map<String, Value>> {
    let produced = files_in(scratch)?;
    std::fs::create_dir_all(records).map_err(|e| format!("{}: {e}", records.display()))?;
    for path in files_in(records)?.iter().filter(|path| has_extension(path, &["log", "jsonl", "json"])) {
        std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let mut digests = Map::new();
    for path in produced {
        let name = path.file_name().expect("file name").to_string_lossy().into_owned();
        let target = records.join(&name);
        std::fs::rename(&path, &target).map_err(|e| format!("{}: {e}", path.display()))?;
        if has_extension(&target, &["log", "jsonl"]) {
            digests.insert(name, digest(&target)?.into());
        }
    }
    Ok(digests)
}

/// 合格記録を書き出す。途中で止まっても不完全な記録が残らないよう、別名で書いてから改名する。
fn write_receipt(path: &Path, receipt: &Value) -> Result<()> {
    let temporary = path.with_extension("tmp");
    let text = serde_json::to_string_pretty(receipt).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&temporary, text).map_err(|e| format!("{}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn run_check() -> Result<()> {
    let options = Options::parse(std::env::args().skip(1))?;
    let root = root()?;
    std::env::set_current_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let runner = build()?;

    let command = options.command();
    let scratch = Scratch::create(&options.check.directory())?;
    let log = scratch.0.join("run.log");
    std::fs::write(&log, format!("$ {}\n", command.join(" ")))
        .map_err(|e| format!("{}: {e}", log.display()))?;
    let mut execution = Execution::new(&options, &scratch.0, &log);
    execution.executables.insert("target/release/run".into(), runner);
    execution.run()?;

    let sources = source_files(options.check)?
        .into_iter()
        .map(|path| digest(&path).map(|sha| (path, sha.into())))
        .collect::<Result<Map<String, Value>>>()?;
    let toolchain = json!({"rustc": version("rustc")?, "cargo": version("cargo")?});
    let (status, receipt_name, label, records) = match options.partial() {
        true => ("sample-pass", "sample.json", " sample", records_dir(options.check, false).join("sample")),
        false => ("pass", "pass.json", "", records_dir(options.check, options.publish)),
    };
    let record_digests = install_records(&scratch.0, &records)?;
    let receipt = json!({
        "check": options.check.name(),
        "status": status,
        "command": command,
        "toolchain": toolchain,
        "build": BUILD,
        "executables": execution.executables,
        "inputs": execution.inputs,
        "outputs": execution.outputs,
        "prerequisites": execution.prerequisites,
        "records": record_digests,
        "sources": sources,
    });
    write_receipt(&records.join(receipt_name), &receipt)?;
    println!("PASS {}{label}. Record: {}", options.check, portable(&records.join("run.log")));
    Ok(())
}

fn main() -> ExitCode {
    match run_check() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}
