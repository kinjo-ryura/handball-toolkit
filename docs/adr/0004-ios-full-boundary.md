# iOS シェル向け FFI 本境界 — ドメイン全型の UniFFI 公開

Status: accepted（2026-07-18。handball-project#56）

iOS アプリのドメイン層を Rust コアに差し替えるための境界。呼び出し側のコードをなるべく変えずに済むよう、ドメインの型をそのまま Swift へ見せる。

## 決定

### 1. 境界形状 — 全型 UniFFI 化

ADR 0001 の型を UniFFI の record / enum で、関数を `#[uniffi::export]` で出す。JSON の文字列を渡す境界にはしない。コアの型がそのまま契約になる。

### 2. sample_dto も境界に含める — DTO の変換は双方向とも Rust

- **export の出力は、移植元の Swift 実装とバイト単位で一致させる**（`tests/golden/export/` が固定する）: UUID は大文字・日時は秒未満を切り捨て・整数値の double は `.0` を省く・nil はキーごと省く。配信ファイルの形を変えないため
- **ID は callback ではなく、シェルが先に作った `Vec<Uuid>` で受ける。** 必要な数はコアが数え（`*_required_id_count`）、足りなければ `InsufficientNewIds` で拒否する。消費の順番をシェルに漏らさないため
- import の突き合わせと保存もコアが持つ（ADR 0005 決定 2）

### 3. 型の写像方式 — コア crate に feature-gate した uniffi derive

- コアの feature `uniffi`（既定は off）の下で、型に derive を付ける。型の定義は 1 か所のままで、wasm / CLI の依存に uniffi が入らない
- **export 関数もコアに置き、uniffi の namespace は 1 つにする。** 複数の namespace が同じ `module_name` を共有すると、生成した Swift・ヘッダ・modulemap を上書きし合う。
  ffi crate は、ライブラリの形にすることと bindgen だけを受け持つ

### 4. メソッド持ち型の扱い — 「データは record、繊細なロジックは object、自明なアクセサはシム」

**シムに書いてよいのは、次の 3 つを全部満たすものだけ**:

1. 入力は self だけ（ほかの fact・segment・列全体を見ない）
2. ループ・再帰・探索が無い（case の場合分け・フィールドの取り出し・四則演算まで）
3. ドメイン規則を含まない（半開区間・優先順位・丸め・閾値のような「仕様として決めた」もの）

目安は「型の定義を見れば、テストなしで正しいとレビューできるもの」。`FactAnchor.matchClock` は通り、`segment(forVideoElapsed:)` は通らない。
**シムには最小限の単体テストを付ける**（case の取り違えは、Rust 側のテストでは見つからない）。

### 5. ホットパス設計 — object ハンドル方式

再生中の tick と描画の中の参照は、fact 列を送り直さず、`SegmentResolver` のハンドルとスカラーだけを渡す。
object は変わらない導出結果へのハンドルで、fact が変わったらシェルが作り直す（コアは状態を持たない）。

- **ハンドルが軽いのは、単体で渡すときだけ。** record に同居させると、同じ record のほかのフィールドも毎回運ばれる
- **tick で呼ぶ関数に `TimelineProjection` を渡さない**（fact 列が毎回境界を渡る。handball-project#167）
- Android では 1 回の呼び出しが桁違いに重く、この形のままでは使えない（ADR 0006 実装追記 2026-07-28）

### 6. ID・時刻・コレクションの写像

| コア | FFI | Swift |
|---|---|---|
| `Uuid` と ID の newtype | custom type（String） | `UUID` |
| `jiff::Timestamp` | `SystemTime`（uniffi 上の名前は `UtcDateTime`） | `Date` |
| `BTreeSet<PlayerId>` | 並べた `Vec<Uuid>` | シムで `Set<UUID>` |
| `usize` | custom type（`u32`） | `Int` |

`usize` を `Int` にするのは `uniffi.toml` の写像で行う。Swift の extension は、同じ名前の stored property を別の型で覆えない。

### 7. validation / エラーの公開

`DomainValidationIssue` と `validate_*` をそのまま出す。文言はシム層が持つ（ADR 0002 決定 3）。

### 8. Swift パッケージ構成 — モジュール名は `HandballToolkit` に統一

- アプリの内部コアではなく「試合データのツールキット」として配るので、Swift の名前空間もそれに合わせる
- **生成した Swift とシムは利用側のリポにコミットし、XCFramework はコミットしない**（バイナリが git の履歴に積もる）。XCFramework は `scripts/build_xcframework.sh` で作る

### 9. Kotlin（handball-project#59）との関係

型と関数の公開は、そのまま Kotlin のバインディングに使う。Android に固有のことは ADR 0006。

## 実装順序

コードのコメントが指す番号。

2. **release プロファイル**: LTO（fat）+ `codegen-units = 1` + `panic = "abort"`。実測は下の「実装追記」

## 実装追記

- **release プロファイルの実測**（シミュレータ向けの smoke バイナリ）: 既定 4.42 MB → LTO + codegen-units=1 で 3.97 MB → `panic = "abort"` も足して 3.76 MB。
  `opt-level = "s"` / `"z"` は LTO と併せると逆に増える（約 5 MB）。`strip` は staticlib に効かない
- **`panic = "abort"` の代償**: uniffi の `catch_unwind` が効かず、throws の関数でもコアの panic はアプリのクラッシュになる（残してよい panic は ADR 0002 決定 6）
- **doc コメントを変えただけでも FFI のチェックサムは動く。** 生成したバインディングとバイナリを一緒に作り直さないと、起動時に `apiChecksumMismatch` で落ちる
- **object を持つ record は、Swift で `Equatable` を失う**（`TimelineProjection`）
- 日時の crate を chrono から jiff に替えても（理由は ADR 0001「日時は jiff」）、uniffi 上の名前は `UtcDateTime` のままにした。変えると、生成されるバインディングの型名が変わる

## Considered options

- **JSON 境界のまま広げる** → 却下。型を失い、tick のたびに fact 列を丸ごと文字列にする
- **DTO の変換を Swift に残す** → 却下。純粋なロジックで、シェルごとの二重実装になる
- **ミラー型 + `From` 変換を ffi crate に置く** → 却下。約 30 型の写しができ、型を変えるたびに 3 か所を直すことになる
- **コアが無条件に uniffi へ依存する** → 却下。wasm / CLI に要らない依存が入る
- **材料化テーブル方式**（segment の表を渡し、引く処理をシムに書く）→ iOS では却下。半開区間と running 優先（ADR 0001 セマンティクス 5・6）をシムで書き直すことになり、
  ハンドル越しの数 µs と引き換えにする価値が無い。Android では重さが実測されたので、表を 1 回引く形を認める（[examples/android](../../examples/android/README.md)）
- **モジュール名を `RecorderDomain` のままにする** → 却下。import の書き換えは減るが、名前の食い違いがずっと残る
- **XCFramework をコミットする / ビルドのたびに作る** → 却下。前者は履歴が太り、後者は iOS の開発に毎回 Rust のビルドを払わせる
