# パリティ検証戦略 — Swift 実装をオラクルとするゴールデンコーパス検証

Status: accepted（2026-07-12。handball-project#49）

移植でいちばん怖いのは、`SegmentResolver` や R3–R11 の写し間違い。移植した単体テストと、実試合の JSON を両方の実装に通して出力を比べるゴールデンの 2 つで守る。
Swift 側は凍結したので、この検証は「移植した面を変えていないこと」を見張るために残している。

コーパスの出所・期待値の形式・作り直し方は [golden の README](../../crates/handball-toolkit/tests/golden/README.md)。

## 決定

### 1. コーパス

- 公開しているサンプル試合の JSON を入力にし、期待出力と一緒に `tests/golden/` へコミットする。件数は `golden_parity_tests.rs` の assert が正（列挙の漏れに気づくため）
- **`tests/golden/local/` はコミットしない。** 公開していない試合を手元だけで照合する置き場で、無ければスキップする
- shootout・`Both` の明示・隣り合う stoppage などの端の場合は、実試合ではなく単体テストが持つ

### 2. Sample DTO V2 パーサはコアの一部（`sample_dto` モジュール）

- 位置づけは [handball-match-data の `SCHEMA.md`](https://github.com/kinjo-ryura/handball-match-data/blob/main/SCHEMA.md) の型付き実装。CLI と wasm もこれを使う
- **依存は `sample_dto` → domain 型の一方通行**（domain から `sample_dto` を参照しない）。別の crate に分けるのは「パーサ抜きで使いたい」人が現れてからで、そのときに機械的に分けられるようにするため
- 変換は ID を作らず、シェルが渡す（`new_id`）。結果には JSON のキー → 内部 ID の写像を付ける（§3 の正規化に使う）

### 3. ID の決定性 — 出力は「コーパス由来キー」で表現する

内部 ID は読み込むたびに変わるので、比べる前に JSON のキー（`factID` / `teamKey` / `playerKey`）へ直す（内部 ID → コーパスキーの逆写像）。

### 4. オラクル dump ツール（Swift 側）

- 期待出力は、オラクルと同じ package の CLI `recorder-domain-dump` で作る。5 系統（resolver / timeline / summary / scoreProgression / liveSamples）を 1 試合 1 JSON に書く
- `liveSamples` をどの位置で採るかの規則は dump 側だけが持つ。Rust は、記録された位置を再生して比べる

### 5. 比較規約

- **f64 は完全に一致すること（bit-exact）。** 計算の順序が同じなら一致するので、ずれは写し間違いのしるし。誤差を許すように変えるなら、理由をこの ADR に書く
- **`serde_json` の `float_roundtrip` を必ず有効にする。** 既定の読み方は 1 ulp ずれることがあり、正しい実装でも差分が出る

### 6. 完走判定

移植は完走している。文言レイヤのテストは移植先が無い（ADR 0002 決定 3）ので数えず、代わりに `(scope, code)` の安定を `tests/validation_wire_format_tests.rs` が見る。

## Considered options

- **期待出力をアプリの実行中に作る** → 却下。手の操作が入り、再現しない
- **ゴールデンを Swift 側のリポに置く** → 却下。比べるのは Rust のテストで、このリポだけを clone しても検証が回るほうがよい
- **プロパティベーステスト** → 見送り。オラクルにも同じ入力を流す仕組みが要る
