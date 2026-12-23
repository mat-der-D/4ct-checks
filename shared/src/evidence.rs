//! 用意済みの入力ファイル（`.local/`）とその SHA-256 ハッシュ。

use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::Result;

pub const WORK: &str = ".local";
pub const BODY: &str = ".local/U_2822-body.json";
pub const RULES: &str = ".local/l42_rules_ch10.json";
pub const COMPLETIONS: &str = ".local/stage4.jsonl";
pub const COLUMNS: &str = ".local/columns.json";

/// バイト列の SHA-256 ハッシュを小文字の16進数で返す。
pub fn hex_digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// ファイルをチャンクごとに読み込み、SHA-256 ハッシュを求める。
pub fn digest(path: impl AsRef<Path>) -> Result<String> {
    let path = path.as_ref();
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buffer).map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&buffer[..n]);
    }
}

/// 照合用ファイルの行 `SHA256  NAME` を記載順に読み込む。
/// 小文字16進数の SHA-256 ハッシュと名前の組になっていない行や、名前の重複はエラー。
pub fn pins(path: impl AsRef<Path>) -> Result<Vec<(String, String)>> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut seen = std::collections::BTreeSet::new();
    text.lines()
        .map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
            [sha, name] if is_sha256(sha) => match seen.insert(name.to_string()) {
                true => Ok((name.to_string(), sha.to_string())),
                false => Err(format!("{}: {name} is pinned twice", path.display())),
            },
            _ => Err(format!("{}: bad line {line:?}", path.display())),
        })
        .collect()
}

/// `text` が小文字16進数の SHA-256 ハッシュかどうか。
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// ファイルのハッシュを照合用の値と突き合わせ、ハッシュを返す。
pub fn verify(path: impl AsRef<Path>, expected: &str) -> Result<String> {
    let path = path.as_ref();
    let actual = digest(path)?;
    if actual != expected {
        let name =
            path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into());
        return Err(format!("{name}: SHA-256 {actual}, expected {expected}"));
    }
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::{is_sha256, pins};

    fn manifest(name: &str, text: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("shared-test-{name}-{}", std::process::id()));
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn pins_refuse_a_bad_digest_and_a_repeated_name() {
        let a = "a".repeat(64);
        let good = manifest("good", &format!("{a}  x\n{a}  y\n"));
        assert_eq!(pins(&good).unwrap(), vec![("x".to_string(), a.clone()), ("y".to_string(), a.clone())]);
        let upper = manifest("upper", &format!("{}  x\n", "A".repeat(64)));
        assert!(pins(&upper).unwrap_err().contains("bad line"));
        let twice = manifest("twice", &format!("{a}  x\n{a}  x\n"));
        assert!(pins(&twice).unwrap_err().contains("pinned twice"));
        for path in [good, upper, twice] {
            std::fs::remove_file(path).unwrap();
        }
        assert!(is_sha256(&a) && !is_sha256(&"a".repeat(63)) && !is_sha256(&"g".repeat(64)));
    }
}
