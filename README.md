# handball-toolkit

ハンドボール試合データのツールキット。fact スキーマ + スコア / タイムライン導出（projections）+ validation を提供する Rust crate 群。

試合は **fact のログ**として保存される — ゴールが決まった、phase が始まった、時計が止まった。それ以外のすべて（スコア、タイムライン、選手別スタッツ、UI が今どの操作を出してよいか）は、そのログから純粋関数で**導出**する。コアが持つのは、その導出と、「その fact を保存してよいか」を判定するルールだけ。

単一のコアを iOS / Android / Web / CLI へ届ける。[handball-match-data](https://github.com/kinjo-ryura/handball-match-data) が配信するスキーマの型付き実装であり、[HandballRecorder](https://github.com/kinjo-ryura/HandballRecorder) を動かしているコアでもある。

## 設計不変条件

シェル（このコアの上に載るアプリ）を書くなら、これが同意する契約になる。

1. **コアは状態を持たない。** DB ハンドルも UI 状態も持たない。fact 列を受け取り、導出値を返す。保存するのはシェル
2. **コアは決定的。** `now()` を呼ばず、UUID も作らない。時刻や ID が要る操作では、**呼び出し側が作って渡す**
3. **エラーは構造化され、文章を持たない。** 返すのはコードとパラメータだけで、文言はシェルが持つ → [docs/ERROR_CODES.md](docs/ERROR_CODES.md)
4. **境界は粗い粒度。** fact 列 in → projection out を 1 往復で行う。呼び出すたびに FFI / JNI / wasm の境界を越えるため

## 使い方

```toml
[dependencies]
handball-toolkit = { git = "https://github.com/kinjo-ryura/handball-toolkit" }
```

crates.io には公開していない。

### 書き込む前に検証する

validation は、見つかった問題を**全部並べたリスト**で返す。空でなければ書き込まない契約。

```rust
use handball_toolkit::validators;

let issues = validators::validate_fact_log(&facts, &match_);
if !issues.is_empty() {
    // 各 issue は (scope, code, params)。文言は自前の表から引く → docs/ERROR_CODES.md
    return Err(issues);
}
```

1 件の書き込みの前には `validate_append` / `validate_update` / `validate_delete` を使う。

### 表示するものを導出する

```rust
use handball_toolkit::projection::{SummaryProjection, TimelineProjection};

let timeline = TimelineProjection::build(&match_, &facts);
let summary = SummaryProjection::build_with_timeline(&match_, &timeline);
```

timeline を 1 度組んで渡し回すと、segment の解決を繰り返さずに済む。`LiveMatchProjection` は、記録中に「いま何ができるか」を答える。

### 入力契約

**fact 列は、永続化順に並べてから渡すこと。** 並んでいなくてもエラーにはならず、**黙って誤った結果を返す**。

```rust
use handball_toolkit::persistence_order;

persistence_order::sort_by_persistence_order(&mut facts);
```

### シェルが供給するもの

| シェルが供給する | 理由 |
|---|---|
| 時刻 | コアは時計を読まない |
| UUID | コアは作らない。`*_required_id_count` に必要な数を尋ね、その数だけ作って渡す |
| 永続化 | コアは書き込みを計画し、シェルが実装した repository を呼ぶ |
| 画面に出す文言すべて | コアが返すのはコードであって文章ではない |

## ターゲット

### Web (wasm)

配信 JSON から、ブラウザの中で projection を組み立てる。サーバーは要らない。

```bash
./scripts/build_wasm.sh   # → target/wasm/: .wasm + ES module の JS グルー + .d.ts
```

```js
import init, { requiredIdCount, buildMatchView } from './handball_toolkit_wasm.js';
await init();

const json = await (await fetch('.../matches/foo.json')).text();
// コアは UUID を作らないので、シェルが先に作って渡す
const ids = Array.from({ length: requiredIdCount(json) }, () => crypto.randomUUID());
const view = JSON.parse(buildMatchView('foo', json, ids));
// view = { match, homeTeam, awayTeam, players, summary, timeline }
```

失敗は例外で返り、`message` に構造化エラーの JSON が載る。

### iOS / macOS

```bash
./scripts/build_xcframework.sh   # → target/xcframework/: XCFramework + 生成 Swift API 層
./scripts/ios_poc/run.sh         # 境界の smoke をシミュレータの中で実行
```

XCFramework に入るのはバイナリと C モジュール。生成された Swift の API 層は、使う側がソースとして一緒にコンパイルする。

### Android

**使う側に Rust / Nix / NDK は要らない。** [Releases](https://github.com/kinjo-ryura/handball-toolkit/releases) から prebuilt `.aar` をダウンロードし、アプリの `app/libs/` に置く。

```kotlin
android {
    // minSdk が 26 未満なら要る（生成 Kotlin の API に java.time.Instant が出るため）
    compileOptions { isCoreLibraryDesugaringEnabled = true }
}

dependencies {
    implementation(files("libs/handball-toolkit-<版>.aar"))

    // .aar のファイルは依存の情報を運ばないので、この 2 つは使う側で宣言する
    implementation("net.java.dev.jna:jna:<版>@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:<版>")

    // minSdk が 26 未満のとき
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:<版>")
}
```

**依存の `<版>` は、使う Release のタグの [`android/toolkit/build.gradle.kts`](android/toolkit/build.gradle.kts) の `dependencies` から写す。** この README に今の版は書かない（写した版は上げるたびに古くなるので、CI の `scripts/check_readme_versions.py` が落とす）。

ABI は `arm64-v8a` だけ。R8 の keep ルールは `.aar` に入っているので、書かなくてよい。

シェルの書き方は [`examples/android/`](examples/android/) が参照実装。

#### シム — 生成型に付く自明なアクセサ

`when` を 1 回書けば済む導出値は、コアを呼ばずに `.aar` の中のシムが返す（[ADR 0004](docs/adr/0004-ios-full-boundary.md) 決定 4）:

```kotlin
val clock = anchor.matchClockOrNull          // when (anchor) { … } を書かずに済む
val rate = teamSummaryLine.scoringRate       // 試投 0 なら null
```

#### 文言リソース — validation / write エラーの既定文言

`.aar` は、エラーの文言の既定値を en / ja で持っている:

```kotlin
val message = issue.userMessage(context)     // DomainValidationIssue → title / body

try { … } catch (e: CoreWriteException) {    // ValidationFailed は issue 側の文言を使う
    show(e.userMessage(context))
}
```

**文言を替えるときは、アプリの `strings.xml` に同じ name を宣言する**（リソースのマージはアプリが優先する）。name は `handball_toolkit_<scope>_<code>_title` / `_body`（`code` は snake_case）:

```xml
<string name="handball_toolkit_fact_negative_match_clock_title">時間が不正です</string>
```

`CoreWriteException` の `detail` は**開発者向けの診断文字列なので、画面に出さない**。

#### 同梱される OSS ライセンス一覧（利用側の表示義務）

`.aar` の `assets/handball_toolkit/third-party-licenses.json` に、Rust コアがリンクする OSS のライセンス一覧が入っている。

**この `.aar` を組み込んだアプリを配る人が、エンドユーザーへの表示義務を負う。** 同梱しているのは表示の材料で、表示そのものではない。

- 届け方は問われない（アプリの中の画面・同梱テキスト・サポートサイトなど）。エンドユーザーがたどり着ける形にする
- **一覧から項目を間引かない。** MIT が何件にも分かれるのは、crate ごとに著作権表示が違うため
- **`sourceUrl` も表示する。** MPL-2.0 §3.2 の「ソースの入手方法の告知」をこれが担う
- **JNA / kotlinx-coroutines / desugar_jdk_libs は入っていない。** 使う側が宣言する依存なので、表示も別に用意する

#### 配布物をビルドする

```bash
./scripts/build_aar.sh   # → target/aar/handball-toolkit-<version>.aar
```

Android の SDK と NDK は flake に入っていない（[ADR 0006](docs/adr/0006-android-distribution.md) 決定 1）。ホストに用意し、`ANDROID_HOME` と `ANDROID_NDK_ROOT` を設定してから devShell に入る。無くても、ほかのターゲットはビルドできる。

#### バージョンの対応関係

版の持ち主は、コア crate の `version`（`Cargo.toml` の `[workspace.package]`）。上げるときは、次の 3 つを同じ PR で直す。

| ファイル | 直し忘れると |
|---|---|
| `Cargo.toml` の `version` | — |
| `android/toolkit/build.gradle.kts` の `toolkitVersion` | `build_aar.sh` が止まる |
| `examples/android/app/build.gradle.kts` の `.aar` の参照 | CI が落ちる |

`.aar` のファイル名は `handball-toolkit-<version>.aar`、git のタグと Release は `v<version>`。

#### リリース

GitHub Release に `.aar` を添付して配る。

```bash
./scripts/build_aar.sh
gh release create v<version> target/aar/handball-toolkit-<version>.aar \
  --title "v<version>" --notes "..."
```

- **次のどちらかを変えて merge したら、そのまま次の版を切る**: ① FFI 公開面（`ffi_api` / `ffi_support` / `ffi_write` の関数と型）② `.aar` に入るもの（生成 Kotlin / シム / 文言 / ライセンス JSON / `.so`）。
  放っておくと、Release と main が黙ってずれる
- **変更履歴は Release notes が正**で、CHANGELOG は置かない。その版で ① と ② がどう変わったかを、Issue の番号と一緒に並べる
- Maven Central には出していない。使う人が現れたら格上げする（[ADR 0006](docs/adr/0006-android-distribution.md) 実装追記）

### CLI

配信されている試合 JSON を、コアの validators で検証する。

```bash
# 配信データのルートをまとめて（一覧と本体の突き合わせも見る）
cargo run -p handball-toolkit-cli -- validate path/to/match-data

# 1 ファイルだけ。--json で機械が読める出力
cargo run -p handball-toolkit-cli -- validate --json path/to/match.json
```

- exit code は `0` = error なし（warning だけなら 0）/ `1` = error あり / `2` = 使い方・パスの誤り。severity は CLI だけの概念で、コアのエラーは持たない
- ルートの形は 2 つ読む: 一覧を `matches/index.json` に置く形と、root 直下の `index.json` に置く形
- [handball-match-data](https://github.com/kinjo-ryura/handball-match-data) の CI は、**このリポの main** をビルドして走らせる。配信中のデータが引っかかる規則を足すと、向こうの CI が赤くなる

## 開発

前提: Nix / direnv / Xcode Command Line Tools。flake は `aarch64-darwin` 固定なので、Apple Silicon が要る。

```bash
direnv allow        # 初回だけ。direnv を使わないなら nix develop
cargo test
cargo clippy
cargo fmt
```

リンクは Nix の clang ではなく、Command Line Tools の `/usr/bin/cc` に任せている（理由は `flake.nix` のコメント）。

このコアは Swift 実装の移植で、移植した面が変わっていないことを、実試合の JSON を両方に通した結果との比較で確かめている（[ADR 0003](docs/adr/0003-parity-verification.md)）。

## ドキュメント

| ドキュメント | 内容 |
|---|---|
| [docs/ERROR_CODES.md](docs/ERROR_CODES.md) | 全エラーコードとパラメータ・意味（**英語**。シェルを書く人向けの参照表） |
| [docs/adr/](docs/adr/) | 設計判断と、守る約束 |
| [SECURITY.md](SECURITY.md) | 脆弱性の報告先（公開 Issue に書かない） |

ドキュメントとコードコメントは日本語で書く（`docs/ERROR_CODES.md` だけ英語）。Issue / PR はどちらの言語でも歓迎。

## ライセンス

MIT。[LICENSE](LICENSE) を参照。

### 依存の OSS ライセンス表示（配布物を作る人向け）

配布バイナリ（iOS の staticlib / Android の `.so` / Web の `.wasm`）には MIT / MPL-2.0 / Unicode-3.0 の OSS がリンクされる。**バイナリを配る側には、ライセンス本文と著作権表示を受け取る人へ届ける義務がある**（MPL-2.0 は、ソースの入手方法の告知も）。その一覧が [`THIRD_PARTY_LICENSES.json`](THIRD_PARTY_LICENSES.json) で、シェルはこれを同梱して画面に出す。画面を持たない配布では、同じ内容の [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) へリンクすればよい。

```bash
./scripts/generate_licenses.sh           # JSON と Markdown を作る
./scripts/generate_licenses.sh --check   # 今の依存と合っているか検査（CI が実行）
```

- **手で直さない。** 依存を足したら作り直してコミットする
- 許すライセンスは [`about.toml`](about.toml) の `accepted`。**生成が落ちたときに、追記して通さない。** まず、その依存を入れてよいかを判断する
- 配布物を増やしたら、`scripts/generate_licenses.sh` の `MANIFESTS` と `about.toml` の `targets` の両方に足す。片方だけでは一覧から抜ける

JSON の形（`schemaVersion: 1`）:

- `licenses[]` — ライセンス本文。同じ本文は 1 件にまとめる
- `libraries[]` — crate の一覧。`licenseIndexes` で `licenses[]` を指す（1 つの crate が複数を指すことがある）。`sourceUrl` は crates.io のその版
- `libraries[].origin` — `"workspace"`（このリポの crate）か `"registry"`（外部）。**任意のフィールドなので、読む側は、無ければ `"registry"` と見なす。** 必須にするなら `schemaVersion` を上げる
- このリポの crate も一覧に残す。`.aar` を受け取った人にとっては third party なので、こちらの MIT 表示も要る
