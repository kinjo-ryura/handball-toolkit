# Android サンプルシェル

handball-toolkit のコアを Android シェルから使う最小の参照実装。
**目的は「シェル契約が一目で分かること」**で、プロダクション品質のアプリを示すことではない（UI は plain View、エラー表示は素の文字列）。

## シェルが実装するもの / コアが持つもの

検証・参照整合の判定・何をどの順に保存するかの計画は、**コア**が持つ（[ADR 0005](../../docs/adr/0005-core-write-orchestration.md)）。シェルが書くのは次の 4 つ。

| シェルが書くもの | このサンプルでの場所 |
|---|---|
| DB とトランザクションの境界 | `db/`・`RoomWriteRepositories.kt` |
| 検証に使う read と、検証なしの保存（3 つの trait のメソッド全部） | `RoomWriteRepositories.kt` |
| ID / 時刻の発行 | `MainActivity.newStamp()`・`Seed.kt` |
| 画面に出す文言（コードの一覧は [docs/ERROR_CODES.md](../../docs/ERROR_CODES.md)） | `MainActivity.describe()` |

## ビルドと実行

配布された `.aar` を `app/libs/` から参照する。外の利用者と同じ経路なので、Rust も NDK も要らない。

前提:

- `nix develop`（または direnv）環境の中にいること。Gradle は flake が出す
- **`ANDROID_HOME`** が設定されていること（SDK は flake に入っていない — [ADR 0006](../../docs/adr/0006-android-distribution.md) 決定 1）
- arm64-v8a の AVD（`.so` は arm64-v8a だけ）

まず `.aar` を [Releases](https://github.com/kinjo-ryura/handball-toolkit/releases) から `app/libs/` に置き、ビルドして入れる:

```sh
# examples/android から。版は app/build.gradle.kts の files("libs/handball-toolkit-<版>.aar") から読む
ver=$(sed -n 's/.*files("libs\/handball-toolkit-\(.*\)\.aar").*/\1/p' app/build.gradle.kts)
mkdir -p app/libs
gh release download "v$ver" --pattern '*.aar' --dir app/libs

gradle :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n com.example.handballshell/.MainActivity
```

**コアを直したときは** `.aar` を作り直して差し替える（ここだけは NDK が要る）:

```sh
./scripts/build_aar.sh                                              # リポジトリルートから
ver=$(sed -n 's/^val toolkitVersion = "\(.*\)"$/\1/p' android/toolkit/build.gradle.kts)
cp "target/aar/handball-toolkit-$ver.aar" examples/android/app/libs/
```

`app/libs/` と `local.properties` はコミットしない。

**CI はこのサンプルをビルドするが、端末での動作は見ない。** 依存を上げたら、手元でも一度動かす。

### バージョンの対応関係

**依存の版は、ここにもビルド定義のコメントにも書かない**（CI の `scripts/check_readme_versions.py` が落とす）。版の持ち主はビルド定義と `flake.lock` で、ここに書くのは組み合わせの決まりだけ。

- **Gradle**: flake の `pkgs.gradle_9`（wrapper は置いていない）。AGP ごとに求める最低の版があり、足りなければ `flake.lock` の nixpkgs を上げる
- **Kotlin**: AGP の built-in Kotlin がコンパイルする。`org.jetbrains.kotlin.android` は、ルートに `apply false` で置いて版を決めるのにだけ使う（app に apply するとエラー）
- **KSP**: Kotlin と版が連動しない。AGP 9 の built-in Kotlin には 2.3.1 以上が要る
- **handball-toolkit**: コア crate の version と揃える（ずれると CI が落ちる）
- **`buildToolsVersion`**: 明示する。nix の SDK には 1 つしか入っておらず、既定の版を取りに行くと落ちる

## Android シェルを書く人向けの注意点

### 1. async foreign trait はそのまま通る。coroutine scope を渡す必要はない

コアに渡す repository は、Kotlin では `suspend fun` を持つ `interface` になる。Room の suspend DAO をそのまま使える。

- 呼び出しは、生成コードが `GlobalScope.launch` で行う。scope は渡せず、メインスレッドでは走らない
- 生成コードが捕まえるのは `kotlin.Exception` まで。**`Error` は素通りしてアプリの未捕捉例外になる**ので、実装の中で捕まえて構造化エラーに写す（`RoomWriteRepositories.kt` の `mapRepositoryFailure`）
- コア側の future が捨てられると、Kotlin の `Job` が cancel される

### 2. エラー型の診断文字列は `message` ではなく `detail`

`message` は `Throwable.message` で、中身は開発者向け。どちらも画面に出さず、case で分けて文言を引く。

### 3. minSdk 24 では core library desugaring が要る

生成 Kotlin の API に `java.time.Instant`（API 26 以降）が出る。minSdk が 26 未満なら、`isCoreLibraryDesugaringEnabled = true` と `desugar_jdk_libs` をアプリ側に書く。

### 4. 描画の中で、fact の件数ぶんコアを呼ばない

1 回の呼び出しに、fact の数によらず 20〜50 µs かかる（JNA のマーシャリング）。fact 列を渡す呼び出しは、1 件につき約 10 µs。
fact 305 件の試合で 1 件ずつ引くと、1 回の描画に約 11 ms かかってフレームが落ちる（エミュレータの release ビルドでの値）。

- tick ごとの粗い呼び出し 1 本にまとめるか、`allSegments()` で表を 1 回引いて、あとは Kotlin 側で使い回す
- **debug ビルドで測らない。** ART が `-Xcheck:jni` を有効にし、2.7 倍ほど遅く出る
