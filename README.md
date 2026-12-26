# Hifz

Install the Android app from [GitHub Releases](https://github.com/sharno/hifz/releases), or [open Hifz in your browser](https://sharno.github.io/hifz/) on iPhone, iPad and computers. Practice Quran memorization from the 604-page Madina Mushaf (Uthmani script, Hafs).

The Android app draws its UI and pages with [Rune](https://github.com/anomalyco/rune) and keeps hints and recitation tracking in Rust. A small Kotlin host connects it to the microphone, the Tilawa SDK and bookmark storage, and bundles the pages and models for offline use. The web app is written in Elm so it opens fast: it draws pages as SVG and ports the same reading rules, checked against the Rust tests. Hifz uses Tilawa's Full listener on both because it finds your place sooner than Lite. Audio stays on your device.

If you installed the original v0.1.0 Android debug build, uninstall it once before switching to the release signing key. This clears your bookmark.

## Practice

Hifz uses Arabic on Arabic-language devices and English elsewhere. Choose **Settings → العربية** or **الإعدادات → English** to change it. Hifz remembers your choice. The Qur’an text and opening words stay in Arabic. Search works in either language.

1. Choose **Surahs**, **Juz** or **Rubʿ**, or tap **Continue** to return to your saved ayah. Surahs spanning several juz appear at the start of each part. Search by name, Arabic opening words, section number or page. Enter a page number and press **Enter** to open it. Tap the surah name above the bottom buttons or use Android Back to return to the list.
2. Drag right for the next page or left for the previous page. The page follows your finger. Release a short drag to return to the current page. On shared pages, tap another surah to switch before starting.
3. Tap **Recite** to hide the text and start listening. The status names the ayah Hifz expects you to start at. A word appears once you start the next word, or when you tap **Stop**, so a half-said word never shows early. If you skip an ayah, Hifz says so and keeps the words after it hidden until you go back or stop.
4. Tap **Word**, **Line** or **Ayah** for a hint starting at the first gap, even if Hifz recognized later words. Hints appear in gold. After four quiet seconds, **Word** lights up as a nudge. Use **Show** or **Hide** to toggle the full text.
5. Hold any word of an ayah, or its hidden bar, to reset practice from the start of that ayah. The dark green bar marks the starting word. Tap **Recite** to begin. The bookmark saves the ayah, so reopening the app starts at the beginning of that ayah.
6. Tap **Stop** to review the current take. **Retry** restarts from the ayah of the first wrong or missing word. Turning a page while listening keeps listening on the new page.
7. Each page keeps what you revealed and the marks on it until the app closes. Turn back to a page to see it as you left it. **Recite** on that page continues from the first word left; on a finished page it starts over. Holding a word or choosing a place from the list starts that page over.

The first recitation loads the models. Wait for **Listening** to start. The five bars show microphone input. Before Hifz finds your place, **Low mic level** appears after two quiet seconds and clears as soon as the input rises.

**Following** means Hifz has matched your place. Once it follows you, it moves only within your ayah and the ayahs either side, so a similar phrase elsewhere on the page doesn't pull it away. **Several possible matches** means the words fit multiple passages. Keep reciting to help narrow it down. If Hifz matches another passage, it names the surah and ayah and leaves your page in place. The delay estimate compares the latest position’s audio timestamp with the time it appeared. It turns amber at one second and includes the model’s recognition delay.

Mistakes keep the page in order:

- A wrong word stays hidden on a red bar. Tap it to reveal the right word.
- A missed word or skipped ayah shows as a dashed red outline.
- An added word puts a red caret where you added it.
- A pronunciation note underlines the word. Go back and say the word again to clear it; saying it wrong again marks it again.
- In review, an amber dot marks a word you corrected yourself.

**Settings → Check recitation for** picks what Hifz marks besides wrong, missed and added words: **Words** only, **+ Letters** (vowels, letters that sound alike, shadda; the default) or **+ Tajweed** (also madd, ghunna, qalqalah and tafkheem).

During recitation, the correction message shows your newest mistake while you are within an ayah of it. A skipped ayah stays there until you go back to it. In review, it shows the first mistake. Tap a marked word or its correction message during recitation or review. A short madd can show the estimated duration and the target range in counts. A missing shadda has its own prompt. Hifz uses recognition confidence to filter corrections, and removes a flag when the model withdraws it. These are practice suggestions and can be wrong.

Recognition is fallible. A word without a warning can still be incorrect. Hifz saves your bookmark, never your audio. The microphone stops when the app goes into the background.

## Updates

The Android app asks GitHub for the latest release when it opens. When a newer one exists, the chapter list shows **Update**. Open it and tap **Install**: Hifz downloads the APK, checks it against the release's signed checksums and opens Android's install prompt. The first time, allow Hifz to install apps when Android asks. If an install fails, Settings offers the download in your browser instead.

Earlier releases also shipped iOS, macOS, Windows and Linux builds. Those stopped at 0.7.0; use the web app on those devices instead.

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

The Elm tests replay real Yā-Sīn recitations and expect the same reader state as the Rust core after every Tilawa event. After changing the practice rules in Rust, record them again. The replay tool runs Tilawa's embedded SDK with ONNX Runtime on Linux x64 or Apple Silicon:

```sh
cargo run --locked -p xtask -- clip
cargo run --locked -p xtask -- replay
cargo run --locked --release -p replay -- --record=web/tests build/replay build/generated/clip/yasin.wav full
```

## Android

The default APK targets 64-bit ARM devices running Android 8 or newer. With Nix flakes enabled, run from this directory.

```sh
nix develop -c ./gradlew assembleDebug
nix develop -c ./gradlew installDebug
```

The APK is at `build/outputs/apk/debug/Hifz-debug.apk`. The [toolchain file](rust-toolchain.toml) selects Rust 1.100.1 and the ARM64 Android target through rustup. For an Intel emulator, run `rustup target add x86_64-linux-android` and add `-Pabi=x86_64` to the Gradle command.

Without Nix, install rustup, cargo-ndk 4.1.2, curl, JDK 17, Android SDK 36, build tools 35.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` and `ANDROID_NDK_HOME` and run the Gradle wrapper directly.

The first build downloads checksum-pinned models, a reference, the page layout and the glyph archive. Hifz draws pages from a [Mushaf Glyphs](https://github.com/sharno/mushaf-glyphs) archive of the QPC V2 page fonts: 16 MB in place of 98 MB of fonts. Its outlines stay within 1 display pixel of the fonts, and each page decodes alone, so the web fetches only the pages it shows. `cargo run --locked -p xtask -- fonts` writes the original page fonts beside each page's JSON in `build/generated/fonts`, the input Mushaf Glyphs builds its archive from. The frame, surah cartouche and hizb badges are our own drawings in the style of the Madinah Mushaf, kept as path data in `book/ornaments.json`; `cargo run --locked -p xtask -- ornaments` redraws them from `tools/src/ornaments.rs`. Settings offers a Mushaf page, with the running header, page number and badges, or a frame only for larger text; tablets default to the Mushaf page and phones to larger text. Android grants Internet access at installation for the update check, and permission to install the updates it downloads. Reading and recitation work offline from first launch. Tilawa telemetry is disabled.

## Manual reader preview

On a Mac or Linux desktop, preview the same Rune reader and practice without a device. The preview has no audio, bookmark or updates.

```sh
cargo run --locked -p xtask -- assets
cargo run --locked --example reader
```

Use **⌘F** to search, **←** to advance, **→** to go back, and **Space** to start or stop reciting. **W** reveals a word, **L** reveals a line, **A** reveals an ayah and **H** toggles the page text. The same keys work on Android with a keyboard.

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

Push a version tag such as `v1.2.0`. The [release workflow](.github/workflows/release.yml) tests the app, signs the APK on a separate runner and attaches it with `SHA256SUMS` to a draft release. Manual runs produce downloadable workflow artifacts without changing releases.

Then sign and publish the draft:

```sh
cargo run --locked -p xtask -- publish v1.2.0
```

This signs `v1.2.0` and `SHA256SUMS` with the Ed25519 key at `~/.config/hifz/release-key.pk8` (or `$HIFZ_RELEASE_KEY`), uploads `SHA256SUMS.sig` and publishes the release. The app installs only APKs whose checksums carry this signature, so the key never goes to CI. Keep a backup of it. `cargo run -p xtask -- release-key` creates a new one and prints the public key for `src/update.rs`. Builds with the old key then need one browser download.

The Android version name comes from the tag with a leading `v` removed. The version code is the workflow run number plus one, reserving 1 for the original build. Keep the same workflow and signing key for updates.

The repository secrets `HIFZ_KEYSTORE` and `HIFZ_STORE_PASSWORD` hold the base64-encoded PKCS12 keystore (alias `hifz`) and its password. Keep a separate backup of both.

## Sources

- [Tanzil Quran Metadata](https://tanzil.net/docs/Quran_Metadata) supplies the 30 juz and 240 rubʿ boundaries. The offline index uses the opening words from the same reference as the verifier.

- [Tilawa for Android](https://github.com/yazinsai/tilawa/tree/main/packages/tilawa-android) 2.5.1 pairs the v3 Full listener with the v5 word verifier. The checks setting picks Tilawa's pronunciation classes. ONNX Runtime is pinned to 1.24.3 because 1.32 crashed during model loading on the ARM64 API 35 emulator.
- [Madina QPC V2 layout and fonts](https://github.com/zonetecde/mushaf-layout/tree/d826d1b6640483ae02707a050774e6b0665ffce2) provide the printed lines and calligraphy. The [glyph archive](https://github.com/sharno/hifz/releases/tag/glyphs-faithful-1) is built from those fonts by [Mushaf Glyphs](https://github.com/sharno/mushaf-glyphs) with preset `faithful`. Chapter names come from [Quran Foundation](https://api.quran.com/api/v4/chapters). The build aligns all 6,236 ayahs with the Tilawa reference derived from [Tanzil](https://tanzil.net).
- [Notices](src/main/assets/notices) include credits and third-party terms. The original font and data licenses apply to these assets.
