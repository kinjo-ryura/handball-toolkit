# CLAUDE.md

## リポジトリ概要

ハンドボール試合データのツールキット（Rust workspace）。[HandballRecorder](https://github.com/kinjo-ryura/HandballRecorder) のドメイン層（Swift の純粋計算）の移植で、単一のコアを iOS / Android / Web (wasm) / CLI へ届ける。crate の構成・各ターゲットのビルド・開発環境は README。

- 設計の正典は `docs/adr/`。**各 ADR の「実装追記」が実装の現況を持つ**
- [`docs/PORTING.md`](docs/PORTING.md) は移植の完了記録（現在地の台帳ではない）。進行中の作業は GitHub Issues が正
- ドキュメントとコードコメントは日本語。**例外は [`docs/ERROR_CODES.md`](docs/ERROR_CODES.md) だけ**（外部シェル実装者向けの参照表なので英語）

## 変更の出し方（main は保護されている）

**main へ直接 push できない**（ruleset `protect-main`: PR 必須 + CI の `check` 必須・bypass なし）。docs 1 行でもブランチを切る（prefix は `feat/` `fix/` `ci/` `docs/`）。

- **push 前に `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` を通す**（CI の `check` と同じ）
- **自分たちの PR（Dependabot も含む）は `gh pr merge <N> -R kinjo-ryura/handball-toolkit --auto --merge` で予約する。** fork からの PR は人が merge する
- **このリポを submodule に持つ側の pointer は、merge 後の main を指す**（PR ブランチの commit を指さない）。push 順は toolkit が先

## 触る前に — 壊すと高くつくもの

### 設計不変条件（コアに入れてよいもの / いけないもの）

コードと ADR はこの番号で指す。説明は README「設計不変条件」。

1. **状態を所有しない stateless コア** — DB ハンドル・保存実体・UI 状態を持たない。repository を保持する long-lived object を作らない。永続化の発火（注入された repository を await する薄い関数）だけを feature `uniffi` の境界層に持てる（ADR 0005）
2. **決定性** — `now()` / UUID 生成 / 乱数をコアにも wasm crate にも置かない。timestamp と ID はシェルが発行して渡す
3. **エラーは構造化** — コード + パラメータだけを返し、ユーザー向け文言をコアに焼き込まない。移植元の `DomainValidationMessage` をそのまま写さない（意図的な再設計）
4. **境界は粗い粒度** — 細かい getter の応酬ではなく「fact 列 in → projection out」の同期バッチを保つ

- **シムに探索やドメイン規則を書かない。** 許されるのは「self のみ / ループ・再帰・探索なし / ドメイン規則を含まない」ものだけ（ADR 0004 決定 4）

### エラーコード

**エラー case を追加・改名したら [`docs/ERROR_CODES.md`](docs/ERROR_CODES.md) の表と、Android の文言 2 ロケール（`values/` と `values-ja/`）も直す**（code は安定契約 — ADR 0002）。`DomainValidationMessagesTest` が 3 箇所を集合で比べるので、期待する件数をテストへ書き写さない。表の 1 列目の `` `code` `` と見出し末尾の `(N)` の書式を崩さない。

### ビルドの環境

- **flake.nix に Nix の clang / apple-sdk を入れない。NDK clang も PATH に出さない。** ホストのリンクは Xcode CLT の `/usr/bin/cc` に任せている（rust-overlay の propagation を空にしている `overrideAttrs` を外さない）
- **`wasm-bindgen` crate と `wasm-bindgen-cli` は版を完全に一致させる。** 上げるときは Cargo.toml と flake の両方を同時に変える

### Android（`.aar`）

配布の形と決定の理由は ADR 0006、リリースの切り方は README「リリース」、サンプルの落とし穴は [`examples/android/README.md`](examples/android/README.md)。

- **FFI 公開面（`ffi_api` / `ffi_support`）か `.aar` 同梱物を変えたら、その PR を merge した後に次の版を切る。** 版を切ったら `examples/android/app/build.gradle.kts` の `.aar` の参照も直す
- **エラー型のフィールドに `message` という名前を使わない**（Kotlin で `Throwable.message` と衝突する。Swift では露見しない。`detail` に統一）
- **consumer ProGuard ルール（`android/toolkit/consumer-rules.pro`）を消さない**（サンプルは minify しないので、消しても露見しない）
- **依存を増減したら `android/toolkit/build.gradle.kts` / README / `examples/android/app/build.gradle.kts` の 3 箇所を揃える。** README には今の版を書かない（CI の `scripts/check_readme_versions.py` が落とす）
- `android/toolkit/src/generated/kotlin/` は `scripts/build_aar.sh` が毎回作り直す。手で書くのはシムと文言リソースだけ

## 移植のオラクル（Swift 実装）とパリティ検証

**オラクルは凍結済みで、「Swift が真実の仕様」は移植面にだけ当てはまる。** 取り違えると、Rust で独自に進めた挙動を「オラクルと不一致だから」と巻き戻してしまう。

- **移植面**（特に `SegmentResolver` と validation R3–R9）は、挙動を「改善」せず一致させる。ゴールデン（`crates/handball-toolkit/tests/golden/`）がそれを固定している。迷ったら凍結オラクルを読む（HandballRecorder の tag `oracle-dump-final` の `Packages/RecorderDomain/`。出所は `tests/golden/README.md`）
- **移植の完走後に Rust へ足した挙動は、Rust 実装と該当 ADR の「実装追記」が正**で、オラクルとの不一致は退行ではない:
  記録オフセットのクランプ（phase 境界 / stoppage を越えない）・非有限 anchor の validation・試合全体の coverage 検査・サンプル試合 import の atomic 化・`can_record_free_note` が `Playing` のみ true・`LiveMatchProjection::build_timer_mode` / `build_highlight_mode`
