//! ハッシュを固定したローカルの入力で、指定された計算機検査を1つ実行し、合格すればその記録を残す。
//!
//! 使い方は次のとおり。
//! `target/release/run CHECK [--sample] [--threads N] [--ancillary DIR] [--degrees D ...]`
//! `CHECK` は7.1、7.2、10.1、10.2、11.1、11.2のいずれか。`--sample` は7.2と10.2で使える。
//! `--ancillary` は11.2では必須で、ほかの検査では使えない。`--degrees` は11.2で使える。`--threads N` は
//! 7.2と11.2のワーカースレッド数を指定する。省略時は実行環境で利用できる並列度を使う。
//! 取得できなければ1とする。合否と記録内容は、スレッド数そのものの記載を除き、
//! スレッド数に依存しない。
//!
//! 実行するプログラムが記録対象のソースからビルドされるよう、最初に
//! `cargo build --release --locked` でワークスペースをビルドする。各検査のプログラムは、
//! 記録と出力を `.local/` 内の一時ディレクトリに書き出す。合格時は `check-<CHECK>/records/`
//! （一部だけを実行した場合は `records/sample/`）から前回までの記録を削除し、今回の
//! 記録を置く。`pass.json`（一部だけなら `sample.json`）には、コマンドとツールチェーンを
//! 記録する。実行した全プログラム、入出力、記録、ソース、および前提とする検査の
//! 合格記録については、それぞれのSHA-256を記録する。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde_json::{Value, json};
use shared::evidence::{BODY, COLUMNS, COMPLETIONS, RULES, WORK, digest, pins, verify};
use shared::{Result, require};

const CHECKS: [&str; 6] = ["7.1", "7.2", "10.1", "10.2", "11.1", "11.2"];

struct Options {
    check: String,
    sample: bool,
    threads: usize,
    ancillary: Option<PathBuf>,
    degrees: Option<Vec<u32>>,
}

fn options() -> Result<Options> {
    let usage = "usage: run CHECK [--sample] [--threads N] [--ancillary DIR] [--degrees D ...]";
    let mut args = std::env::args().skip(1).peekable();
    let check = args.next().filter(|c| CHECKS.contains(&c.as_str())).ok_or(usage)?;
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut options = Options { check, sample: false, threads, ancillary: None, degrees: None };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--sample" => options.sample = true,
            "--threads" => {
                options.threads = args.next().and_then(|n| n.parse().ok()).filter(|&n| n > 0).ok_or(usage)?
            }
            "--ancillary" => options.ancillary = Some(args.next().ok_or(usage)?.into()),
            "--degrees" => {
                let mut degrees = Vec::new();
                while let Some(d) = args.next_if(|a| !a.starts_with("--")) {
                    degrees.push(d.parse().ok().filter(|d| (5..=11).contains(d)).ok_or(usage)?);
                }
                require(!degrees.is_empty(), || usage.into())?;
                options.degrees = Some(degrees);
            }
            _ => return Err(usage.into()),
        }
    }
    let check = options.check.as_str();
    let unique = |d: &Vec<u32>| d.iter().collect::<std::collections::BTreeSet<_>>().len() == d.len();
    let applies = !(options.sample && !["7.2", "10.2"].contains(&check)
        || (check == "11.2") != options.ancillary.is_some()
        || options.degrees.as_ref().is_some_and(|d| check != "11.2" || !unique(d)));
    require(applies, || "options do not apply to the selected check".into())?;
    Ok(options)
}

/// リポジトリのルート。実行ファイルから上にたどって最初に固定ハッシュの
/// ファイルが見つかるディレクトリ。
fn root() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors()
        .find(|dir| dir.join("converters/derived.sha256").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot find the repository root above the program".into())
}

fn name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|n| n.to_str()).expect("file name")
}

/// `check` の合格記録があり、指定したファイルの現在のハッシュがすべて入出力に
/// 記載されていることを確かめ、その記録のSHA-256を返す。
fn require_pass(check: &str, files: &[(&str, &str)]) -> Result<String> {
    let path = format!("check-{check}/records/pass.json");
    let record: Value = shared::json::read_strict(&path)?;
    let passed = record["check"] == check && record["status"] == "pass";
    require(passed, || format!("check {check} has no successful record"))?;
    for (key, file) in files {
        let identity = [&record["inputs"], &record["outputs"]]
            .iter()
            .rev()
            .find_map(|map| map.get(key).and_then(Value::as_str))
            .ok_or_else(|| format!("{path}: no input or output '{key}'"))?
            .to_string();
        verify(file, &identity)?;
    }
    digest(&path)
}

/// 合格記録に載せる、実行した各プログラムのパスとSHA-256。
static EXECUTABLES: std::sync::Mutex<BTreeMap<String, String>> = std::sync::Mutex::new(BTreeMap::new());

/// ワークスペース内のプログラムを1つ実行し、標準出力を `log` に追記する。
fn program(name: &str, args: &[&dyn AsRef<std::ffi::OsStr>], log: &Path) -> Result<()> {
    let exe = Path::new("target/release").join(name);
    EXECUTABLES.lock().unwrap().insert(exe.to_string_lossy().into_owned(), digest(&exe)?);
    let log =
        std::fs::OpenOptions::new().append(true).open(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let status = Command::new(&exe)
        .args(args.iter().map(|a| a.as_ref()))
        .stdout(log)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    require(status.success(), || {
        format!("{} exited with status {}", exe.display(), status.code().unwrap_or(-1))
    })
}

/// 計算機検査11.2がハブの次数 `d` の木を照合したときに求めたSHA-256。
fn checked_tree_digest(records: &Path, d: u32) -> Result<String> {
    let path = records.join(format!("degree-{d}.log"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let found: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("Tree SHA-256: "))
        .filter_map(|rest| rest.split_whitespace().next())
        .filter(|sha| shared::evidence::is_sha256(sha))
        .collect();
    match found[..] {
        [sha] => Ok(sha.to_string()),
        _ => Err(format!("{}: expected one tree SHA-256 line", path.display())),
    }
}

fn moved(from: &Path, to: &str) -> Result<()> {
    std::fs::rename(from, to).map_err(|e| format!("{}: {e}", from.display()))
}

type Identities = BTreeMap<String, String>;

/// 検査を実行し、入力、出力、前提とする検査を返す。合格記録の `inputs` には
/// 結果の根拠となるファイルを記載する。プログラムが開くファイルとは限らない。
/// 計算機検査7.2では `body` を記録し、そこから作った `stage4.jsonl` を読む。
/// 計算機検査11.2では `rules` を記録し、そこから作った `columns.json` を読む。
fn run(options: &Options, log: &Path, scratch: &Path) -> Result<(Identities, Identities, Identities)> {
    let check = options.check.as_str();
    let base = PathBuf::from(format!("check-{check}"));
    let derived: BTreeMap<String, String> = pins("converters/derived.sha256")?.into_iter().collect();
    let derived = |path: &str| {
        derived.get(name(path)).ok_or_else(|| format!("converters/derived.sha256: no pin for {}", name(path)))
    };
    let (mut inputs, mut outputs, mut prerequisites) =
        (Identities::new(), Identities::new(), Identities::new());
    // 計算機検査7.2、10.2、11.2には7.1、10.2と11.1には10.1、11.2には11.1の合格が必要
    // （`README` 参照）。前提とする検査の合格記録に、共通のファイルが現在の
    // ハッシュで記載されていることを確かめる。
    if ["7.1", "7.2", "10.2", "11.2"].contains(&check) {
        inputs.insert("body".into(), verify(BODY, derived(BODY)?)?);
    }
    if ["10.1", "10.2", "11.1", "11.2"].contains(&check) {
        inputs.insert("rules".into(), verify(RULES, derived(RULES)?)?);
    }
    if ["7.2", "10.2", "11.2"].contains(&check) {
        let mut artifacts = vec![("body", BODY)];
        if check != "10.2" {
            artifacts.push(("stage4", COMPLETIONS));
        }
        prerequisites.insert("7.1".into(), require_pass("7.1", &artifacts)?);
        if check != "10.2" {
            inputs.insert("stage4".into(), digest(COMPLETIONS)?);
        }
    }
    if ["10.2", "11.1"].contains(&check) {
        prerequisites.insert("10.1".into(), require_pass("10.1", &[("rules", RULES)])?);
    }
    if check == "11.2" {
        prerequisites.insert("11.1".into(), require_pass("11.1", &[("rules", RULES), ("columns", COLUMNS)])?);
        inputs.insert("columns".into(), digest(COLUMNS)?);
    }
    let threads = options.threads.to_string();
    match check {
        "7.1" => {
            let completed = scratch.join("stage4.jsonl");
            program("check-7-1", &[&BODY, &completed, &scratch.join("verdicts.jsonl")], log)?;
            moved(&completed, COMPLETIONS)?;
            outputs.insert("stage4".into(), digest(COMPLETIONS)?);
        }
        "7.2" => {
            let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> =
                vec![&COMPLETIONS, &scratch, &"--threads", &threads];
            if options.sample {
                args.push(&"--sample");
            }
            program("check-7-2", &args, log)?;
        }
        "10.1" => {
            let figures = base.join("figures");
            for (name, sha) in pins(figures.join("SHA256SUMS"))? {
                inputs.insert(name.clone(), verify(figures.join(&name), &sha)?);
            }
            program("check-10-1", &[&RULES], log)?;
        }
        "10.2" => {
            let choice = "check-10.2/data/choices.json";
            let pin: BTreeMap<String, String> = pins(base.join("data/SHA256SUMS"))?.into_iter().collect();
            let expected =
                pin.get(choice).ok_or_else(|| format!("check-10.2/data/SHA256SUMS: no pin for {choice}"))?;
            inputs.insert("choices".into(), verify(choice, expected)?);
            let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> =
                vec![&"--rules", &RULES, &"--configurations", &BODY, &"--data", &choice];
            if options.sample {
                args.push(&"--sample");
            }
            program("check-10-2", &args, log)?;
        }
        "11.1" => {
            let columns = scratch.join(name(COLUMNS));
            let rules_sha = inputs["rules"].clone();
            let generation = scratch.join("generate.log");
            std::fs::write(&generation, "").map_err(|e| format!("{}: {e}", generation.display()))?;
            let rule_args: [&dyn AsRef<std::ffi::OsStr>; 4] =
                [&"--rules", &RULES, &"--rules-sha256", &rules_sha];
            program("gen-columns", &[&rule_args[..], &[&"--output", &columns]].concat(), &generation)?;
            let candidate = digest(&columns)?;
            program(
                "check-11-1",
                &[&rule_args[..], &[&"--columns", &columns, &"--columns-sha256", &candidate]].concat(),
                log,
            )?;
            moved(&columns, COLUMNS)?;
            outputs.insert("columns".into(), candidate);
        }
        // 計算機検査11.2は `shared::evidence` のパスから入力を読み込む。証明書は
        // `converters/ancillary.sha256`、選択ファイルは `choices/pins.json` と検査側で
        // 照合する。ここでは合格記録に載せるハッシュだけを求める。
        "11.2" => {
            let ancillary = options.ancillary.as_ref().expect("checked with the options");
            let degrees = options.degrees.clone().unwrap_or_else(|| (5..=11).collect());
            let degree_args: Vec<String> = degrees.iter().map(u32::to_string).collect();
            let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> =
                vec![&"--ancillary", ancillary, &"--records", &scratch, &"--threads", &threads, &"--degrees"];
            args.extend(degree_args.iter().map(|d| d as &dyn AsRef<std::ffi::OsStr>));
            program("check-11-2", &args, log)?;
            for d in &degrees {
                inputs.insert(format!("p{d}_2822"), digest(ancillary.join(format!("p{d}_2822")))?);
                inputs.insert(
                    format!("choices-{d}"),
                    digest(base.join(format!("choices/degree-{d}.jsonl.gz")))?,
                );
                // 検査した木のハッシュとして、照合時に求めた値（`degree-{d}.log`）を
                // 合格記録に載せる。最終パスのファイルもその値と一致することを確かめる。
                let tree = Path::new(WORK).join(format!("tree-{d}.bin"));
                outputs.insert(format!("tree-{d}"), verify(&tree, &checked_tree_digest(scratch, *d)?)?);
            }
        }
        _ => unreachable!("the check name was checked with the options"),
    }
    Ok((inputs, outputs, prerequisites))
}

/// `.local/` 内の一時ディレクトリ。`Drop` 時に削除する。
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `dir` 以下で、指定の拡張子のいずれかを持つファイル。ビルド出力は除く。
fn files(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) -> Result<()> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                files(&path, extensions, found)?;
            }
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.contains(&e)) {
            found.push(path);
        }
    }
    Ok(())
}

fn version(tool: &str) -> Result<String> {
    let output = Command::new(tool).arg("--version").output().map_err(|e| format!("{tool}: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// 実行するプログラムが合格記録に載せるソースから作られるよう、ワークスペースの
/// 全プログラムをビルドする。検査ランナー自身のビルドが古ければエラーにする。
fn build() -> Result<()> {
    let runner = Path::new("target/release/run");
    let before = digest(runner)?;
    let status = Command::new("cargo")
        .args(BUILD.split(' ').skip(1))
        .stdout(Stdio::null())
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("cargo: {e}"))?;
    require(status.success(), || "cargo build failed".into())?;
    require(digest(runner)? == before, || {
        "the runner was out of date and has been rebuilt; run it again".into()
    })?;
    EXECUTABLES.lock().unwrap().insert("target/release/run".into(), before);
    Ok(())
}

const BUILD: &str = "cargo build --release --locked";

fn main_run() -> Result<()> {
    let options = options()?;
    let root = root()?;
    std::env::set_current_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    build()?;
    std::fs::create_dir_all(WORK).map_err(|e| format!("{WORK}: {e}"))?;
    let check = options.check.as_str();
    let partial = options.sample || options.degrees.is_some();
    let base = PathBuf::from(format!("check-{check}"));
    let records = if partial { base.join("records/sample") } else { base.join("records") };
    std::fs::create_dir_all(&records).map_err(|e| format!("{}: {e}", records.display()))?;
    let mut command = vec!["target/release/run".to_string(), check.to_string()];
    if options.sample {
        command.push("--sample".into());
    }
    if ["7.2", "11.2"].contains(&check) {
        command.extend(["--threads".into(), options.threads.to_string()]);
    }
    if options.ancillary.is_some() {
        command.extend(["--ancillary".into(), "ANCILLARY_DIRECTORY".into()]);
    }
    if let Some(degrees) = &options.degrees {
        command.push("--degrees".into());
        command.extend(degrees.iter().map(u32::to_string));
    }
    let scratch = Scratch(Path::new(WORK).join(format!("check-{check}-{}", std::process::id())));
    std::fs::create_dir(&scratch.0).map_err(|e| format!("{}: {e}", scratch.0.display()))?;
    let log = scratch.0.join("run.log");
    std::fs::write(&log, format!("$ {}\n", command.join(" ")))
        .map_err(|e| format!("{}: {e}", log.display()))?;
    let (inputs, outputs, prerequisites) = run(&options, &log, &scratch.0)?;
    let in_scratch = |e: std::io::Error| format!("{}: {e}", scratch.0.display());
    let mut produced: Vec<PathBuf> = std::fs::read_dir(&scratch.0)
        .map_err(in_scratch)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(in_scratch)?;
    produced.sort();
    // 今回の記録だけを置くため、前回までの実行記録と合格記録を先に削除する。
    let mut stale = Vec::new();
    files(&records, &["log", "jsonl", "json"], &mut stale)?;
    for path in stale.iter().filter(|path| path.parent() == Some(records.as_path())) {
        std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let mut record_files = Vec::new();
    for path in produced {
        let target = records.join(path.file_name().expect("file name"));
        std::fs::rename(&path, &target).map_err(|e| format!("{}: {e}", path.display()))?;
        if target.extension().is_some_and(|e| e == "log" || e == "jsonl") {
            record_files.push(target);
        }
    }
    let mut sources = vec![PathBuf::from("Cargo.toml"), PathBuf::from("Cargo.lock")];
    files(Path::new("run"), &["rs", "toml"], &mut sources)?;
    files(Path::new("shared"), &["rs", "toml"], &mut sources)?;
    files(&base, &["rs", "toml", "lock"], &mut sources)?;
    sources.sort();
    sources.dedup();
    let digests =
        |paths: &[PathBuf], key: &dyn Fn(&Path) -> String| -> Result<serde_json::Map<String, Value>> {
            paths.iter().map(|path| Ok((key(path), Value::String(digest(path)?)))).collect()
        };
    let file_name = |path: &Path| path.file_name().expect("file name").to_string_lossy().into_owned();
    let path_name = |path: &Path| path.to_string_lossy().into_owned();
    let receipt = json!({
        "check": check,
        "status": if partial { "sample-pass" } else { "pass" },
        "command": command,
        "toolchain": {"rustc": version("rustc")?, "cargo": version("cargo")?},
        "build": BUILD,
        "executables": EXECUTABLES.lock().unwrap().clone(),
        "inputs": inputs,
        "outputs": outputs,
        "prerequisites": prerequisites,
        "records": digests(&record_files, &file_name)?,
        "sources": digests(&sources, &path_name)?,
    });
    let path = records.join(if partial { "sample.json" } else { "pass.json" });
    let temporary = path.with_extension("tmp");
    let text = serde_json::to_string_pretty(&receipt).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&temporary, text).map_err(|e| format!("{}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "PASS {check}{}. Record: {}",
        if partial { " sample" } else { "" },
        records.join("run.log").display()
    );
    Ok(())
}

fn main() -> ExitCode {
    match main_run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}
