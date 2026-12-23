//! 公開した実行結果の機械可読な索引 `index.json` を、6件の合格記録
//! （`check-*/records/pass.json`）、固定ハッシュのファイル、各検査の本書での位置を
//! 示す下の表 `BOOK` から生成する。手書きするのは、この表と、書名や出典などの固定の記載だけである。
//!
//! リポジトリのルートで `target/release/index` を実行すると `index.json` を書き出す。
//! `target/release/index --check` は書き出さず、既存の `index.json` が生成結果と
//! 完全に一致しなければエラーにする。いずれも、公開記録が一連の実行結果として整合していることを、
//! まず `verify_evidence` で、続いて `build` で確かめる。各合格記録は検査全体の
//! 合格を示し、コマンドは検査ランナーが記録するものおよび `run.log` の先頭行と
//! 一致する。前提とする検査、入出力、記録、実行ファイルの一覧に過不足がなく、
//! 前提とする検査の合格記録のハッシュも記載どおりである。各記録、図、選択ファイル、
//! ソースファイルのハッシュは合格記録と一致する。合格記録でハッシュを
//! 固定したログに記載のハッシュ（計算機検査10.1の図、計算機検査11.2の証明書、
//! 選択ファイル、木）も合格記録と一致する。記録ディレクトリには合格記録と
//! そこに記載された記録だけがある。一部だけを実行したときにできる `sample/` はコミットせず、
//! 照合の対象外とする。各マニフェストには対象ファイルが過不足なく一度ずつ載り、
//! 固定ハッシュのファイル、準備の記録、合格記録は共通の入力についてすべて一致する。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value, json};
use shared::evidence::{BODY, COLUMNS, COMPLETIONS, RULES, digest, pins};
use shared::{Result, require};

/// 本書（2026年12月25日発行の第1版）での各検査の位置。検査の枠、掲載節、本書での
/// 手順の名称、検査について証明した結果、検査の合格を仮定とする結果、検査が
/// 関わる第12章の目標を記す。
struct Place {
    check: &'static str,
    section: &'static str,
    term: Option<&'static str>,
    proved: &'static [&'static str],
    used_by: &'static [&'static str],
    goal: u8,
}

/// 検査全体に合格したとき、合格記録に記載する前提検査、入力（計算機検査10.1では
/// 図を除いた分）、出力、記録、実行ファイル（共通の検査ランナー `run` を除く）。`D` は計算機検査11.2で扱うハブの
/// 次数 `5..=11` のそれぞれを表す。
struct Evidence {
    check: &'static str,
    prerequisites: &'static [&'static str],
    inputs: &'static [&'static str],
    outputs: &'static [&'static str],
    records: &'static [&'static str],
    executables: &'static [&'static str],
}

const EVIDENCE: [Evidence; 6] = [
    Evidence {
        check: "7.1",
        prerequisites: &[],
        inputs: &["body"],
        outputs: &["stage4"],
        records: &["run.log", "verdicts.jsonl"],
        executables: &["check-7-1"],
    },
    Evidence {
        check: "7.2",
        prerequisites: &["7.1"],
        inputs: &["body", "stage4"],
        outputs: &[],
        records: &["configuration-1-integer.jsonl", "integer.jsonl", "run.log"],
        executables: &["check-7-2"],
    },
    Evidence {
        check: "10.1",
        prerequisites: &[],
        inputs: &["rules"],
        outputs: &[],
        records: &["run.log"],
        executables: &["check-10-1"],
    },
    Evidence {
        check: "10.2",
        prerequisites: &["7.1", "10.1"],
        inputs: &["body", "choices", "rules"],
        outputs: &[],
        records: &["run.log"],
        executables: &["check-10-2"],
    },
    Evidence {
        check: "11.1",
        prerequisites: &["10.1"],
        inputs: &["rules"],
        outputs: &["columns"],
        records: &["generate.log", "run.log"],
        executables: &["check-11-1", "gen-columns"],
    },
    Evidence {
        check: "11.2",
        prerequisites: &["7.1", "11.1"],
        inputs: &["body", "choices-D", "columns", "pD_2822", "rules", "stage4"],
        outputs: &["tree-D"],
        records: &["degree-D.log", "run.log"],
        executables: &["check-11-2"],
    },
];

const DEGREES: std::ops::RangeInclusive<u32> = 5..=11;

/// `list` の名前を列挙し、`D` は各次数に展開する。
fn expand(list: &[&str]) -> BTreeSet<String> {
    list.iter()
        .flat_map(|name| match name.contains('D') {
            true => DEGREES.map(|d| name.replace('D', &d.to_string())).collect(),
            false => vec![name.to_string()],
        })
        .collect()
}

/// JSON値がSHA-256を表す小文字の16進文字列かどうかを判定する。
fn is_sha256(value: &Value) -> bool {
    value.as_str().is_some_and(shared::evidence::is_sha256)
}

/// 合格記録の指定フィールドからキーを取り出す。フィールドはオブジェクトで、
/// その各値はSHA-256文字列でなければならない。
fn digest_keys(receipt: &Value, field: &str, at: &dyn Fn(&str) -> String) -> Result<BTreeSet<String>> {
    let map = object(&receipt[field], &at(field))?;
    for (name, value) in &map {
        require(is_sha256(value), || at(&format!("{field}: {name} is not a SHA-256")))?;
    }
    Ok(map.keys().cloned().collect())
}

/// 検査ランナーが合格記録の `sources` に載せるものと同じファイル。
fn source_files(check: &str) -> Result<BTreeSet<String>> {
    fn walk(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) -> Result<()> {
        for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    walk(&path, extensions, found)?;
                }
            } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.contains(&e)) {
                found.push(path);
            }
        }
        Ok(())
    }
    let mut found = vec![PathBuf::from("Cargo.toml"), PathBuf::from("Cargo.lock")];
    walk(Path::new("run"), &["rs", "toml"], &mut found)?;
    walk(Path::new("shared"), &["rs", "toml"], &mut found)?;
    walk(Path::new(&format!("check-{check}")), &["rs", "toml", "lock"], &mut found)?;
    Ok(found.iter().map(|p| p.to_string_lossy().into_owned()).collect())
}

/// 準備ログの `WORD NAME SHA` 行を、名前とSHA-256の組にする。
fn prepared(log: &str, word: &str) -> Result<Vec<(String, String)>> {
    log.lines()
        .filter_map(|line| line.strip_prefix(word).and_then(|rest| rest.strip_prefix(' ')))
        .map(|rest| match rest.split(' ').collect::<Vec<_>>()[..] {
            [name, sha] => Ok((name.to_string(), sha.to_string())),
            _ => Err(format!("{PREPARE_LOG}: bad line {word} {rest:?}")),
        })
        .collect()
}

/// 合格記録、固定ハッシュのファイル、準備の記録が、各検査を省略なしで実行した結果として
/// 整合することを確かめる（このファイルの冒頭を参照）。続いて `build` が、各記録の
/// ハッシュ、前提とする検査の合格記録、図を照合しながら索引に転記する。
fn verify_evidence(receipts: &BTreeMap<&str, Value>) -> Result<()> {
    // 準備の記録に、ハッシュを固定したファイルとそのハッシュが過不足なく載っている。
    let log = std::fs::read_to_string(PREPARE_LOG).map_err(|e| format!("{PREPARE_LOG}: {e}"))?;
    let ancillary = pins(ANCILLARY)?;
    let derived = pins(DERIVED)?;
    require(prepared(&log, "verified")? == ancillary, || {
        format!("{PREPARE_LOG}: verified files differ from {ANCILLARY}")
    })?;
    require(prepared(&log, "regenerated")? == derived, || {
        format!("{PREPARE_LOG}: regenerated files differ from {DERIVED}")
    })?;
    // 各マニフェストは対象ファイルを過不足なく含む。同じ名前の重複は `pins` が弾く。
    let names = |list: &[(String, String)]| list.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    require(names(&ancillary) == ANCILLARY_FILES, || format!("{ANCILLARY}: expected {ANCILLARY_FILES:?}"))?;
    require(names(&derived) == DERIVED_FILES, || format!("{DERIVED}: expected {DERIVED_FILES:?}"))?;
    // `normalized` 行はマニフェスト順に生成物1つにつき1行。`prepare` の実行後など、
    // `.local/` にある生成物のハッシュが固定値と一致すれば、キーをソートして
    // 整形用の空白を除いたJSONのハッシュを再計算し、ログの値と照合する。
    let normalized = prepared(&log, "normalized")?;
    require(names(&normalized) == DERIVED_FILES, || {
        format!("{PREPARE_LOG}: expected one normalized line for each of {DERIVED_FILES:?}")
    })?;
    for ((name, logged), (_, pin)) in normalized.iter().zip(&derived) {
        require(shared::evidence::is_sha256(logged), || {
            format!("{PREPARE_LOG}: bad normalized line for {name}")
        })?;
        let local = format!(".local/{name}");
        if Path::new(&local).is_file() && digest(&local)? == *pin {
            let bytes = std::fs::read(&local).map_err(|e| format!("{local}: {e}"))?;
            let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{local}: {e}"))?;
            // `prepare` と同様にキーをソートする。このワークスペースでは `preserve_order`
            // feature を無効にしているため、`serde_json::Map` はキー順になる。
            let actual = shared::evidence::hex_digest(value.to_string().as_bytes());
            require(actual == *logged, || format!("{PREPARE_LOG}: normalized {name} differs from {local}"))?;
        }
    }
    let ancillary: BTreeMap<String, String> = ancillary.into_iter().collect();
    let derived: BTreeMap<String, String> = derived.into_iter().collect();
    let file_name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    let pinned = |map: &BTreeMap<String, String>, manifest: &str, name: &str| -> Result<String> {
        map.get(name).cloned().ok_or_else(|| format!("{manifest}: no pin for {name}"))
    };

    for expected in &EVIDENCE {
        let check = expected.check;
        let receipt = &receipts[check];
        let at = |what: &str| format!("{}: {what}", receipt_path(check));
        // 公開する形で検査全体を実行し、合格したことを確かめる。サンプルや一部の次数に
        // 限った実行は除く。コマンドは、検査全体の実行時にランナーが記録するもの
        // およびハッシュを記録した `run.log` の先頭行と完全に一致していなければならない。
        let command: Vec<&str> = receipt["command"]
            .as_array()
            .ok_or_else(|| at("command is not an array"))?
            .iter()
            .map(|a| a.as_str().ok_or_else(|| at("command holds a value that is not a string")))
            .collect::<Result<_>>()?;
        require(is_full_command(check, &command), || at("command is not a full run of the check"))?;
        let run_log = format!("check-{check}/records/run.log");
        let run_log_text = std::fs::read_to_string(&run_log).map_err(|e| format!("{run_log}: {e}"))?;
        require(run_log_text.lines().next() == Some(format!("$ {}", command.join(" ")).as_str()), || {
            at("command differs from the first line of run.log")
        })?;
        let key_set = |field: &str, names: BTreeSet<String>| -> Result<()> {
            let found = digest_keys(receipt, field, &at)?;
            require(found == names, || at(&format!("{field} {found:?}, expected {names:?}")))
        };
        key_set("prerequisites", expand(expected.prerequisites))?;
        key_set("outputs", expand(expected.outputs))?;
        key_set("records", expand(expected.records))?;
        let mut executables = expand(expected.executables);
        executables.insert("run".into());
        let executables = executables.iter().map(|e| format!("target/release/{e}")).collect();
        key_set("executables", executables)?;
        let mut inputs = expand(expected.inputs);
        if check == "10.1" {
            inputs.extend(pins(FIGURES)?.into_iter().map(|(name, _)| name));
        }
        key_set("inputs", inputs)?;
        // 記録ディレクトリに置くのは合格記録と、そこに記載された記録だけ。
        let directory = format!("check-{check}/records");
        // `sample/` は `--sample`、`--degrees` で一部だけを試したときのローカルの
        // 記録であり、コミットしない（`.gitignore`）。ファイル一覧との照合から除く。
        let mut present = BTreeSet::new();
        for entry in std::fs::read_dir(&directory).map_err(|e| format!("{directory}: {e}"))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "sample" && entry.path().is_dir() {
                continue;
            }
            present.insert(name);
        }
        let mut listed = expand(expected.records);
        listed.insert("pass.json".into());
        require(present == listed, || format!("{directory}: holds {present:?}, expected {listed:?}"))?;
        // 準備で生成した入力やダウンロードした入力は、固定ハッシュと一致していなければならない。
        let input = |name: &str| receipt["inputs"][name].as_str().unwrap_or_default().to_string();
        for (name, path) in [("body", BODY), ("rules", RULES)] {
            if receipt["inputs"].get(name).is_some() {
                require(input(name) == pinned(&derived, DERIVED, &file_name(path))?, || {
                    at(&format!("input {name} differs from {DERIVED}"))
                })?;
            }
        }
        // 検査ランナーが列挙するソースと一致し、ハッシュも記録どおりであることを確かめる。
        let sources = object(&receipt["sources"], &at("sources"))?;
        let files = source_files(check)?;
        let named: BTreeSet<String> = sources.keys().cloned().collect();
        require(named == files, || at("sources differ from the source files of the check"))?;
        for (path, sha) in &sources {
            require(is_sha256(sha) && digest(path)? == text(sha)?, || {
                format!("{path}: SHA-256 differs from {}", receipt_path(check))
            })?;
        }
        // 公開する選択ファイルのハッシュが、固定ハッシュのファイルと合格記録の双方と一致する。
        if check == "10.2" {
            let choice = "check-10.2/data/choices.json";
            let pinned = pins("check-10.2/data/SHA256SUMS")?;
            require(pinned.len() == 1 && pinned[0].0 == choice, || {
                "check-10.2/data/SHA256SUMS: expected one line, for data/choices.json".into()
            })?;
            require(input("choices") == pinned[0].1 && digest(choice)? == pinned[0].1, || {
                at("data/choices.json, its SHA256SUMS line and the receipt disagree")
            })?;
        }
        if check == "11.2" {
            let pins_json = shared::json::read_strict("check-11.2/choices/pins.json")?;
            let degrees = object(&pins_json, "check-11.2/choices/pins.json")?;
            let expected_keys: BTreeSet<String> = DEGREES.map(|d| d.to_string()).collect();
            require(degrees.keys().cloned().collect::<BTreeSet<_>>() == expected_keys, || {
                "check-11.2/choices/pins.json: expected degrees 5 to 11".into()
            })?;
            for d in DEGREES {
                let pin = &degrees[&d.to_string()];
                let certificate = format!("p{d}_2822");
                require(
                    pin.as_object().is_some_and(|p| p.len() == 2)
                        && pin["certificate_sha256"].as_str()
                            == Some(pinned(&ancillary, ANCILLARY, &certificate)?.as_str())
                        && input(&certificate) == pinned(&ancillary, ANCILLARY, &certificate)?,
                    || at(&format!("{certificate}: pins.json, {ANCILLARY} and the receipt disagree")),
                )?;
                let choice = format!("check-11.2/choices/degree-{d}.jsonl.gz");
                let sha = pin["choices_sha256"].as_str().unwrap_or_default();
                require(input(&format!("choices-{d}")) == sha && digest(&choice)? == sha, || {
                    at(&format!("{choice}: the file, pins.json and the receipt disagree"))
                })?;
                // 合格記録にハッシュを記載した次数別ログが、同じ証明書、選択ファイル、木の
                // ハッシュを記載していることを確かめる。
                let log_path = format!("check-11.2/records/degree-{d}.log");
                let log = std::fs::read_to_string(&log_path).map_err(|e| format!("{log_path}: {e}"))?;
                for (label, name, field) in [
                    ("Certificate SHA-256: ", certificate.clone(), "inputs"),
                    ("Choice SHA-256: ", format!("choices-{d}"), "inputs"),
                    ("Tree SHA-256: ", format!("tree-{d}"), "outputs"),
                ] {
                    let logged: Vec<&str> = log
                        .lines()
                        .filter_map(|line| line.strip_prefix(label))
                        .filter_map(|rest| rest.split_whitespace().next())
                        .collect();
                    require(logged.len() == 1 && receipt[field][&name].as_str() == Some(logged[0]), || {
                        at(&format!("{field}.{name} differs from the line {label:?} of {log_path}"))
                    })?;
                }
            }
        }
        // 計算機検査10.1の実行ログに記載した図とそのハッシュが、合格記録と過不足なく
        // 一致することを確かめる。実行ログのハッシュも合格記録に記載されている。
        if check == "10.1" {
            let logged: BTreeMap<String, String> = run_log_text
                .lines()
                .filter_map(|line| line.strip_prefix("sha256 "))
                .filter_map(|rest| match rest.split_whitespace().collect::<Vec<_>>()[..] {
                    [sha, path] => Some((file_name(path), sha.to_string())),
                    _ => None,
                })
                .collect();
            let figures: BTreeMap<String, String> = object(&receipt["inputs"], &at("inputs"))?
                .iter()
                .filter(|(name, _)| name.ends_with(".svg"))
                .map(|(name, sha)| (name.clone(), sha.as_str().unwrap_or_default().to_string()))
                .collect();
            require(logged == figures, || at("figure digests differ from the sha256 lines of run.log"))?;
        }
    }
    Ok(())
}

/// 添付ファイルと準備で生成するファイル。マニフェストの記載順。
const ANCILLARY_FILES: [&str; 9] =
    ["L_42", "p5_2822", "p6_2822", "p7_2822", "p8_2822", "p9_2822", "p10_2822", "p11_2822", "U_2822.conf"];
const DERIVED_FILES: [&str; 3] = ["U_2822-body.json", "l42_rules.json", "l42_rules_ch10.json"];

/// `command` が、`check` の検査全体を実行するときに検査ランナーが記録する
/// コマンドかどうかを判定する。`target/release/run CHECK` に、7.2と11.2では
/// `--threads N` を、11.2ではさらに `--ancillary ANCILLARY_DIRECTORY` を付ける。
fn is_full_command(check: &str, command: &[&str]) -> bool {
    let threads = |text: &str| text.parse::<usize>().is_ok_and(|n| n > 0 && n.to_string() == text);
    match (check, command) {
        ("7.2", ["target/release/run", c, "--threads", n]) => *c == check && threads(n),
        ("11.2", ["target/release/run", c, "--threads", n, "--ancillary", "ANCILLARY_DIRECTORY"]) => {
            *c == check && threads(n)
        }
        ("7.2" | "11.2", _) => false,
        (_, ["target/release/run", c]) => *c == check,
        _ => false,
    }
}

const BOOK: [Place; 6] = [
    Place {
        check: "7.1",
        section: "7.10 有限の検査で得られる結論",
        term: Some("構造検査"),
        proved: &["命題7.45", "命題7.46"],
        used_by: &["系7.47"],
        goal: 1,
    },
    Place {
        check: "7.2",
        section: "7.10 有限の検査で得られる結論",
        term: Some("可約性検査"),
        proved: &["定理7.30", "命題7.32", "系A.18", "命題A.12"],
        used_by: &["系7.47"],
        goal: 1,
    },
    Place {
        check: "10.1",
        section: "10.6 類型の木による個数の上限",
        term: None,
        proved: &["命題10.37"],
        used_by: &["補題10.1", "定理10.2", "命題10.42", "命題11.35", "定理11.37", "系11.38"],
        goal: 2,
    },
    Place {
        check: "10.2",
        section: "10.6 類型の木による個数の上限",
        term: None,
        proved: &["命題10.41", "命題10.42"],
        used_by: &["補題10.1", "定理10.2", "命題10.42", "系11.38"],
        goal: 2,
    },
    Place {
        check: "11.1",
        section: "11.5 区間付き規則の表の作り方と検査",
        term: None,
        proved: &["命題11.34", "命題11.35"],
        used_by: &["命題11.35", "定理11.37", "系11.38"],
        goal: 2,
    },
    Place {
        check: "11.2",
        section: "11.6 木の照合と電荷0以下の証明",
        term: None,
        proved: &["命題11.36", "定理11.37"],
        used_by: &["定理11.37", "系11.38"],
        goal: 2,
    },
];

const INDEX: &str = "index.json";
const ANCILLARY: &str = "converters/ancillary.sha256";
const DERIVED: &str = "converters/derived.sha256";
const PREPARE_LOG: &str = "converters/records/prepare.log";
const FIGURES: &str = "check-10.1/figures/SHA256SUMS";

fn receipt_path(check: &str) -> String {
    format!("check-{check}/records/pass.json")
}

/// 合格記録の `inputs` または `outputs` にある名前に対応するファイル。
fn input_path(check: &str, name: &str) -> String {
    match name {
        "body" => BODY.into(),
        "rules" => RULES.into(),
        "stage4" => COMPLETIONS.into(),
        "columns" => COLUMNS.into(),
        "choices" => "check-10.2/data/choices.json".into(),
        _ if check == "10.1" => format!("check-10.1/figures/{name}"),
        _ if name.starts_with("choices-") => {
            format!("check-11.2/choices/degree-{}.jsonl.gz", &name["choices-".len()..])
        }
        _ if name.starts_with("tree-") => format!(".local/{name}.bin"),
        _ => format!("ANCILLARY_DIRECTORY/{name}"),
    }
}

fn object(value: &Value, what: &str) -> Result<Map<String, Value>> {
    value.as_object().cloned().ok_or_else(|| format!("{what} is not an object"))
}

fn text(value: &Value) -> Result<&str> {
    value.as_str().ok_or_else(|| format!("expected a string, found {value}"))
}

/// 名前からSHA-256への対応を、名前をキー、`{"path": ..., "sha256": ...}` を値にして返す。
fn with_paths(check: &str, map: &Map<String, Value>) -> Result<Value> {
    let mut out = Map::new();
    for (name, sha) in map {
        out.insert(name.clone(), json!({"path": input_path(check, name), "sha256": text(sha)?}));
    }
    Ok(Value::Object(out))
}

fn build() -> Result<Value> {
    let receipts: BTreeMap<&str, Value> = BOOK
        .iter()
        .map(|place| Ok((place.check, shared::json::read_strict(receipt_path(place.check))?)))
        .collect::<Result<_>>()?;
    verify_evidence(&receipts)?;
    let figures: BTreeMap<String, String> = pins(FIGURES)?.into_iter().collect();
    let mut checks = Vec::new();
    for place in &BOOK {
        let check = place.check;
        let receipt = &receipts[check];
        let at = |what: &str| format!("{}: {what}", receipt_path(check));
        require(receipt["check"] == check, || at("names another check"))?;
        require(receipt["status"] == "pass", || at("status is not pass"))?;
        let inputs = object(&receipt["inputs"], &at("inputs"))?;
        let outputs = object(&receipt["outputs"], &at("outputs"))?;
        let records = object(&receipt["records"], &at("records"))?;
        let prerequisites = object(&receipt["prerequisites"], &at("prerequisites"))?;
        // 合格記録に記載された各記録のハッシュが、同じ場所にあるファイルと一致することを確かめる。
        let mut record_index = Map::new();
        for (name, sha) in &records {
            let path = format!("check-{check}/records/{name}");
            require(digest(&path)? == text(sha)?, || format!("{path}: SHA-256 differs from its receipt"))?;
            record_index.insert(name.clone(), json!({"path": path, "sha256": sha}));
        }
        // 前提とする検査の合格記録が記載どおりで、共通の入力も一致することを
        // 確かめる。
        let mut relies = Vec::new();
        for (other, sha) in &prerequisites {
            let path = receipt_path(other);
            require(digest(&path)? == text(sha)?, || {
                at(&format!("pins a receipt of {other} other than {path}"))
            })?;
            let theirs = &receipts[other.as_str()];
            for (name, value) in &inputs {
                let shared_value = theirs["outputs"].get(name).or_else(|| theirs["inputs"].get(name));
                if let Some(shared_value) = shared_value {
                    require(shared_value == value, || {
                        at(&format!("input {name} differs from check {other}"))
                    })?;
                }
            }
            relies.push(json!({"check": other, "receipt": {"path": path, "sha256": sha}}));
        }
        // 計算機検査10.1の図が、マニフェストに記載のものと過不足なく一致することを確かめる。
        if check == "10.1" {
            let named: BTreeMap<String, String> = inputs
                .iter()
                .filter(|(k, _)| k.ends_with(".svg"))
                .map(|(k, v)| (k.clone(), v.to_string()))
                .collect();
            require(named.len() == figures.len(), || at("figure count differs from figures/SHA256SUMS"))?;
            for (name, sha) in &figures {
                let path = format!("check-10.1/figures/{name}");
                require(inputs.get(name).and_then(Value::as_str) == Some(sha.as_str()), || {
                    at(&format!("{name} differs from figures/SHA256SUMS"))
                })?;
                require(digest(&path)? == *sha, || format!("{path}: SHA-256 differs from its manifest"))?;
            }
        }
        let mut entry = Map::new();
        entry.insert("check".into(), json!(check));
        entry.insert("box".into(), json!(format!("計算機検査 {check}")));
        entry.insert(
            "book".into(),
            json!({
                "chapter": check.split('.').next().and_then(|c| c.parse::<u32>().ok()),
                "section": place.section,
                "term": place.term,
                "proved": place.proved,
                "used_by": place.used_by,
                "chapter_12_goal": place.goal,
            }),
        );
        entry.insert("directory".into(), json!(format!("check-{check}/")));
        entry.insert("status".into(), receipt["status"].clone());
        entry.insert("command".into(), receipt["command"].clone());
        entry.insert(
            "receipt".into(),
            json!({"path": receipt_path(check), "sha256": digest(receipt_path(check))?}),
        );
        entry.insert("relies_on".into(), Value::Array(relies));
        entry.insert("toolchain".into(), receipt["toolchain"].clone());
        entry.insert("build".into(), receipt["build"].clone());
        entry.insert("executables".into(), receipt["executables"].clone());
        entry.insert("inputs".into(), with_paths(check, &inputs)?);
        entry.insert("outputs".into(), with_paths(check, &outputs)?);
        entry.insert("records".into(), Value::Object(record_index));
        // 計算機検査7.1の記録から、公開入力の環付きグラフの頂点数と環サイズの
        // 最大値を転記する。集計値であり、合格の条件には含めない。
        if check == "7.1" {
            let log = std::fs::read_to_string("check-7.1/records/run.log")
                .map_err(|e| format!("check-7.1/records/run.log: {e}"))?;
            let line = log
                .lines()
                .find_map(|l| l.strip_prefix("Separate maxima: "))
                .ok_or("check-7.1/records/run.log: no line of maxima")?;
            let maxima: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
            entry.insert("tally".into(), json!({"record": "check-7.1/records/run.log", "maxima": maxima}));
        }
        checks.push(Value::Object(entry));
    }
    let ancillary: Map<String, Value> = pins(ANCILLARY)?.into_iter().map(|(n, s)| (n, json!(s))).collect();
    let derived: Map<String, Value> = pins(DERIVED)?
        .into_iter()
        .map(|(n, s)| (n.clone(), json!({"path": format!(".local/{n}"), "sha256": s})))
        .collect();
    Ok(json!({
        "schema_version": 2,
        "book": {
            "title": "四色定理",
            "subtitle": "高校数学から証明を最後まで理解する",
            "edition": "2026年12月25日 第1版",
        },
        "external_source": {
            "paper": "arXiv:0905.0043v3",
            "url": "https://arxiv.org/abs/0905.0043v3",
            "section": "Ancillary files",
            "acquisition": "manual",
            "manifest": {"path": ANCILLARY, "sha256": digest(ANCILLARY)?},
            "files": ancillary,
        },
        "preparation": {
            "command": "target/release/prepare \"$ANCILLARY_DIRECTORY\"",
            "record": {"path": PREPARE_LOG, "sha256": digest(PREPARE_LOG)?},
            "manifest": {"path": DERIVED, "sha256": digest(DERIVED)?},
            "outputs": derived,
        },
        "checks": checks,
    }))
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = match &args[..] {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("usage: index [--check]".into()),
    };
    let root = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .ancestors()
        .find(|dir| dir.join(DERIVED).is_file())
        .map(Path::to_path_buf)
        .ok_or("cannot find the repository root above the program")?;
    std::env::set_current_dir(root).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&build()?).map_err(|e| e.to_string())? + "\n";
    if check {
        let current = std::fs::read_to_string(INDEX).map_err(|e| format!("{INDEX}: {e}"))?;
        require(current == text, || format!("{INDEX} differs from the receipts; run target/release/index"))?;
        println!("{INDEX} agrees with the six receipts and the pin files.");
    } else {
        std::fs::write(INDEX, text).map_err(|e| format!("{INDEX}: {e}"))?;
        println!("wrote {INDEX}");
    }
    Ok(())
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
