# Hifz

[Open Hifz in your browser](https://sharno.github.io/hifz/) or get a native build from [GitHub Releases](https://github.com/sharno/hifz/releases). Practice Quran memorization from the 604-page Madina Mushaf (Uthmani script, Hafs).

The [Rune](https://github.com/anomalyco/rune) UI, page renderer, hints and recitation tracking are shared Rust code. Android, Swift and browser hosts connect Rune to the microphone, Tilawa SDK, assets and bookmark storage. The native apps bundle the pages and models for offline use. The browser downloads pages on demand and fetches the models when you first recite. Audio stays on your device.

If you installed the original v0.1.0 Android debug build, uninstall it once before switching to the release signing key. This clears your bookmark.

## Practice

1. Choose **Surahs**, **Juz** or **Rubʿ**, or tap **Continue** to return to your saved ayah. Surahs spanning several juz appear at the start of each part. Use the bottom field to search names, Arabic opening words, section numbers or pages. Tap the reader title to return to the list. Swipe right to advance a page.
2. Tap **Recite** to hide the text and start listening. Practice the displayed ayahs of the selected surah. On shared pages, tap another surah to switch before starting.
3. Recognized words appear in green. Red marks show possible errors. Check the ayah and word number below the page. **Reveal word** and **Reveal line** show hints in gold. Use **Show** or **Hide** to toggle the full text.
4. Tap **Stop** to finish checking. Tap **Recite** for a new attempt. To continue, move to the next page or select the next surah.

The first recitation loads the models. Wait for **Listening** to start. **Following** means Hifz has matched your place. **Finding your place** means it is still searching. The small delay estimate compares the latest position’s audio timestamp with the time it appeared. It updates on new positions, turns amber at one second and includes the model’s normal recognition delay.

Recognition is fallible. A word without a warning can still be incorrect. Hifz saves your bookmark, never your audio. The microphone stops when the app goes into the background.

## Web

Open [Hifz](https://sharno.github.io/hifz/) and choose **Offline → Install Hifz** in supported browsers. On iPhone or iPad, use **Share → Add to Home Screen** in Safari.

Hifz caches pages as you read. For the full Mushaf and recitation models, choose **Offline → Download** and keep the app open until it confirms offline access. You can pause and resume. Browser storage can be cleared or evicted, so check the offline status before traveling.

With Rust, Bun and wasm-bindgen on your PATH, run the following from the repository root. Serve `build/site` over HTTPS or localhost for microphone access. The [Pages workflow](.github/workflows/pages.yml) deploys from main.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
cargo run --locked -p xtask -- web
```

## Windows and Linux

On Debian or Ubuntu x64, install the `.deb` package and open Hifz from the applications menu. For the portable archives, extract the entire folder and open `Hifz.exe` on Windows or run `./Hifz` on Linux. Keep the resources directory next to the executable. Both x64 packages include Chromium, the Rune WebAssembly reader, all pages and the Tilawa models. They work offline and keep your bookmark locally. The portable Linux build needs a graphical session and unprivileged user namespaces. Use the Debian package on Ubuntu when those namespaces are restricted.

To build both archives on Linux or macOS, install the web prerequisites above, Node.js 24, tar and zip. Run `TAG=v0.2.2 cargo run --locked -p xtask -- desktop`. The release workflow launches both packages with a simulated microphone.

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

Use **⌘F** to search, **←** to advance, **→** to go back, and **Space** to start or stop reciting. **W** reveals a word, **L** reveals a line and **H** toggles the page text. Allow microphone access on the first recitation.

## Android

The default APK targets 64-bit ARM devices running Android 8 or newer. With Nix flakes enabled, run from this directory.

```sh
nix develop -c ./gradlew assembleDebug
nix develop -c ./gradlew installDebug
```

The APK is at `build/outputs/apk/debug/Hifz-debug.apk`. The [toolchain file](rust-toolchain.toml) selects Rust 1.100.1 and the ARM64 Android target through rustup. For an Intel emulator, run `rustup target add x86_64-linux-android` and add `-Pabi=x86_64` to the Gradle command.

Without Nix, install rustup, cargo-ndk 4.1.2, curl, JDK 17, Android SDK 36, build tools 35.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` and `ANDROID_NDK_HOME` and run the Gradle wrapper directly.

The first build downloads checksum-pinned models, a reference and the page archive. Hifz decodes each original QPC V2 WOFF2 font as its page opens. The app has no Internet permission and runs on first launch without a connection. Tilawa telemetry is disabled.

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

Publish a GitHub release or prerelease from a version tag such as `v1.2.0`. The [release workflow](.github/workflows/release.yml) tests the app, signs the APK on a separate runner and attaches the builds and `SHA256SUMS`. Manual runs produce downloadable workflow artifacts without changing releases.

| File | Platform |
| --- | --- |
| `Hifz.apk` | Android ARM64, recommended for most phones |
| `Hifz-Windows-x64.zip` | Windows x64, unsigned |
| `Hifz-Linux-amd64.deb` | Debian or Ubuntu x64 |
| `Hifz-Linux-x64.tar.gz` | Portable Linux x64 |
| `Hifz-macOS.zip` | Apple Silicon and Intel, ad hoc signed, no notarization |
| `Hifz-iOS-unsigned.ipa` | iPhone and iPad, requires your signing identity |
| `Hifz-iOS-simulator.zip` | iOS Simulator on Apple Silicon |

The Android version name comes from the tag with a leading `v` removed. The version code is the workflow run number plus one, reserving 1 for the original build. Keep the same workflow and signing key for updates.

The repository secrets `HIFZ_KEYSTORE` and `HIFZ_STORE_PASSWORD` hold the base64-encoded PKCS12 keystore (alias `hifz`) and its password. Keep a separate backup of both.

## Sources

- [Tanzil Quran Metadata](https://tanzil.net/docs/Quran_Metadata) supplies the 30 juz and 240 rubʿ boundaries. The offline index uses the opening words from the same reference as the verifier.

- [Tilawa for Android](https://github.com/yazinsai/tilawa/tree/main/packages/tilawa-android) 2.5.1 pairs the v3 Lite listener with the v5 word verifier. Pronunciation mode is enabled. ONNX Runtime is pinned to 1.24.3 because 1.32 crashed during model loading on the ARM64 API 35 emulator.
- [Madina QPC V2 layout and fonts](https://github.com/zonetecde/mushaf-layout/tree/d826d1b6640483ae02707a050774e6b0665ffce2) provide the printed lines and calligraphy. Chapter names come from [Quran Foundation](https://api.quran.com/api/v4/chapters). The build aligns all 6,236 ayahs with the Tilawa reference derived from [Tanzil](https://tanzil.net).
- [Notices](src/main/assets/notices) include credits and third-party terms. The original font and data licenses apply to these assets.
