//! 検査ごとに、入力と前提とする検査を確かめてプログラムを実行する。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use run::Check;
use serde_json::Value;
use shared::evidence::{BODY, COLUMNS, COMPLETIONS, RULES, WORK, digest, pins, verify};
use shared::{Result, require};

use crate::options::Options;

/// 名前からSHA-256への対応。
pub type Identities = BTreeMap<String, String>;

const DERIVED: &str = "converters/derived.sha256";

/// 検査が使う `.local/` のファイル。`prepare` の出力は固定ハッシュと、先行検査の出力は
/// その合格記録と照合する。`name` は合格記録の `inputs`、`outputs` でのキー。
struct Local {
    name: &'static str,
    path: &'static str,
}

const LOCAL_BODY: Local = Local { name: "body", path: BODY };
const LOCAL_RULES: Local = Local { name: "rules", path: RULES };
const LOCAL_STAGE4: Local = Local { name: "stage4", path: COMPLETIONS };
const LOCAL_COLUMNS: Local = Local { name: "columns", path: COLUMNS };

/// `prepare` が作り、検査の根拠となるファイル。プログラムが直接開くとは限らない。
/// 7.2は `body` から作った `stage4.jsonl` を、11.2は `rules` から作った `columns.json` を読む。
fn prepared_inputs(check: Check) -> &'static [Local] {
    match check {
        Check::C7_1 | Check::C7_2 => &[LOCAL_BODY],
        Check::C10_1 | Check::C11_1 => &[LOCAL_RULES],
        Check::C10_2 | Check::C11_2 => &[LOCAL_BODY, LOCAL_RULES],
    }
}

/// 前提とする検査と、その合格記録に現在のハッシュで載っていなければならないファイル。
fn prerequisites(check: Check) -> &'static [(Check, &'static [Local])] {
    match check {
        Check::C7_1 | Check::C10_1 => &[],
        Check::C7_2 => &[(Check::C7_1, &[LOCAL_BODY, LOCAL_STAGE4])],
        Check::C10_2 => &[(Check::C7_1, &[LOCAL_BODY]), (Check::C10_1, &[LOCAL_RULES])],
        Check::C11_1 => &[(Check::C10_1, &[LOCAL_RULES])],
        Check::C11_2 => {
            &[(Check::C7_1, &[LOCAL_BODY, LOCAL_STAGE4]), (Check::C11_1, &[LOCAL_RULES, LOCAL_COLUMNS])]
        }
    }
}

/// 全件を実行したときの記録の置き場所。`publish` ならリポジトリに収録した記録、
/// そうでなければ Git の対象外の `.local/records/`。
pub fn records_dir(check: Check, publish: bool) -> PathBuf {
    let directory = check.directory();
    if publish {
        Path::new(&directory).join("records")
    } else {
        Path::new(WORK).join("records").join(directory)
    }
}

/// ワークスペースのプログラム `name` の実行ファイル。Windows では拡張子 `.exe` が付く。
pub fn executable(name: &str) -> PathBuf {
    Path::new("target/release").join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// 検査の1回の実行。合格記録に載せるハッシュを、実行しながら集める。
pub struct Execution<'a> {
    options: &'a Options,
    /// プログラムが記録と出力を書き出す一時ディレクトリ。
    scratch: &'a Path,
    /// プログラムの標準出力を追記するファイル。
    log: &'a Path,
    pub executables: Identities,
    pub inputs: Identities,
    pub outputs: Identities,
    pub prerequisites: Identities,
}

impl<'a> Execution<'a> {
    pub fn new(options: &'a Options, scratch: &'a Path, log: &'a Path) -> Self {
        Execution {
            options,
            scratch,
            log,
            executables: Identities::new(),
            inputs: Identities::new(),
            outputs: Identities::new(),
            prerequisites: Identities::new(),
        }
    }

    pub fn run(&mut self) -> Result<()> {
        self.verify_local_files()?;
        match self.options.check {
            Check::C7_1 => self.check_7_1(),
            Check::C7_2 => self.check_7_2(),
            Check::C10_1 => self.check_10_1(),
            Check::C10_2 => self.check_10_2(),
            Check::C11_1 => self.check_11_1(),
            Check::C11_2 => self.check_11_2(),
        }
    }

    /// `prepare` の出力を固定ハッシュと、先行検査から引き継ぐファイルをその合格記録と照合する。
    fn verify_local_files(&mut self) -> Result<()> {
        let check = self.options.check;
        let derived: Identities = pins(DERIVED)?.into_iter().collect();
        for file in prepared_inputs(check) {
            let name = Path::new(file.path).file_name().and_then(|n| n.to_str()).expect("file name");
            let pin = derived.get(name).ok_or_else(|| format!("{DERIVED}: no pin for {name}"))?;
            self.inputs.insert(file.name.into(), verify(file.path, pin)?);
        }
        for (other, files) in prerequisites(check) {
            let (receipt, verified) = self.require_pass(*other, files)?;
            self.prerequisites.insert(other.to_string(), receipt);
            self.inputs.extend(verified);
        }
        Ok(())
    }

    /// `check` の合格記録があり、`files` の現在のハッシュがすべて入出力に記載されていることを
    /// 確かめる。その記録のSHA-256と、照合したファイルのハッシュを返す。
    fn require_pass(&self, check: Check, files: &[Local]) -> Result<(String, Identities)> {
        let path = records_dir(check, self.options.publish).join("pass.json");
        let shown = run::portable(&path);
        require(path.is_file(), || format!("{shown} not found; run check {check} first"))?;
        let record: Value = shared::json::read_strict(&path)?;
        let passed = record["check"] == check.name() && record["status"] == "pass";
        require(passed, || format!("check {check} has no successful record"))?;
        let mut verified = Identities::new();
        for file in files {
            let identity = ["outputs", "inputs"]
                .iter()
                .find_map(|field| record[field][file.name].as_str())
                .ok_or_else(|| format!("{shown}: no input or output '{}'", file.name))?;
            verified.insert(file.name.into(), verify(file.path, identity)?);
        }
        Ok((digest(&path)?, verified))
    }

    /// ワークスペース内のプログラムを1つ実行し、標準出力を `log` に追記する。
    fn program(&mut self, name: &str, args: Vec<OsString>, log: &Path) -> Result<()> {
        let exe = executable(name);
        self.executables.insert(format!("target/release/{name}"), digest(&exe)?);
        let log = std::fs::OpenOptions::new()
            .append(true)
            .open(log)
            .map_err(|e| format!("{}: {e}", log.display()))?;
        let status = Command::new(&exe)
            .args(args)
            .stdout(log)
            .stdin(Stdio::null())
            .status()
            .map_err(|e| format!("{}: {e}", exe.display()))?;
        require(status.success(), || {
            format!("{} exited with status {}", exe.display(), status.code().unwrap_or(-1))
        })
    }

    fn check_7_1(&mut self) -> Result<()> {
        let completed = self.scratch.join("stage4.jsonl");
        let args = vec![BODY.into(), (&completed).into(), self.scratch.join("verdicts.jsonl").into()];
        self.program("check-7-1", args, self.log)?;
        moved(&completed, COMPLETIONS)?;
        self.outputs.insert("stage4".into(), digest(COMPLETIONS)?);
        Ok(())
    }

    fn check_7_2(&mut self) -> Result<()> {
        let threads = self.options.threads.to_string();
        let mut args = vec![COMPLETIONS.into(), self.scratch.into(), "--threads".into(), threads.into()];
        if self.options.sample {
            args.push("--sample".into());
        }
        self.program("check-7-2", args, self.log)
    }

    fn check_10_1(&mut self) -> Result<()> {
        // 末尾の `/` により、ログに載る図のパスはどの OS でも `/` 区切りになる。
        const FIGURES: &str = "check-10.1/figures/";
        for (name, sha) in pins(format!("{FIGURES}SHA256SUMS"))? {
            let verified = verify(format!("{FIGURES}{name}"), &sha)?;
            self.inputs.insert(name, verified);
        }
        self.program("check-10-1", vec![RULES.into(), "--figures".into(), FIGURES.into()], self.log)
    }

    fn check_10_2(&mut self) -> Result<()> {
        const CHOICES: &str = "check-10.2/data/choices.json";
        const MANIFEST: &str = "check-10.2/data/SHA256SUMS";
        let manifest: Identities = pins(MANIFEST)?.into_iter().collect();
        let pin = manifest.get(CHOICES).ok_or_else(|| format!("{MANIFEST}: no pin for {CHOICES}"))?;
        self.inputs.insert("choices".into(), verify(CHOICES, pin)?);
        let mut args: Vec<OsString> =
            ["--rules", RULES, "--configurations", BODY, "--data", CHOICES].map(OsString::from).into();
        if self.options.sample {
            args.push("--sample".into());
        }
        self.program("check-10-2", args, self.log)
    }

    fn check_11_1(&mut self) -> Result<()> {
        let columns = self.scratch.join("columns.json");
        let generation = self.scratch.join("generate.log");
        std::fs::write(&generation, "").map_err(|e| format!("{}: {e}", generation.display()))?;
        let rules_sha = self.inputs["rules"].clone();
        let rules: Vec<OsString> =
            vec!["--rules".into(), RULES.into(), "--rules-sha256".into(), rules_sha.into()];

        let mut args = rules.clone();
        args.extend(["--output".into(), (&columns).into()]);
        self.program("gen-columns", args, &generation)?;

        let candidate = digest(&columns)?;
        let mut args = rules;
        args.extend(["--columns".into(), (&columns).into()]);
        args.extend(["--columns-sha256".into(), (&candidate).into()]);
        self.program("check-11-1", args, self.log)?;
        moved(&columns, COLUMNS)?;
        self.outputs.insert("columns".into(), candidate);
        Ok(())
    }

    /// 計算機検査11.2は `shared::evidence` のパスから入力を読み込む。証明書は
    /// `converters/ancillary.sha256`、選択ファイルは `choices/pins.json` と検査側で
    /// 照合する。ここでは合格記録に載せるハッシュだけを求める。
    fn check_11_2(&mut self) -> Result<()> {
        let ancillary = self.options.ancillary.as_ref().expect("checked with the options");
        let degrees = self.options.degrees.clone().unwrap_or_else(|| (5..=11).collect());
        let threads = self.options.threads.to_string();
        let mut args: Vec<OsString> = vec!["--ancillary".into(), ancillary.into()];
        args.extend(["--records".into(), self.scratch.into()]);
        args.extend(["--threads".into(), threads.into(), "--degrees".into()]);
        args.extend(degrees.iter().map(|d| d.to_string().into()));
        self.program("check-11-2", args, self.log)?;
        for d in degrees {
            let certificate = format!("p{d}_2822");
            let sha = digest(ancillary.join(&certificate))?;
            self.inputs.insert(certificate, sha);
            let choices = digest(format!("check-11.2/choices/degree-{d}.jsonl.gz"))?;
            self.inputs.insert(format!("choices-{d}"), choices);
            // 検査した木のハッシュとして、照合時に求めた値（`degree-{d}.log`）を
            // 合格記録に載せる。最終パスのファイルもその値と一致することを確かめる。
            let tree = Path::new(WORK).join(format!("tree-{d}.bin"));
            let checked = checked_tree_digest(self.scratch, d)?;
            self.outputs.insert(format!("tree-{d}"), verify(&tree, &checked)?);
        }
        Ok(())
    }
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
