# Android 配布境界 — 実機 `.so` ビルド経路と Kotlin バインディングの確定範囲

Status: accepted（2026-07-26。handball-project#106）

Android へは、prebuilt の `.aar`（生成 Kotlin + シム + 文言 + `.so`）を GitHub Release で配る。使う側に Rust / Nix / NDK を求めない。
ここに書くのは、ビルドと配布の経路の決まり。型と関数は ADR 0001、公開の方式は ADR 0004。

## 決定

### 1. NDK / SDK はこの repo の flake ではなくホスト環境が提供する

- 合わせて約 11 GiB あり、ほかのプロジェクトでも使うので、リポごとに抱えない
- ホストに求めるのは環境変数だけ: `ANDROID_HOME`（Gradle が読む）と `ANDROID_NDK_ROOT`（`.so` を作るときだけ）
- 代償: このリポだけでは Android のビルドを再現できない。ほかのターゲットは、どちらも無くてもビルドできる

### 2. クロスリンカは devShell の環境変数で渡す — `.cargo/config.toml` に直書きしない

- `.cargo/config.toml` の `linker` は環境変数を展開しない。直書きすると（安定した symlink を挟んでも）、個人の環境のパスが git に入る
- **NDK の clang を PATH に出さない。** ホストのリンクは Xcode CLT の `/usr/bin/cc` に任せているので、クロスリンカはフルパスで名指しする
- リンカの API レベルは 24（minSdk と揃える）

### 3. `crate-type` に `cdylib` を追加（staticlib と共存）

Kotlin のバインディングは、JNA が実行時に `.so` を `dlopen` する。`crate-type` はターゲットごとに変えられないので、iOS やホストのビルドでも `.dylib` ができるが、XCFramework に入るのは staticlib だけ。

### 4. `panic = "abort"` を Android スライスでも維持する

- コアの panic は起きてはいけないバグ（ADR 0002 決定 6）で、Kotlin の例外にすると握りつぶせてしまう。iOS と同じプロファイルのほうが、挙動も揃う
- **`.so` を strip しない。** abort では、シンボルが残っているかどうかで、落ちた場所を調べられるかが決まる
- 見直すきっかけ: panic の診断が実際に苦しくなったとき。`inherits = "release"` と `panic = "unwind"` を持つ `[profile.release-android]` を足し、ビルドで `--profile` を渡せばよい。`.so` は 157 KiB（12.4%）増える

### 5. 対応 ABI は `arm64-v8a` 単独で開始する

Apple Silicon のエミュレータも実機も arm64-v8a なので、1 つで足りる。ほかの ABI は必要になってから足す。

### 6. `package_name` は `io.github.kinjoryura.handballtoolkit`

既定の `uniffi.handball_toolkit` は、ほかの uniffi ライブラリと同じ名前空間に入る。Maven の座標（`io.github.kinjo-ryura:handball-toolkit`）から、Java のパッケージ名に使えないハイフンを除いた。

### 7. phase の自動補完は、Android のために境界へ足さない

ADR 0005 実装順序 3 でコアに入ったので、Kotlin のシェルは補完のロジックを書かずに済む。

## 実装追記

実装して分かったこと。コードのコメントが日付で指しているので、日付を残してある。

### Kotlin のバインディング（2026-07-28）

- **エラー型のフィールドに `message` という名前を使わない。** uniffi の Kotlin は、エラー型を `kotlin.Exception` の sealed class にするので、`Throwable.message` とぶつかって生成コードがコンパイルできない。
  Swift では enum になるので気づけない。`detail` に統一する
- エラー型の名前は Kotlin で変わる（`CoreWriteError` → `CoreWriteException`）
- async の foreign trait は、`suspend fun` を持つ `interface` になる。呼び出しは生成コードが `GlobalScope.launch` で行い、捕まえるのは `kotlin.Exception` まで。
  **`Error` は素通りするので、シェルの実装が構造化エラーに写す**
- **1 回の呼び出しが iOS より桁違いに重い**: JNA のマーシャリングで 20〜50 µs、fact 列を渡すと 1 件につき約 10 µs（エミュレータの release ビルド）。
  描画のたびに fact の件数ぶん参照する形（ADR 0004 決定 5）は成り立たない。tick ごとの粗い呼び出し 1 本にまとめるか、`allSegments()` を 1 回引いて使い回す

### ビルドの環境（2026-07-28）

- **minSdk は 24**（NDK リンカの API レベルと揃える）。生成 Kotlin の API に `java.time.Instant` が出るので、API 26 未満では core library desugaring が要る
- Gradle は flake が出す。SDK と違って小さく、版をリポで決めたいため

### `.aar` の配布（2026-08-02）

- **core library desugaring の設定は、使う側のアプリにも要る。** ライブラリで有効にしても伝わらない
- **`.aar` のファイルは依存の情報を運ばない**（運ぶのは Maven の POM）。JNA と kotlinx-coroutines の 2 行は、使う側が自分で書く
- **consumer ProGuard ルールを `.aar` から外さない。** JNA は reflection でクラスとフィールドを引くので、使う側が R8 で縮めると実行時に壊れる。このリポのサンプルは縮めないので、外しても気づけない
- **Maven Central は採らなかった。** 使う側が 1 行で済む唯一の形だが、名前空間の所有確認と GPG 署名が要り、鍵の管理がずっと続く。**実際に使う人が現れたら Maven Central へ格上げする**（一度組んだ publish の設定は git の履歴にある）
- JitPack は却下した。ビルダーが Linux で、`aarch64-darwin` 固定の flake と別のビルド経路をもう 1 本抱えることになる

### シムと文言（2026-08-08）

- シムに書いてよいものは ADR 0004 決定 4 と同じ
- **null を返すアクセサには `OrNull` を付ける**（`matchClockOrNull`）。sealed subclass が同じ名前の non-null のメンバを持つので、揃えると、受け手の静的な型によって戻り値の型が変わる
- 「新規作成」の `TeamOption` の識別子はシムが作る（ADR 0005 決定 2 追記）
- 文言は、使う側のアプリが同じ name の string を宣言すれば上書きされる。**リソースの name には `handball_toolkit_` を付ける**（使う側のアプリの名前空間に混ざる）
- 文言の抜けは、既定のロケールはコンパイラ（網羅の `when`）が、ほかのロケールと case の取り違えは `DomainValidationMessagesTest` が見る
- APK の大きさは clean ビルドで測る。インクリメンタルなビルドでは、同じ中身でも 2 MB ほど膨らむことがある

### CI に載せるもの（2026-08-09）

- シムの単体テストは、NDK も端末も使わずに回せる。生成 Kotlin はターゲットに依存しないので、ホストの `.dylib` から作れる（決定 3）
- `.so` を含む `.aar` の組み立ては CI に載せない。壊れれば、リリースのときの `build_aar.sh` で必ず分かる。見直すきっかけ: リリースが月に 1 回以上になるか、ABI を足したとき
- サンプルの端末での実行も載せない（エミュレータの起動が重い）。見直すきっかけ: サンプルが外から参照され始めたとき

### Gradle 9 / AGP 9（2026-09-21）

- **flake では `pkgs.gradle_9` を名指しする。** nixpkgs の無印の `gradle` は 8.x のままで、AGP の求める版に届かない
- **`wasm-bindgen-cli` も版付きの属性で名指しする。** 名指ししないと、nixpkgs を上げたときに `Cargo.toml` の `=` と食い違い、wasm の生成が落ちる
- AGP 9 は built-in Kotlin を使う。モジュールに `org.jetbrains.kotlin.android` を apply するとエラーになるので、ルートに `apply false` で置き、Kotlin の版を決めるのにだけ使う
- **`android/toolkit` の `sourceSets` はブロックの形で書く。** プロパティとして引くと `ClassCastException` で落ちる（`build.gradle.kts` のコメント）
- サンプルは CI でビルドだけする。AGP・Gradle・KSP の組み合わせ、`.aar` の API とのずれ、版の直し忘れは、ここでしか見つからない
