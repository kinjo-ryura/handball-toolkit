# ゴールデンコーパス — Swift 実装をオラクルとするパリティ検証データ

ADR 0003 のゴールデンコーパス。`inputs/` は配信リポ handball-match-data の実試合 JSON のコピー、
`expected/` は Swift 実装（RecorderDomain）の projection 出力を正規化した期待値。

> ⚠️ **`inputs/` は handball-match-data の配信データと byte 同一の複製**で、実名の選手データを含む。
> **選手データを消す・仮名化する判断をしたら、両方を直すこと**（handball-project#284）。
> 配信側の検査は、配信データだけを見る。

## 出所（provenance）

| 項目 | 値 |
|---|---|
| オラクル（RecorderDomain） | HandballRecorder **main** `b7cf57e861a9100ee3f721c8c477e2aae062c3f8` |
| dump ツール | HandballRecorder の tag `oracle-dump-final` の `recorder-domain-dump`（Package: `Packages/RecorderDomain`） |
| 入力コーパス | handball-sample-matches `d64d8d5f7b8ec947fae1640a5f6b0fa40900e369` |
| 同じ入力の今の置き場 | handball-match-data `28339445804fab4a4f5e26d0eecc75152051e3ac`（`matches/`・`highlights/`） |

> ℹ️ **この表のハッシュと tag は「出所の記録」で、辿るためのリンクではない。** 期待値をどの実装から作ったかを
> 決めるための値なので、**解決できないからといって消さないこと**（handball-project#284）。

- **オラクルは凍結済み。** 移植元は Rust コアに差し替えられて main から消えたので、期待値を作り直すのは、入力を変えたときだけ
- **配信データの直しを `inputs/` に写すとき、projection に現れない項目（`displayName`・`match.date`・`note`）だけなら、dump し直さなくてよい**
- **期待値をオラクルから手で変えた箇所が 1 つある**（handball-project#177）: `.video` の matches の `liveSamples[].availableActions.canRecordFreeNote` は、`canRecordGoal` と同じ値にしてある。
  オラクルは時計が止まっている間も true を返すので、**dump し直したら、この箇所を同じように直す**（理由は ADR 0001「移植完了後に意図的に変えた挙動」）

期待値を作り直すとき:

```bash
# HandballRecorder の checkout で。main を汚さずに取り出す
git worktree add /tmp/oracle oracle-dump-final
cd /tmp/oracle/Packages/RecorderDomain
swift run recorder-domain-dump --out <出力先>/matches    <handball-match-data>/matches/<入力の slug>.json
swift run recorder-domain-dump --out <出力先>/highlights <handball-match-data>/highlights/<入力の slug>.json
cd - && git worktree remove /tmp/oracle
```

## 期待値の形式（正規化の規約）

1 入力 1 出力で、5 系統を 1 つの JSON に持つ（形は `golden_parity_tests.rs` の `Golden`）。

- **ID はコーパス由来キー**: fact は `factID`（UUID は小文字）、チームは `teamKey`、選手は `playerKey`
- **`summary.playerStats` は playerKey の昇順**（ASCII バイト順）。Swift の中の順（uuidString 昇順）は実行のたびに変わるので、比べるときは Rust 側も並べ直す
- **nil はキーごと省く**
- 比べるのは文字列ではなく **JSON の構造**（f64 は parse した後に bit-exact — ADR 0003 §5）
- **`liveSamples` は、採った video 位置（`videoElapsedSeconds`。キーが無ければ再生位置なし）も記録している。** Rust はこの位置を再生するだけで、採る規則を持たない。
  規則（dump ツール側）: nil + 各 segment の start / 中点 / end の直前（`.nextDown`）/ end + 全 phase の外（前 / 間 / 後）。負の値は除き、昇順で重複なし

## 構成

```
inputs/
  matches/     — フル試合: `.video`（動画から手記録）
                 + `.timer` 2 件（JHA 公式ランニングスコア PDF 由来）
  highlights/  — ハイライト（.videoHighlight）
expected/      — 対応する期待出力（同じ構成）
```

## ローカル `.timer` コーパス（`local/` — gitignore 済み）

公開していない `.timer` の試合は、`local/inputs/<group>/*.json` と `local/expected/<group>/*.json` に置く。コミットしない（ADR 0003 §1）。
パリティテスト（`local_timer_corpus_matches_oracle_if_present`）が拾って照合し、無ければスキップする。期待値は、上の「出所」の手順で `local/inputs/` の JSON を渡して作る。

## 比較実行側の前提（重要）

serde_json の **`float_roundtrip` feature を必須**とする（dev-dependencies で有効化済み）。既定の float パースは 1 ulp ずれることがあり、
入力と期待値の両方がずれて、正しい実装でも差分が出る（ADR 0003 §5）。
