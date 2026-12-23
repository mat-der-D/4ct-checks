//! 計算機検査11.2（第11章11.6節「木の照合と電荷0以下の証明」、命題11.36、定理11.37）。
//!
//! [`generate`] は Steinberger の資料と公開された選択ファイルから、各次数の基盤の木と
//! 詳細の木を作る。[`checker`] は木のファイルを読み込み、計算機検査の項目(1)〜(4)を
//! 確かめる。検査は生成側の計算に依存しない。どちらも [`tree`] の類型と木のバイナリ形式、
//! [`inputs`] の入力を使う。

pub mod checker;
pub mod generate;
pub mod inputs;
pub mod integer;
pub mod tree;
