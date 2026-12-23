# 四色定理の計算機検査

『四色定理　高校数学から証明を最後まで理解する』（石川 寿雄 著、2026年12月23日 第1版）のためのリポジトリである。第12章で合格を報告した六つの計算機検査のプログラム、入力を作るプログラム、公開時の実行記録を収録している。

本書では、各検査が有限回の操作で終わることと、合格すれば所定の主張が成り立つことを証明している。プログラムの正しさの検証は本書の範囲外である。このリポジトリでは、各検査の README に記された検査項目とコードの対応をたどってプログラムを検証できる。本書に載せた件数や集計値に対応する記録も、各 README から参照できる。

## 索引

| 本書の検査番号 | 検査の内容 | 掲載箇所 | 合格を用いる結果 | 第12章の目標 | 検査のディレクトリ |
| --- | --- | --- | --- | --- | --- |
| 計算機検査 7.1 | リスト $\mathcal U$ の件数と識別番号を確かめ、各レコードの構造検査を行う。 | 7.10節「有限の検査で得られる結論」 | 系7.47 | (1) | [`check-7.1/`](check-7.1/) |
| 計算機検査 7.2 | リスト $\mathcal U$ の各レコードの可約性検査を行い、最後の候補表が空になることを確かめる。 | 7.10節「有限の検査で得られる結論」 | 系7.47 | (1) | [`check-7.2/`](check-7.2/) |
| 計算機検査 10.1 | 付録Bの42個の放電規則について、図から読み取った項目が規則データの記載と一致することを確かめる。 | 10.6節「類型の木による個数の上限」 | 補題10.1（仮定 (B)）、定理10.2、命題10.42（仮定 (1)）、命題11.35、定理11.37、系11.38 | (2) | [`check-10.1/`](check-10.1/) |
| 計算機検査 10.2 | 48個の類型の木をたどり、各末端のグループの上限を、次数区間の食い違いと配置との対応から確かめる。 | 10.6節「類型の木による個数の上限」 | 補題10.1（仮定 (B)）、定理10.2、命題10.42（仮定 (3)）、系11.38 | (2) | [`check-10.2/`](check-10.2/) |
| 計算機検査 11.1 | 規則データから得られる区間付き規則が表に過不足なく記され、各行が所定の条件を満たすことを確かめる。 | 11.5節「区間付き規則の表の作り方と検査」 | 命題11.35、定理11.37、系11.38 | (2) | [`check-11.1/`](check-11.1/) |
| 計算機検査 11.2 | ハブの次数5〜11について、基盤の木と詳細の木の各分岐と末端が所定の条件を満たすことを確かめる。 | 11.6節「木の照合と電荷0以下の証明」 | 定理11.37、系11.38 | (2) | [`check-11.2/`](check-11.2/) |

- Steinberger の付属ファイル（arXiv の **Ancillary files**）9ファイルを `prepare` に渡すと、リスト $\mathcal U$ と規則データが `.local/` に生成される。
- 付録Bの図、10.2の類型の木のデータ、11.2の木を作るための選択データは、このリポジトリに収録している。11.2の木の生成には付属ファイルの[証明書](check-11.2/README.md#証明書と選択データ)も使う。
- `run <検査>` は、`.local/` のファイルとリポジトリに収録したデータのうち、その検査に必要なものを読み込む。合格すると、記録を `.local/records/check-<検査>/` に置き、最後に `pass.json` を書き出す。収録済みの `records/` は変更しない。7.1、11.1、11.2はそれぞれ `stage4.jsonl`、`columns.json`、`tree-<d>.bin` を `.local/` に保存する。
- 先行検査と後続の検査の関係は、7.1 → 7.2・10.2・11.2、10.1 → 10.2・11.1、11.1 → 11.2 となっている。後続の検査を実行する前に、`run` は先行検査の `pass.json` を確認し、`.local/` から引き継ぐファイルの SHA-256 をその記録と照合する。
- `records/` には公開時の記録があり、検査を実行しなくても GitHub で読める。`.local/` はリポジトリに含まれず、`prepare` や `run` を実行したときに作られる。

### 本書から参照するファイル

| 本書の箇所 | 参照先 |
| --- | --- |
| 7.7節「配置1の可約性検査」 | [可約性検査](check-7.2/README.md#配置1の可約性検査)（配置1の最初の候補表と、各更新の前の候補表に収まる釣り合ったマッチング）。[記録 `configuration-1-integer.jsonl`](check-7.2/records/configuration-1-integer.jsonl) |
| 7.8節「配置の記録と隣接リスト」 | [配置のレコードの変換規則とプログラム](converters/README.md#配置のレコード) |
| 10.6節、計算機検査 10.2 の脚注4 | [48個の類型の木のデータの形式](check-10.2/README.md#choicesjson-の読み方)（各末端のグループと上限、部分集合に対する配置と頂点の対応）。[データ `choices.json`](check-10.2/data/choices.json) |
| 11.5節「区間付き規則の表の作り方と検査」の末尾 | [区間付き規則の表の生成と検査](check-11.1/README.md#データの由来)。[生成プログラムの `generate` 関数](check-11.1/src/generate.rs) |
| 11.6節「木の照合と電荷0以下の証明」、計算機検査 11.2 の直後 | 基盤の木と詳細の木の生成に使う[証明書と選択データの説明](check-11.2/README.md#証明書と選択データ)。[生成プログラムの `Rebuild::generate` メソッド](check-11.2/src/generate.rs)と[選択データ](check-11.2/choices/) |
| 第12章「四色定理の証明」の脚注1 | [索引](#索引)から各検査の実行記録へ。[実行手順](#実行手順)に入力の作り方と再実行の手順を示す。 |
| 付録A「可約性検査の効率化」の冒頭 | [可約性検査の検査項目とコードの対応](check-7.2/README.md#検査項目とコードの対応)（整数による手順と、一度候補表に収まらなかった釣り合ったマッチングを以後の更新から省く処理）。 |

## 実行手順

### 元のファイルを入手する

Steinberger の論文の [arXiv:0905.0043v3](https://arxiv.org/abs/0905.0043v3) をブラウザで開き、**Ancillary files** から次の9ファイルを手動で入手し、ファイル名を変えずに同じディレクトリに置く。SHA-256 の照合には [`converters/ancillary.sha256`](converters/ancillary.sha256) を使う。

| ファイル | SHA-256 |
| --- | --- |
| `L_42` | `a66cb6274385dcd3867365e1ec5db39ca0dbb0063e996f2d2c8595dd2b0293e2` |
| `p5_2822` | `8479ae793a83d7f143e8f1be7c9a0077399fa26a7af0562ef5f6262cea2b67a7` |
| `p6_2822` | `efc7648c3bddbc2cca0af86079cfbc7b67f1cf845929fe3ff893f754602d99f1` |
| `p7_2822` | `70d13ebcd987570b2f8bee7542a2879eba7def6c7619915d30b5251ad01cbd72` |
| `p8_2822` | `287d704938001493e6386cdcf701fed78f64fe5f13b16931dfd43d2bae7b6625` |
| `p9_2822` | `f770cad6e561f162e9bb03d00fdde938d6fb8ab60add1f718d29077781bd7899` |
| `p10_2822` | `69af13ed19c2c020efda83a9e700e77e4b265bc2b48acf882ccc050eac6b8a74` |
| `p11_2822` | `c28cce78fc983657900d424aa98e86ddff509a90430bb927631b466952f4748f` |
| `U_2822.conf` | `61768599e85a45ff9bc884de06918d99c2c08cf68a6ad1048edd5d5f6f83c74d` |

### ビルドと入力の準備

Git で取得したリポジトリのルートで実行する（以下のコマンドは POSIX シェルと記載のパスを前提としている。Windows では [Windows で実行する](#windows-で実行する)の PowerShell のコマンドを使う）。Rust と Cargo が必要である（公開時はともに 1.97.0）。プログラムのビルドには64ビット環境が必要である。初回のビルドには、[`Cargo.lock`](Cargo.lock) に記録されたクレートを取得できる crates.io への接続か、必要なクレートがそろった Cargo のキャッシュが必要になる。

```sh
cargo build --release --locked
```

`ANCILLARY_DIRECTORY` に9ファイルを置いたディレクトリを指定する。下の例ではリポジトリと同じ階層にある `ancillary/` を使う。

```sh
ANCILLARY_DIRECTORY=../ancillary
target/release/prepare "$ANCILLARY_DIRECTORY"
```

検査を一つだけ実行する場合も、`prepare` には9ファイルすべてが必要である。`prepare` は入力の SHA-256 を確認し、リスト $\mathcal U$ と規則データを `.local/` に生成する。中間ファイルを含む三つの出力は [`converters/derived.sha256`](converters/derived.sha256) と照合する。[変換の詳細と準備の記録](converters/README.md)

### 六つの検査を実行する

準備が正常に終わったら、同じシェルで次の順に実行する。

```sh
target/release/run 7.1 &&
target/release/run 10.1 &&
target/release/run 7.2 &&
target/release/run 10.2 &&
target/release/run 11.1 &&
target/release/run 11.2 --ancillary "$ANCILLARY_DIRECTORY"
```

7.2 と 11.2 は、既定では実行環境で利用できる並列数をスレッド数に使うが、`--threads N` でそれより少ないスレッド数を指定できる。

`FAIL: the runner was out of date and has been rebuilt; run it again` と表示された場合は、`run` の再ビルドが済み、検査はまだ始まっていないので、同じコマンドをもう一度実行する。

Windows では実行中の `run` を上書きできないため、`run` が古いと再ビルドは失敗し、`FAIL: cargo build failed` で始まるメッセージが出る。`cargo build --release --locked` を直接実行してから、同じコマンドをもう一度実行する。

### Windows で実行する

64ビット版 Windows でも、Rust と Cargo（`x86_64-pc-windows-msvc` の場合は Visual Studio の C++ ビルドツールも必要）があれば同じ検査を実行できる。PowerShell 7 で、リポジトリのルートから次の順に実行する。

```powershell
cargo build --release --locked
$ANCILLARY_DIRECTORY = "../ancillary"
./target/release/prepare $ANCILLARY_DIRECTORY &&
./target/release/run 7.1 &&
./target/release/run 10.1 &&
./target/release/run 7.2 &&
./target/release/run 10.2 &&
./target/release/run 11.1 &&
./target/release/run 11.2 --ancillary $ANCILLARY_DIRECTORY
```

検査は SHA-256 でファイルを照合するので、テキストファイルの改行は LF でなければならない。[`.gitattributes`](.gitattributes) により、`core.autocrlf` の設定によらず LF でチェックアウトされる。記録に載るパスは、Windows でも `/` 区切りで、実行ファイル名に `.exe` を付けない。

公開時の実測は次のとおり（Ryzen 7 5700X、Linux x86_64、Rust・Cargo 1.97.0）。ビルドはクレート取得済みかつ `target/` が空の状態から計測した。

| 手順 | 所要時間 |
| --- | ---: |
| ビルド | 約15秒 |
| `prepare` | 約0.1秒 |
| 7.1 | 約0.15秒 |
| 10.1 | 約0.1秒 |
| 7.2（16スレッド） | 約110秒 |
| 10.2 | 約0.1秒 |
| 11.1（表の生成を含む） | 約0.1秒 |
| 11.2（全次数、16スレッド、木の生成を含む） | 約37秒 |

11.2 は基盤の木と詳細の木を次数ごとに `.local/tree-<d>.bin` に保存する。全次数で約694 MB を使い、次の実行で上書きするときは一時的に最大約283 MB が追加で必要になる。

### 実行後の記録

検査に合格すると、`.local/records/check-<検査>/` の記録を置き換える。`.local/` は Git の対象外で、リポジトリに収録した公開時の `records/` は変わらない。先行検査の `pass.json` も `.local/records/` から読む。ログなどを所定の場所に置いた後で、最後に `pass.json` を書き出す。検査が不合格なら端末に `FAIL` が出て、終了ステータスは非ゼロになる。その場合に残っている記録は前回のものである。

7.2と10.2の `--sample`、11.2の `--degrees` は部分実行である。合格時の記録は `.local/records/check-<検査>/sample/` に入り、`sample.json` の `status` は `sample-pass` となる。全件の `pass.json` は更新されない。11.2では次数5〜11をすべて明示しても部分実行となり、木は通常どおり `.local/` に保存される。

### 公開時の記録と比較する

リポジトリのルートで、検査ごとに公開時の記録と手元の記録を比べる。7.1 の例を示す。

```sh
git diff --no-index check-7.1/records .local/records/check-7.1
```

部分実行をした検査では、`.local/records/check-<検査>/sample/` も差分に表示される。

Rust や Cargo のバージョン、スレッド数は、実行環境や指定によって変わる。異なるコンパイラでビルドすれば、実行ファイルの SHA-256 が変わることがある。先行検査の `pass.json` が変われば、それを参照する SHA-256 も変わる。所要時間も環境によって異なる。

### 公開する記録を更新する

リポジトリに収録した記録を作り直すときだけ、`prepare` と `run` に `--publish` を付け、六つの検査をすべて上の順に実行する。記録は各検査の `records/` と `converters/records/` に入り、先行検査の記録も `records/` から読む。部分実行には使えない。最後に `target/release/index` で `index.json` を作り直す。`pass.json` の `command` には `--publish` を含めない。

## 合格記録 pass.json

`status: "pass"` は、その実行が全件または全次数で合格したことを示す。`pass.json` には、実行とビルドのコマンド、Rust と Cargo のバージョンに加え、次の SHA-256 が記録される。

| フィールド | キーと照合対象 |
| --- | --- |
| `sources`、`executables` | リポジトリのルートからの相対パス。ソースとビルド設定、および実行したプログラム。 |
| `records` | 同じ `records/` にあるログや JSON Lines のファイル名。 |
| `inputs`、`outputs` | 入出力を指すキー。たとえば `body` はリスト $\mathcal U$、`rules` は規則データ、`choices` は10.2の類型の木のデータを指す。 |
| `prerequisites` | 先行検査の番号と、今回参照したその検査の `pass.json`。 |

先行検査の記録が必要な場合、`run` はその `status` が `pass` であることと、引き継ぐファイルの SHA-256 がその記録の `inputs` または `outputs` の値に一致することを実行前に確かめる。

[`index.json`](index.json) には公開時の合格記録と、照合に使う SHA-256 がまとめられている。公開時の状態で、ビルド後に `target/release/index --check` を実行すると、収録した記録との整合性を確認できる。

## 詳細

[`check-10.1/figures/SHA256SUMS`](check-10.1/figures/SHA256SUMS) のパスはマニフェストのあるディレクトリを基準とし、[`check-10.2/data/SHA256SUMS`](check-10.2/data/SHA256SUMS) のパスはリポジトリのルートを基準としている。`converters/` の二つのマニフェストにはファイル名だけを記しており、`ancillary.sha256` は付属ファイルを置いたディレクトリ、`derived.sha256` は `.local/` が基準になる。

### 整数の範囲

入力の整数は原則として符号付き64ビット整数の範囲で扱う。11.2の木の可変長整数は任意の大きさを扱える。検査ごとの制限は、各検査の README に示す。

## ライセンス

プログラムは [MIT ライセンス](LICENSE)、データ・記録・文書は [CC BY 4.0](LICENSE-DATA.md)。付録Bの SVG 図はライセンスの対象外で、著作権は著者が保持している。図は計算機検査 10.1 を実行して確かめる目的に限って使用できる。[図の利用条件](check-10.1/figures/NOTICE.md)
