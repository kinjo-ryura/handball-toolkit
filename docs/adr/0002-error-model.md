# 構造化エラー体系 — エラーコード + パラメータのみを返す

Status: accepted（2026-07-12。handball-project#49）

コアは文言を持たず、コードとパラメータだけを返す。OSS に特定の言語を焼き込まず、多言語化をシェルの中で閉じるため。移植で意図して設計し直したのはここだけ。
コードの全量は [`docs/ERROR_CODES.md`](../ERROR_CODES.md)。

## 決定

### 1. エラー enum は移植元の系統を写し、足すのは条件つき

severity は持たない（すべて書き込みを止める）。

case を足す条件:

- **移植した挙動の「改善」ではないこと。** ゴールデンの出力が変わるなら改善なので、足さない
- **シェルの文言を同時に用意すること。** Swift と Kotlin の写像は網羅型なので、文言を書かない限りコンパイルが通らない。ロケールの足し忘れはコンパイラでは分からず、テストが見る（ADR 0006 実装追記 2026-08-08）
- **コアは直さないこと。** 判定だけを返し、直すかはシェルが決める

ルール ID は R3–R11。R1 / R2 / R4 / R10 は欠番で、再利用しない。

**有限でない秒（NaN / ±∞）は validation で弾く**（`NonFiniteMatchClock` / `NonFiniteVideoClock`・handball-project#91）。負値の検査 `< 0.0` は NaN を通し、
そのまま保存すると export が `null` を書いて、読み戻せない JSON を成功として出す。encoder には同じ検査を置かない（守る場所を 1 つにする）。

### 2. 境界のワイヤ形式は `(scope, code, params)`

形は [`ERROR_CODES.md`](../ERROR_CODES.md) の「Wire format」。

- **`code` は安定契約。** 改名と削除は breaking change（シェルは `(scope, code)` で文言を引く）。追加は自由
- `code` は移植元の Swift の case 名のまま（camelCase）。`params` のキーも camelCase で、無ければ省く

### 3. 文言はシェルが所有する

- 文言・翻訳キー・ロケールの処理をコアに置かない。内部の用語や case 名を画面に出さないのもシェルの責任
- `.aar` は既定の文言を持つ（日本語は [`values-ja/strings.xml`](../../android/toolkit/src/main/res/values-ja/strings.xml)）。シム層の既定値で、利用側が上書きできる（ADR 0006 実装追記 2026-08-08）

### 4. blocking 契約

`validate_append` / `validate_update` / `validate_delete` が空でない列を返したら、シェルは書き込まない。`Result` でなく列で返すのは、複数の問題を一度に知らせるため。

### 5. `uniffi::Error` の `Display` は開発者診断のみ（Debug 表現を流用する）

- `uniffi::Error` は `Display` を要求するが、コアは文言を持てない。空にするとログが役に立たないので `{self:?}` を流す
- **`Display` と `detail` フィールドの中身を画面に出さない。** シェルは case で分けて、自分の文言を出す

### 6. panic 境界 — コアの panic は「到達不能」を根拠に許容し、根拠を明文化する

release は `panic = "abort"`（ADR 0004 実装順序 2）なので、**コアの panic はアプリのクラッシュになる**。

- コアの panic を `Result` に畳まない。起きないはずのことを型に載せると、シェルに意味のない分岐を強いる
- **panic を残してよいのは、到達しない根拠をコードかテストで示せるものだけ。** FFI から届くコードに `expect` / `unwrap` / `unreachable!` を足すときは、この表に行を足す

| 箇所 | 根拠 |
|---|---|
| `ffi_api.rs` `convert_sample_match` の `ids.next().expect` | 直前の `required_id_count` の検査が、不足を `InsufficientNewIds` に落とす。数える側と使う側の一致は `sample_match_exporter_tests.rs` がコーパス全件で見る |
| `ffi_api.rs` `decode_sample_fact` の `fallback.take().expect` | `decode_fact` が `new_id()` を呼ぶのは `fact_id` が None のときの 1 回だけ |
| `ffi_write.rs` `commit_sample_match_import` の `ids.next().expect` | 同上（`required_import_id_count` の検査と `sample_import_tests.rs`） |
| `ffi_support.rs` `u32::try_from(obj).expect` | 対象は phase の数と、コアが数える ID の個数。u32 を越えない |
| `write.rs` の `unreachable!`（`plays_to_convert`） | 積むのは `Play` / `Possession` だけで、`single_anchor_mut` が `None` を返すのは `Control` だけ |
| `sample_match_encoder.rs` の `expect` 3 か所 | derive `Serialize` の plain struct なので失敗しない。有限でない f64 も Err ではなく `null` になる |
| （wasm）`lib.rs` `build_match_view` の `ids.next().expect` | `convert_sample_match` と同じ。境目は `wasm_binding_tests.rs` の `insufficient_ids_boundary` |
| （wasm）`lib.rs` `build_match_view_js` の `to_string().expect` | `sample_match_encoder.rs` と同じ |

## Considered options

- **`code` を snake_case / dot 区切りにする** → 却下。移植元の case 名との対応が崩れ、変換の層がずっと要る
- **`thiserror` で `Error` と英語の `Display` を書く** → 却下。文言をコアに焼き込むことになる
- **数値コード / bitflags にする** → 却下。読めず、パラメータを持てない
