//! 手動で取得した9つの添付ファイルを固定ハッシュと照合する。検査に使う3つの入力を
//! `.local/` に作成し、それぞれ固定ハッシュと照合する。
//!
//! - `U_2822-body.json` は `U_2822.conf` から作る本体のレコードのリスト（[`body`]）。
//! - `l42_rules.json` は `L_42` から作る42個の放電規則の中間データ（[`l42`]）。
//! - `l42_rules_ch10.json` は中間データから作る第10章の規則データ
//!   （[`derive`](mod@derive)）。
//!
//! 成功時は出力を `.local/records/converters/prepare.log` にも書き込む。`--publish` を付けると、
//! 代わりにリポジトリに収録した `converters/records/prepare.log` を置き換える。
//!
//! リポジトリのルートで `prepare ANCILLARY_DIRECTORY [--publish]` を実行して使う。

mod body;
mod derive;
mod l42;
mod render;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use shared::Result;
use shared::evidence::{WORK, hex_digest, pins, verify};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn ascii(bytes: Vec<u8>, path: &Path) -> Result<String> {
    shared::require(bytes.is_ascii(), || format!("{}: not ASCII", path.display()))?;
    Ok(String::from_utf8(bytes).expect("ASCII is UTF-8"))
}

/// `.local/` 内の一時ディレクトリ。`Drop` 時に中身ごと削除する。
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 生成する3つのファイル。`converters/derived.sha256` の記載順。
const DERIVED: [&str; 3] = ["U_2822-body.json", "l42_rules.json", "l42_rules_ch10.json"];

/// 検査で使う arXiv:0905.0043v3 の添付ファイル。マニフェストの記載順。
const ANCILLARY: [&str; 9] =
    ["L_42", "p5_2822", "p6_2822", "p7_2822", "p8_2822", "p9_2822", "p10_2822", "p11_2822", "U_2822.conf"];

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (ancillary, publish) = match &args[..] {
        [ancillary] => (ancillary, false),
        [ancillary, flag] if flag == "--publish" => (ancillary, true),
        _ => return Err("usage: prepare ANCILLARY_DIRECTORY [--publish]".into()),
    };
    let ancillary = Path::new(ancillary);
    let log = std::cell::RefCell::new(String::new());
    let say = |line: String| {
        println!("{line}");
        log.borrow_mut().push_str(&line);
        log.borrow_mut().push('\n');
    };
    // 論文の添付ファイル一覧にある9つだけを、記載順に使う。
    let manifest = pins("converters/ancillary.sha256")?;
    let names: Vec<&str> = manifest.iter().map(|(name, _)| name.as_str()).collect();
    shared::require(names == ANCILLARY, || {
        format!("converters/ancillary.sha256 must list exactly {}", ANCILLARY.join(", "))
    })?;
    for (name, sha) in &manifest {
        say(format!("verified {name} {}", verify(ancillary.join(name), sha)?));
    }

    std::fs::create_dir_all(WORK).map_err(|e| format!("{WORK}: {e}"))?;
    let products = pins("converters/derived.sha256")?;
    let names: Vec<&str> = products.iter().map(|(name, _)| name.as_str()).collect();
    shared::require(names == DERIVED, || {
        format!("converters/derived.sha256 must list exactly {}", DERIVED.join(", "))
    })?;
    let pin =
        |name: &str| products.iter().find(|(n, _)| n == name).map(|(_, sha)| sha.as_str()).unwrap_or("");
    let scratch = Scratch(Path::new(WORK).join(format!("prepare-{}", std::process::id())));
    std::fs::create_dir(&scratch.0).map_err(|e| format!("{}: {e}", scratch.0.display()))?;
    let write = |name: &str, text: String| -> Result<()> {
        let path = scratch.0.join(name);
        std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        say(format!("regenerated {name} {}", verify(&path, pin(name))?));
        Ok(())
    };

    let source = ancillary.join("U_2822.conf");
    write("U_2822-body.json", body::render(&body::convert(&ascii(read(&source)?, &source)?)?)?)?;

    let source = ancillary.join("L_42");
    let raw = read(&source)?;
    let digest = hex_digest(&raw);
    shared::require(digest == l42::INPUT_SHA256, || {
        "L_42 SHA-256 differs from the specified ancillary-file version".into()
    })?;
    let text = String::from_utf8(raw).map_err(|_| "L_42: not UTF-8".to_string())?;
    write("l42_rules.json", l42::catalogue(&text)?.text())?;

    let catalogue = read(&scratch.0.join("l42_rules.json"))?;
    write("l42_rules_ch10.json", derive::render(&derive::derive(&catalogue)?)?)?;

    for (name, _) in &products {
        say(format!("normalized {name} {}", normalized(&scratch.0.join(name))?));
    }
    for (name, _) in &products {
        let (from, to) = (scratch.0.join(name), Path::new(WORK).join(name));
        std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    let records = if publish { "converters/records".into() } else { format!("{WORK}/records/converters") };
    std::fs::create_dir_all(&records).map_err(|e| format!("{records}: {e}"))?;
    let record = Path::new(&records).join("prepare.log");
    std::fs::write(&record, log.take()).map_err(|e| format!("{}: {e}", record.display()))?;
    Ok(())
}

/// ファイルのJSONについて、オブジェクトのキーをソートし、配列の順序を保ったまま
/// 整形用の空白なしのUTF-8にしたときのSHA-256。このワークスペースでは `preserve_order`
/// feature を無効にしているため、`serde_json::Map` はキー順になる（`render.rs` 参照）。
/// 有効にするとハッシュが変わる。
fn normalized(path: &Path) -> Result<String> {
    let value: serde_json::Value =
        serde_json::from_slice(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(hex_digest(value.to_string().as_bytes()))
}
