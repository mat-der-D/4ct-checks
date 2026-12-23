//! このリポジトリ内の複数のプログラムで共有するコード。
//!
//! - [`evidence`] — `.local/` の用意済み入力ファイルのパス、SHA-256 ハッシュと照合用の値。
//! - [`json`] — オブジェクト内のキーの重複をエラーにする JSON の読み込み。
//! - [`plane`] — 時計回りの巡回順序から求める各面の巡回列（定義7.35）。
//! - [`rules`] — 8.3節と付録Bの放電規則ごとに1件のレコードを持つ規則データ
//!   （スキーマ3）と、定義10.11の83個の符号付き規則。

#[cfg(not(target_pointer_width = "64"))]
compile_error!("the programs of this repository require a 64-bit target");

pub mod evidence;
pub mod json;
pub mod plane;
pub mod rules;

/// どのプログラムも失敗時はエラーメッセージを返す。
pub type Result<T, E = String> = std::result::Result<T, E>;

/// `condition` が成り立たなければ `Err(message)` を返す。
pub fn require(condition: bool, message: impl FnOnce() -> String) -> Result<()> {
    if condition { Ok(()) } else { Err(message()) }
}
