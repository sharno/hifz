# Hifz

[Open Hifz in your browser](https://sharno.github.io/hifz/) or get a native build from [GitHub Releases](https://github.com/sharno/hifz/releases). Practice Quran memorization from the 604-page Madina Mushaf (Uthmani script, Hafs).

The native apps share a [Rune](https://github.com/anomalyco/rune) UI, page renderer, hints and recitation tracking in Rust. Rust desktop, Android and Swift hosts connect Rune to the microphone, Tilawa SDK, assets and bookmark storage, and bundle the pages and models for offline use. The web app is written in Elm so it opens fast: it draws pages as SVG and ports the same reading rules, checked against the Rust tests. Hifz uses Tilawa's Full listener on every platform because it finds your place sooner than Lite. Audio stays on your device.

If you installed the original v0.1.0 Android debug build, uninstall it once before switching to the release signing key. This clears your bookmark.

## Practice

Hifz uses Arabic on Arabic-language devices and English elsewhere. Choose **Settings → العربية** or **الإعدادات → English** to change it. Hifz remembers your choice. The Qur’an text and opening words stay in Arabic. Search works in either language.

1. Choose **Surahs**, **Juz** or **Rubʿ**, or tap **Continue** to return to your saved ayah. Surahs spanning several juz appear at the start of each part. Search by name, Arabic opening words, section number or page. Enter a page number and press **Enter** to open it. Tap the surah name above the bottom buttons or use Android Back to return to the list.
2. Drag right for the next page or left for the previous page. The page follows your finger. Release a short drag to return to the current page. On shared pages, tap another surah to switch before starting.
3. Tap **Recite** to hide the text and start listening. The status names the ayah Hifz expects you to start at. A word appears once you start the next word, or when you tap **Stop**, so a half-said word never shows early. If you skip an ayah, Hifz says so and keeps the words after it hidden until you go back or stop.
4. Tap **Word**, **Line** or **Ayah** for a hint starting at the first gap, even if Hifz recognized later words. Hints appear in gold. After four quiet seconds, **Word** lights up as a nudge. Use **Show** or **Hide** to toggle the full text.
5. Hold a word or its hidden bar to reset practice from there. The dark green bar marks the starting word. Earlier words of that ayah stay visible: start reading at the ayah, which helps Hifz find you in about two seconds, then continue from memory. Tap **Recite** to begin. The bookmark saves the ayah, so reopening the app starts at the beginning of that ayah.
6. Tap **Stop** to review the current take. **Retry** restarts from the ayah of the first wrong or missing word. Turning a page or choosing a new starting word also stops the microphone and clears the previous take.

The first recitation loads the models. Wait for **Listening** to start. The five bars show microphone input. Before Hifz finds your place, **Low mic level** appears after two quiet seconds and clears as soon as the input rises.

**Following** means Hifz has matched your place. **Several possible matches** means the words fit multiple passages. Keep reciting to help narrow it down. If Hifz matches another passage, it names the surah and ayah and leaves your page in place. The delay estimate compares the latest position’s audio timestamp with the time it appeared. It turns amber at one second and includes the model’s recognition delay.

Mistakes keep the page in order:

- A wrong word stays hidden on a red bar. Tap it to reveal the right word.
- A missed word or skipped ayah shows as a dashed red outline.
- An added word puts a red caret where you added it.
- A pronunciation note underlines the word.
- In review, an amber dot marks a word you corrected yourself.

Tap a marked word or its correction message during recitation or review. A short madd can show the estimated duration and the target range in counts. A missing shadda has its own prompt. Hifz uses recognition confidence to filter corrections, and removes a flag when the model withdraws it. These are practice suggestions and can be wrong.

Recognition is fallible. A word without a warning can still be incorrect. Hifz saves your bookmark, never your audio. The microphone stops when the app goes into the background.

## Updates

The native apps ask GitHub for the latest release once at launch. When a newer one exists, the chapter list shows **Update**. Open it and tap **Install**: the app downloads its build, checks it against the release's signed checksums and puts it in place.

- **Android** shows its install prompt. The first time, allow Hifz to install apps when Android asks.
- **macOS, Windows and Linux (AppImage)** replace themselves and restart.
- **iOS** opens the download in your browser. The device package needs signing and provisioning before installation.

If an install fails, Settings offers the download in your browser instead.

The web app deploys from every push to `main`, so it has no version number. Settings shows the commit it was built from. It checks and saves verified updates in the background. Choose **Settings → Check for updates** to check manually. Tap **Apply & reload** when ready, or close all Hifz tabs and reopen the app.

## Web

Open [Hifz](https://sharno.github.io/hifz/) and choose **Settings → Install Hifz** in supported browsers. On iPhone or iPad, use **Share → Add to Home Screen** in Safari. From your second visit, a card offers the same. It never appears during recitation, and dismissing it is remembered.

Hifz shows your page first, then loads neighboring pages for swiping. After that it downloads the recitation files, about 70 MB, in the background. A thin bar at the top shows progress. With Data Saver on, the download waits until you first recite. Hifz caches pages as you read. For the full Mushaf and recitation models, choose **Settings → Offline → Download** and keep the app open until it confirms offline access. You can pause and resume. Progress and speed use uncompressed file sizes. Browser storage can be cleared or evicted, so check the offline status before traveling.

If startup stalls for 15 seconds, Hifz offers **Retry**. A slow download can still finish while you wait.

With Rust and Bun on your PATH, run the following from the repository root. Serve `build/site` over HTTPS or localhost for microphone access. The [Pages workflow](.github/workflows/pages.yml) deploys from main.

```sh
cargo run --locked -p xtask -- web
bun run --cwd web playwright install chromium firefox webkit
bun run --cwd web test
bun run --cwd web test:elm
```

The Elm tests replay real Yā-Sīn recitations and expect the same reader state as the Rust core after every Tilawa event. After changing the practice rules in Rust, record them again with the desktop runtime staged in `build/native`:

```sh
cargo run --locked -p xtask -- clip
cargo run --locked --release -p hifz-desktop --example replay -- --record=web/tests build/native build/generated/clip/yasin.wav full
```

## Windows and Linux

Windows and Linux use Rune's native window and renderer. A Rust worker captures audio with CPAL, runs both models using native ONNX Runtime and hosts Tilawa's embedded SDK in QuickJS. Both downloads include the full Mushaf and work offline.

- On Windows x64, extract the ZIP first. Keep `Hifz.exe` with the book, SDK and runtime library.
- On Linux x64, make the AppImage executable and run it. Use `./Hifz-Linux-x64.AppImage --appimage-extract-and-run` if FUSE is unavailable.

Build on the target OS with Rust, curl and tar. On Ubuntu 24.04 install `libasound2-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev`. Use the MSVC Rust toolchain on Windows.

```sh
cargo build --locked --release -p hifz-desktop
cargo run --locked -p xtask -- desktop
cp target/release/hifz-desktop build/native/Hifz
build/native/Hifz
```

On Windows copy `target/release/hifz-desktop.exe` to `build/native/Hifz.exe`. The [desktop workflow](.github/workflows/desktop.yml) runs the packaged executable on each OS, draws a Rune frame and checks a Yā-Sīn recording with and without ayah 3.

## iOS

The Swift host targets iPhone and iPad on iOS 16 or later. Use Xcode with the iOS SDK on a Mac. The device package at `build/Hifz-iOS-unsigned.ipa` requires signing and provisioning before installation. The simulator build is at `build/simulator/Hifz.app` for Apple Silicon.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo run --locked -p xtask -- ios
cargo run --locked -p xtask -- simulator
```

## macOS

With rustup and the Apple command line tools installed, run these commands from the repository root on a Mac running macOS 14 or newer.

```sh
cargo run --locked -p xtask -- macos
open build/Hifz.app
```

The build links [Tilawa for Swift](https://github.com/yazinsai/tilawa/tree/v2.5.1/packages/tilawa-swift), bundles the pages and models, and verifies recitation using a clean recording and one with a missing ayah. The app is ad hoc signed for local use. Drag it to Applications to keep it after cleaning the build directory.

Use **⌘F** to search, **←** to advance, **→** to go back, and **Space** to start or stop reciting. **W** reveals a word, **L** reveals a line, **A** reveals an ayah and **H** toggles the page text. Allow microphone access on the first recitation.

## Android

The default APK targets 64-bit ARM devices running Android 8 or newer. With Nix flakes enabled, run from this directory.

```sh
nix develop -c ./gradlew assembleDebug
nix develop -c ./gradlew installDebug
```

The APK is at `build/outputs/apk/debug/Hifz-debug.apk`. The [toolchain file](rust-toolchain.toml) selects Rust 1.100.1 and the ARM64 Android target through rustup. For an Intel emulator, run `rustup target add x86_64-linux-android` and add `-Pabi=x86_64` to the Gradle command.

Without Nix, install rustup, cargo-ndk 4.1.2, curl, JDK 17, Android SDK 36, build tools 35.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` and `ANDROID_NDK_HOME` and run the Gradle wrapper directly.

The first build downloads checksum-pinned models, a reference and the page archive. Hifz decodes each original QPC V2 WOFF2 font as its page opens. Android grants Internet access at installation for the update check, and permission to install the updates it downloads. Reading and recitation work offline from first launch. Tilawa telemetry is disabled.

## Manual reader preview

Run these commands from the repository root to preview the same Rune reader and practice manually. The preview has no audio or persistent bookmark.

```sh
cargo run --locked -p xtask -- assets
cargo run --locked --example reader
```

## Verify

```sh
nix develop -c ./gradlew prepareAssets lintRelease
nix develop -c cargo fmt --all --check
nix develop -c cargo clippy --workspace --all-targets --locked -- -D warnings
nix develop -c cargo test --workspace --locked
nix develop -c ./gradlew connectedDebugAndroidTest
```

Rust tests check the controls, hint and correction logic, all 77,433 words, glyph bounds and 114 surah openings. The last command needs a connected Android device or emulator. It checks both ONNX sessions and recognition of a Yā-Sīn clip with and without ayah 3. The test recording is packaged only in the test APK.

## Releases

Push a version tag such as `v1.2.0`. The [release workflow](.github/workflows/release.yml) tests the app, signs the APK on a separate runner and attaches the builds and `SHA256SUMS` to a draft release. Manual runs produce downloadable workflow artifacts without changing releases.

Then sign and publish the draft:

```sh
cargo run --locked -p xtask -- publish v1.2.0
```

This signs `v1.2.0` and `SHA256SUMS` with the Ed25519 key at `~/.config/hifz/release-key.pk8` (or `$HIFZ_RELEASE_KEY`), uploads `SHA256SUMS.sig` and publishes the release. The apps install only builds whose checksums carry this signature, so the key never goes to CI. Keep a backup of it. `cargo run -p xtask -- release-key` creates a new one and prints the public key for `src/update.rs`. Builds with the old key then need one browser download.

| File | Platform |
| --- | --- |
| `Hifz.apk` | Android ARM64, recommended for most phones |
| `Hifz-Windows-x64.zip` | Windows x64, unsigned |
| `Hifz-Linux-x64.AppImage` | Linux x64 |
| `Hifz-macOS.zip` | Apple Silicon and Intel, ad hoc signed, no notarization |
| `Hifz-iOS-unsigned.ipa` | iPhone and iPad, requires your signing identity |
| `Hifz-iOS-simulator.zip` | iOS Simulator on Apple Silicon |

The Android version name comes from the tag with a leading `v` removed. The version code is the workflow run number plus one, reserving 1 for the original build. Keep the same workflow and signing key for updates.

The repository secrets `HIFZ_KEYSTORE` and `HIFZ_STORE_PASSWORD` hold the base64-encoded PKCS12 keystore (alias `hifz`) and its password. Keep a separate backup of both.

## Sources

- [Tanzil Quran Metadata](https://tanzil.net/docs/Quran_Metadata) supplies the 30 juz and 240 rubʿ boundaries. The offline index uses the opening words from the same reference as the verifier.

- [Tilawa for Android](https://github.com/yazinsai/tilawa/tree/main/packages/tilawa-android) 2.5.1 pairs the v3 Full listener with the v5 word verifier. Pronunciation mode is enabled. ONNX Runtime is pinned to 1.24.3 because 1.32 crashed during model loading on the ARM64 API 35 emulator.
- [Madina QPC V2 layout and fonts](https://github.com/zonetecde/mushaf-layout/tree/d826d1b6640483ae02707a050774e6b0665ffce2) provide the printed lines and calligraphy. Chapter names come from [Quran Foundation](https://api.quran.com/api/v4/chapters). The build aligns all 6,236 ayahs with the Tilawa reference derived from [Tanzil](https://tanzil.net).
- [Notices](src/main/assets/notices) include credits and third-party terms. The original font and data licenses apply to these assets.
