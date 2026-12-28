# 境界 API 目録 — コアが公開する型と関数

Status: accepted（2026-07-12。handball-project#49）

公開している型と関数の一覧はコードが正。ここに書くのは、名前と型だけでは分からない意味の約束と、決めた理由。
移植元は Swift 実装 `RecorderDomain` で、凍結したオラクルとして残してある（取り出し方は [golden の README](../../crates/handball-toolkit/tests/golden/README.md)）。

## モジュール構成（ミラー表）

- **移植したモジュールは、Swift のディレクトリとファイルに 1:1 で対応させる**（`Clock/` → `clock`、`Projection/SegmentResolver.swift` → `projection::segment_resolver`）。
  オラクルとファイルどうしで見比べられるようにするため。対応する移植元は各モジュールの先頭の doc に書く
- 移植の後に足したモジュール（`write`・`sync`・`persistence_order` など）は対応を持たない
- 依存 crate は最小限にする（wasm 対応を壊さない）

## 型目録（意味の約束）

- 語: 「イベント」ではなく **fact**。「アンカー」は型名 `FactAnchor` にだけ使う（動画と試合時計を合わせる「同期点」とは別のもの）
- **`MatchClock` は試合通算の累積秒**（phase の中の秒ではない）。Stoppage の間と phase の境界では進まず、shootout の間は始まった時点の値で止まる
- `FactAnchor` は「何を基準に観測したか」。`MatchClock` はタイマーモード、`VideoClock` は動画モードとハイライト。
  **`Both` は、タイマーから動画への移行が phase と中断に書くときだけ使う**（ふだんの記録で使うと、片方から計算できる値を二重に持つ）
- phase の番号は出現順から導く。役割の名前（前半・後半など）の enum は持たない。`PlayFact` も phase を持たず、時刻から引く
- `PlayFact.team_id` は全種別で省略できる。得点のチームを必ず選ばせるのはシェルの UI
- `PhaseStart` の `end_anchor` は必ず値を持つ。動画モードでは「開始 + 規定長」の予測で入り、phase を終えるときに置き直す（ADR 0005 実装順序 11）
- `Stoppage` の `end_anchor` は、タイマーモードでは無し、動画モードでは必須。種類は `Timeout` / `Pause` の 2 つで、細かく分けない
- **`recorded_at` は保存した実時刻で、位置づけには使わない**（位置は anchor が持つ）。使うのは並び順の決め手と、移行でタイマーを止めていた場所を推定するときだけ（ADR 0005 決定 7）
- `is_home_on_left` は表示の設定だが `Match` に保存する。同期では端末ごとの値として扱う（ADR 0007 決定 2）
- `.local` の `external_id` は端末に固有の参照で、コアは中身を解釈しない。`PlayerPhoto` も保存先のキーだけを持つ
- **`ContentKind` は移植しない。** ドメインの中で使わず、要るシェルは `MatchConfiguration` の case から導ける
- **集合と写像は `BTreeSet` / `BTreeMap` にする**（`HashSet` / `HashMap` にしない）。エラーの payload とゴールデンの順序を決めるため
- ID は newtype。`Ord` はバイト順で、UUID の 16 進文字列の順（Swift の `uuidString` 昇順）と同じ。シェルが渡す新しい ID は生の `Uuid` のままで、型を付けるのはコアの入口
- **f64 は計算の順序を変えない**（ゴールデンが bit 単位で比べる — ADR 0003）。並べ替えは `total_cmp`
- domain 型の serde の形は、Swift の Codable に合わせなくてよい（配信 JSON の形は `sample_dto` が持つ）。ただし同期で運ぶ形の一部ではある（ADR 0007 決定 6）

### 日時は jiff（handball-project#838）

`handball_toolkit::timestamp` が再公開する。使い方の決まりはその doc にある。

- chrono はメンテ停止の勧告（RUSTSEC-2026-0543）が出たのでやめた。jiff は `std` を外すと `Timestamp::now()` がコンパイルの時点で存在しない
- time を選ばなかったのは、RFC 3339 の読み書きに要る `formatting` が `std` を入れ、コアで `now_utc()` が使えてしまうため
- chrono では読めて jiff では読めない形がある（小数 10 桁以上・うるう秒・西暦 9999 年より後）。配信 JSON・同期・JS の `toISOString()` はどれも出さない

## 関数目録（意味の約束）

- 状態を持たない関数にし、入力は借用、出力は所有値にする。Swift の名前空間 enum（`FactValidator` など）は、モジュールと自由関数で表す
- **projection の build は「facts 版」と「timeline 版」の 2 系統を持つ**（`build` / `build_with_timeline`）。segment の解決を 1 回で済ませるため。
  `match_` を使わない関数でも、2 系統の形を揃えるために引数を残す
- `validate_append` / `validate_update` / `validate_delete` は保存の直前に通す窓口（非空なら書かない — ADR 0002 決定 4）。
  `validate_delete` は fact 単体の検査をせず、残った列だけを見る（消える 1 件の中身は問わない）
- `RosterContext.known_player_ids` が `Some` のときだけ、名簿に無い選手への参照を検出する

### 入力契約（precondition）

- **`facts` は永続化順に並んでいる前提**: 動画秒を持つか → 時刻（動画秒、無ければ累積秒）→ phase 開始か → `recorded_at` → id。
  コアは並べ直さないので、崩れていてもエラーにならず、結果だけが間違う。規約の理由と、同じ順を実装している場所は `persistence_order` の doc が正
- 時刻と ID はシェルが作って渡す。コアは `now()` も UUID の生成も持たない

## 保存すべきセマンティクス（変えてはいけないリスト）

移植した面で「改善」してはいけない挙動。

1. **baseline rolling forward** — 各 phase の matchClock の起点は、anchor に明示があればそれ、なければ前の phase の終わりを引き継ぐ。計算は videoClock 順（記録順ではない）
2. **matchEnd の導き方は 4 通り** — ① endAnchor の matchClock が明示されていれば採る ② shootout は matchStart のまま ③ video モードは running の区間の実時間を足す ④ それ以外は matchStart
3. **shootout の degenerate clock** — matchClock は phase 全体で止まり、videoClock だけが進む。video → match は引けるが、match → video は引けない（非対称）
4. **stoppage carve** — video 軸で running / stopped に分ける。stopped の間、match 軸は動かない。start / end は phase の範囲に収める
5. **半開区間 `[start, end)` と degenerate の特例** — `start == end` のときだけ、その 1 点に一致する。phase の境界は後の phase のもの（出現順で最初に当たったもの）
6. **`resolve_video_clock` は running を優先する** — 同じ matchClock が複数の video 位置に当たるため
7. **SummaryProjection は解決できない goal を黙って除く** — phase 別の集計にだけ効く（ヘッダの合計 ≥ phase 別の和）。正常なデータでは R7 が防ぐ
8. **ScoreProgression の step-doubling** — 各 goal の時刻に前後 2 点、先頭は (0,0)、末尾は (total, 最終)、`diff = away - home`、`maxAbsDiff = max(1, …)`。regular の phase が無いか goal が 0 件なら None
9. **playerStats の並びは決定的** — Swift の `uuidString` 昇順と同じ

### 移植完了後に意図的に変えた挙動

オラクルと違っていても退行ではないもの。変えたらここに足す（足さないと、オラクルに合わせて巻き戻される）。

- **記録オフセットは phase の開始と閉じた Stoppage の終わりを越えない**（`capture_play_anchor`・handball-project#101）。越えると、動画モードでは R7 / R8 で保存が拒否されて記録が失われ、タイマーモードでは前の phase の得点になる
- **`can_record_free_note` は `Playing` のときだけ true**（handball-project#177）。オラクルは止まっている間も true を返すが、その記録は R7 / R8 が必ず拒否する。
  ゴールデンの期待値もここだけ手で直してある
- **`can_record_possession` と `build_possession_fact`**（handball-project#184）。値はほかの記録のフラグといつも同じだが、`can_record_goal` を全種別の代表として読ませないために分ける
- **`build_timer_mode` / `build_highlight_mode`**（handball-project#354）。再生位置で可否が変わらないので入力を取らない。
  ハイライトの `can_record_possession` は true（保存は通る）で、操作を出すかはシェルが決める
- **`match_clock_reading`**（handball-project#668）。phase の外でも、直前に終わった phase の終わりの値を返す。`current_match_clock` は移植面なので、外では None のまま
- **秒が有限でない anchor を拒否する**（handball-project#91・ADR 0002 決定 1）／**動画モードで重なった phase を拒否する**（`PhasesOverlap`・handball-project#626・ADR 0005 実装順序 11）
- **永続化順は動画秒を優先し、同じ時刻なら PhaseStart を先にする**（handball-project#380・#401）
- **サンプル試合の import は、並べ直してから 1 トランザクションで保存する**（handball-project#72・#83・ADR 0005 決定 7）

## 境界を広げるときの決まり

**プラットフォームの API を使わない純粋なロジックはコアへ沈め、シェルの二重実装を減らす。**

## Considered options

- **モジュールを Rust 流に組み直す** → 却下。オラクルとの 1:1 の対応が、差分のレビューとパリティ検証の追跡に効く
- **API を「JSON in → JSON out」の文字列にする** → 却下。Rust から使うとき（CLI・テスト）に型を失う。serde は境界の外側に置く
- **保存コールバック注入**（シェルの保存関数をコアに渡す）→ 一度却下し、ADR 0005 で採った
- **write-plan パターン**（検証に通ったときだけ「書き込み券」を返す）→ ADR 0005 決定 1 が、コアの中の表現として採った
