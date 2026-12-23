//! 検査ランナー `run` と索引 `index` が共有するもの。検査の種類、合格記録に載せるソースの一覧、
//! 記録に載せるパスの表記。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use shared::Result;

/// 六つの計算機検査。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Check {
    C7_1,
    C7_2,
    C10_1,
    C10_2,
    C11_1,
    C11_2,
}

impl Check {
    pub const ALL: [Check; 6] =
        [Check::C7_1, Check::C7_2, Check::C10_1, Check::C10_2, Check::C11_1, Check::C11_2];

    /// 本書の検査番号。
    pub fn name(self) -> &'static str {
        match self {
            Check::C7_1 => "7.1",
            Check::C7_2 => "7.2",
            Check::C10_1 => "10.1",
            Check::C10_2 => "10.2",
            Check::C11_1 => "11.1",
            Check::C11_2 => "11.2",
        }
    }

    pub fn from_name(name: &str) -> Option<Check> {
        Check::ALL.into_iter().find(|check| check.name() == name)
    }

    /// 検査のディレクトリ。
    pub fn directory(self) -> String {
        format!("check-{}", self.name())
    }
}

impl std::fmt::Display for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// 記録に載せるパスの表記。どの OS でも区切りを `/` にする。
pub fn portable(path: &Path) -> String {
    path.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/")
}

/// 合格記録の `sources` に載せるファイル。ワークスペースの設定と、`run/`、`shared/`、
/// 検査のディレクトリにあるソースとビルド設定からなる。
pub fn source_files(check: Check) -> Result<BTreeSet<String>> {
    let mut found = vec![PathBuf::from("Cargo.toml"), PathBuf::from("Cargo.lock")];
    collect(Path::new("run"), &["rs", "toml"], &mut found)?;
    collect(Path::new("shared"), &["rs", "toml"], &mut found)?;
    collect(Path::new(&check.directory()), &["rs", "toml", "lock"], &mut found)?;
    Ok(found.iter().map(|path| portable(path)).collect())
}

/// `dir` 以下で、指定の拡張子のいずれかを持つファイル。ビルド出力は除く。
fn collect(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) -> Result<()> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                collect(&path, extensions, found)?;
            }
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.contains(&e)) {
            found.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Check, portable};

    #[test]
    fn names_are_read_back() {
        for check in Check::ALL {
            assert_eq!(Check::from_name(check.name()), Some(check));
        }
        assert_eq!(Check::from_name("7.3"), None);
    }

    #[test]
    fn recorded_paths_use_forward_slashes() {
        let path = std::path::Path::new("check-10.1").join("src").join("main.rs");
        assert_eq!(portable(&path), "check-10.1/src/main.rs");
    }
}
