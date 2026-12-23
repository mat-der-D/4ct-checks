# 計算機検査 7.2　可約性検査

## 検査すること

系7.47では、計算機検査 7.1 と 7.2 に合格すれば、最小反例にはリスト $\mathcal U$ のどの配置に対応する部分構造も存在しないことが示されている（第12章の目標(1)）。

7.10節「有限の検査で得られる結論」の計算機検査 7.2 では、7.1 に合格したリスト $\mathcal U$ の各レコードについて、構造検査の第4段階で記録した辺の両端の頂点番号と、環の向きに沿って並べた頂点番号の列を用い、定義7.31の可約性検査を行う。

1. 最初の候補表 $\mathcal T_0$ を作る。空なら、その配置は合格となる。
2. 定義7.29に従って候補表を更新する。空になれば合格となり、空でないまま更新前と同じ表になれば不合格となる。行が減った場合は更新を続ける。

2822件すべてで最後の候補表が空になれば、計算機検査 7.2 は合格となる。可約性検査が有限回で終わることは命題7.32、合格した配置が可約であることは定理7.30で示されている。

## 検査項目とコードの対応

公開プログラムは付録Aの整数による手順で候補表を扱う。各段階の候補の番号の集合が、定義7.31の候補表の行の型番号の集合に一致することは、第12章の脚注1が参照する系A.18で示されている。

| 本書の手順 | コード |
| --- | --- |
| 定義7.31の入力 | [`body.rs`](src/body.rs) の `read_numbered` が環の頂点の列と辺を読み込む。環の頂点を列の順に、続いて本体の頂点を番号の小さい順に並べ、0から内部の番号を振る。この番号を環の頂点の列と各辺の端点に用いる。`ring_edges` は列の末尾と先頭を結ぶ辺を $e_1$ とする（7.2.2節）。 |
| 定義7.31 (1)　最初の候補表 | [`codes.rs`](src/codes.rs) の `proper_table` が辺の色の和が0となる正規化した文字列を型番号で登録する（命題A.13、定義A.1）。[`vertex_search.rs`](src/vertex_search.rs) の `extending` と `search` が、長さ3の閉路の3頂点の色を固定して環付きグラフの適正な4彩色を調べる。[`main.rs`](src/main.rs) の `check_record` が、得られた環の辺の色の列から `codes::encode` で型番号を求め、対応する場所を候補から外す（命題A.14、命題A.4(1)）。空表での停止は `iterate` が判定する（定義A.11）。 |
| 定義7.31 (2)　候補表の更新 | [`matchings.rs`](src/matchings.rs) の `StillUsable::round` が `enumerate` と `signs` で釣り合ったマッチング（定義7.25）を命題A.16の手順で列挙する。定義A.11の固定したリストは保存せず、更新のたびに同じ順で列挙し直すので、各マッチングのビットの位置はどの更新でも同じである。`before_exchange` は、命題A.10の数の割り当てのまま全辺を色 $d$ とした場合の和に各組の2辺の項の差を加えて、最初の代表の和 $z$ を求める。`exchange_steps` は第1組以外の各組 $F$ の項の変化 $\Delta_F$ を渡す（命題A.10）。`mark` は、代表の型番号 $\lvert z\rvert$ がすべて更新前の候補の集合 $I_j$ に属するとき、`mark_for` で確認欄を決めて○に対応するビットを立てる（命題A.6、命題A.9、定義A.11(2)）。`codes::retain` が3欄すべてに○が入った場所だけを候補に残し、確認欄を空にする（定義A.11(3)と次の更新の(1)）。 |
| 定義7.31 (2)　停止 | `main.rs` の `iterate` が、空表の場合と、空でない表で行数が変わらない場合に停止する。更新で行が加わらないため、行数が同じなら文字列の集合も同じである。 |
| 計算機検査 7.2 の合格条件 | `main.rs` の `run` は入力が2822件あることを確かめ、`validate` は全件の判定と最後の候補表が空であることを確認する。 |

命題A.12に従い、`StillUsable` は、候補表に収まらなかった釣り合ったマッチングに対応する `bits` のビットを0にする。次回以降は、列挙時にそのビットを見て、候補表に収まるかどうかの判定を省く。

実装では、[`codes.rs`](src/codes.rs) の `MAX_RING` を16とし、作業用配列の大きさの上限を決めている。候補表の配列には各環のサイズ $\ell$ に応じて $N_\ell$ 個の要素を用意する（命題A.3、定義A.11）。[`main.rs`](src/main.rs) の `check_record` は、環サイズが16を超える入力を整数による手順に入る前にエラーとし、全件実行は不合格となる。[7.1 の集計](../check-7.1/records/run.log#L3)の `ring_vertices: 16` は、第4段階で得られた2822件の環付きグラフの環サイズの最大値である。

## データの由来

| ファイル | 内容と出所 |
| --- | --- |
| `.local/U_2822-body.json` | リスト $\mathcal U$。Steinberger の付属ファイル `U_2822.conf` から作る。変換は[変換プログラムの案内](../converters/README.md#配置のレコード)を参照。7.2 の実行時には、7.1 で検査したリストと同じファイルであることを照合する。 |
| `.local/stage4.jsonl` | 計算機検査 7.1 の第4段階で得た環付きグラフ。7.2 では可約性検査に `ring` と `edges` を使う。レコードの形式は [7.1 の実行記録の見方](../check-7.1/README.md#実行記録の見方)を参照。 |

入力は[ルート README の準備手順](../README.md#元のファイルを入手する)に従って作る。7.2 の検査プログラム自体は構造検査の4段階を再検査しない。

## 実行方法

入力を変換した後、リポジトリのルートで実行する。

```sh
target/release/run 7.1
target/release/run 7.2
```

公開記録を作った環境（Ryzen 7 5700X、Linux x86_64、Rust と Cargo 1.97.0）では、7.2 の全件実行に16スレッドで約110秒かかった。[実行後の記録](../README.md#実行後の記録)と[公開時の記録と比較する手順](../README.md#公開時の記録と比較する)はルート README を参照。

7.7節の例7.9（配置1）だけを調べるには、同じ準備と 7.1 の実行を済ませてから次を実行する。

```sh
target/release/run 7.2 --sample
```

合格時には `.local/records/check-7.2/sample/` に記録と `sample.json`（`status: "sample-pass"`）が書き出される。全件の記録はそのまま参照できる。

## 実行記録の見方

全件の集計を記録した `run.log` の[2行目](records/run.log#L2)が合格を示す。7.10節の2822件すべての環付きグラフで最後の候補表が空になった。これが合格条件である。

[`integer.jsonl`](records/integer.jsonl) はリスト順に1配置につき1行で判定を記録しており、[2823行目](records/integer.jsonl#L2823)に集計を載せている。各フィールドは[詳細](#integerjsonl-の読み方)を参照。

### 全件の集計

| [`run.log`](records/run.log) | 内容 |
| --- | --- |
| [1行目](records/run.log#L1) | 実行コマンド。 |
| [3行目](records/run.log#L3) | `Candidate stages` は各配置の候補表の段階数の合計（31,192）。最初の表と最後の空表を含む。 |
| [4行目](records/run.log#L4) | `Largest initial table` は最初の候補表の最大行数 1,688,660（7.10節の約169万行）。`Matching membership tests` は釣り合ったマッチングが候補表に収まるかを調べた回数の合計 17,508,634,104（同節の約175億回）。1回はマッチング1個についての判定を指す。 |

3・4行目の数値は作業量の集計である。7.10節の約29分は、4行目の回数に1回あたり0.1マイクロ秒を仮定した見積もりである。

### 配置1の可約性検査

[`configuration-1-integer.jsonl` の1行目](records/configuration-1-integer.jsonl#L1) が配置1の記録である。7.3節の31個、16個、15行は、それぞれ `proper_types`、`extending`、`remaining_colourings[0]` に入っている。同節の348通りは、表7.3の15行が表す彩色を数えた値である。表7.6の行数 `[15, 10, 8, 4, 1, 0]` と各表に収まるマッチングの個数 `[26, 15, 11, 3, 0]` は、それぞれ `remaining_colourings` と `remaining_balanced_signed_matchings` に記録されている。そのほかの判定フィールドは [integer.jsonl の読み方](#integerjsonl-の読み方)を参照。

`trace.extending` には拡張できる16個の文字列が入っている。`trace.iterations[0].old_table` で表7.3の15行を確認し、以後は `trace.iterations` の各要素を順に見る。

| 更新ごとのフィールド | 読み方 |
| --- | --- |
| `old_table` | 更新前の候補表の文字列。 |
| `usable_matchings` | その表に収まる釣り合ったマッチング。`pairs` では各組を `[環の辺番号, 環の辺番号, 符号]` で表す。辺番号は1から、符号は0が「同」、1が「異」である。 |
| `usable_matchings[].associated` | そのマッチングの各代表から得た `string`（正規化した文字列）、`value`（和 $z$）、`code`（型番号 $\lvert z\rvert$）、`marks`（その代表が○を入れる確認欄。値は下の段落のとおり）。 |
| `marks` | 更新後、`retain` の前の各候補の場所。`code` は型番号、`string` は文字列、内側の `marks` は収まったすべてのマッチングの代表が入れた○を重ねた値。 |

表7.7の文字列と確認欄は、`iterations[3].usable_matchings` の各マッチングの `associated` にある `string` と `marks` で確認できる。命題A.6と命題A.9で○が入る確認欄A・B・Cを、この記録ではそれぞれ値2・4・8のビットで表す。複数の欄に○が入るときは、それらの値を足す。配列で候補であることを示す値1は、記録の `marks` には含まれない。その更新の `marks` で3欄すべてに○が入った行（`marks: 14`）を残すと、次の要素の `old_table` が得られる。たとえば `iterations[3]` で表7.8と同じく `CBACBA` だけが残り、次の更新でこの行も消えて `trace.final_table` は `[]` になる。表7.6の「次の更新で取り除く文字列」は、更新前後の表を比べると分かる。[2行目](records/configuration-1-integer.jsonl#L2) は配置1だけの `summary` である。

## 合格記録

[`pass.json`](records/pass.json) の共通項目は、ルート README の[合格記録 `pass.json`](../README.md#合格記録-passjson)を参照。

`prerequisites["7.1"]` は実行時に参照した [7.1 の合格記録](../check-7.1/records/pass.json)の SHA-256 である。実行前にその合格記録の `status` が `pass` であることを確認し、7.2 の `inputs.body`（リスト $\mathcal U$）と `inputs.stage4`（第4段階の記録）の SHA-256 を、7.1 の `inputs.body` と `outputs.stage4` にそれぞれ照合する。7.2 は後続の検査に渡すファイルを作らないため、`outputs` は空になっている。

## 詳細

### integer.jsonl の読み方

| フィールド | 内容 |
| --- | --- |
| `record`、`id` | リスト内の位置（1から）と識別番号。`stage4.jsonl` の `position`、`identifier` に対応する。 |
| `ring_size`、`edges` | 環サイズと、環付きグラフの辺の本数。 |
| `normalized_types_total`、`storage_slots` | いずれも型番号で引く配列の要素数 $N_\ell$（命題A.3、定義A.11）。 |
| `proper_types`、`extending` | 辺の色の和が0となる正規化した文字列の数と、そのうち環付きグラフに拡張できる型の数。 |
| `updates`、`remaining_colourings` | 更新回数と、$\mathcal T_0$ から最後の候補表までの各表の行数。初項は `proper_types - extending`。 |
| `remaining_balanced_signed_matchings` | 各更新で、更新前の候補表に収まった釣り合ったマッチングの数。 |
| `balanced_signed_matchings_total` | 最初の更新で調べた釣り合ったマッチングの総数。$\mathcal T_0$ が空なら0。 |
| `verdict`、`structure` | `D-reducible` は最後の候補表が空になったことを、`structure: "passed"` は構造検査に合格した入力を受け取ったことを示す。 |

各配置について、`balanced_signed_matchings_total` に `remaining_balanced_signed_matchings` の末尾を除いた各項を足し、全配置で合計すると、`run.log` の `Matching membership tests` になる。最初の更新ではすべてを調べ、次の更新では直前の表に収まったものだけを調べるためである。

[2823行目](records/integer.jsonl#L2823) の `summary` には、入力件数 `records_read`、最後の候補表が空になった件数 `d_reducible`、処理エラー件数 `rejected`、スレッド数 `threads` が入る。
