# Hifz

An offline Android app for memorizing the Quran from the 604-page Madina Mushaf (Uthmani script, Hafs).

Download the APK from [GitHub Releases](https://github.com/sharno/hifz/releases). If you installed the original v0.1.0 debug build, uninstall it once before switching to the release signing key. This clears your bookmark.

## Practice

1. Tap the surah name to search in Arabic or English, enter a surah number, or jump to a page. Swipe right to advance a page. Hifz remembers the page and selected surah.
2. Tap **Recite** to hide the text and start listening. Practice the displayed ayahs of the selected surah. On shared pages, tap another surah to switch before starting.
3. Recognized words appear in green. Red marks show possible errors. Check the ayah and word number below the page. **Reveal Word** and **Reveal Line** show hints in gold. The eye toggles the full text.
4. Tap **Stop** to finish checking. Tap **Recite** for a new attempt. To continue, move to the next page or select the next surah.

Recognition is fallible. A word without a warning can still be incorrect. Hifz saves only the bookmark. The microphone stops when the app goes into the background.

## Build

The default APK targets 64-bit ARM devices running Android 8 or newer. With Nix flakes enabled, run from this directory.

```sh
nix develop -c ./gradlew assembleDebug
nix develop -c ./gradlew installDebug
```

The APK is at `build/outputs/apk/debug/Hifz-debug.apk`. Add `-Pabi=x86_64` for an Intel emulator. Without Nix, install JDK 17, Android SDK 36 with build tools 35.0.0, Go and Google's woff2 tools, set ANDROID_HOME and run the Gradle wrapper directly.

The first build downloads checksum-pinned models, a reference and the page archive. The app has no Internet permission and runs on first launch without a connection. Tilawa telemetry is disabled.

## Verify

```sh
nix develop -c ./gradlew testDebugUnitTest lintDebug
nix develop -c ./gradlew connectedDebugAndroidTest
```

The second command needs a connected device or emulator. It checks the pages, glyphs, surah openings, both ONNX sessions and recognition of a Yā-Sīn clip with and without ayah 3. The test recording is packaged only in the test APK.

## Releases

Publish a GitHub release or prerelease from a tag that includes the [release workflow](.github/workflows/release.yml). GitHub Actions runs the release unit tests and lint, builds for ARM64, signs the APK on a separate runner and attaches `Hifz.apk` to that release. A manual run verifies the build and signing without changing releases.

The Android version name comes from the tag with a leading `v` removed. The version code is the workflow run number plus one, reserving 1 for the original build. Keep the same workflow and signing key for updates.

The repository secrets `HIFZ_KEYSTORE` and `HIFZ_STORE_PASSWORD` hold the base64-encoded PKCS12 keystore (alias `hifz`) and its password. Keep a separate backup of both.

## Sources

- [Tilawa for Android](https://github.com/yazinsai/tilawa/tree/main/packages/tilawa-android) 2.5.1 pairs the v3 Lite listener with the v5 word verifier. Pronunciation mode is enabled. ONNX Runtime is pinned to 1.24.3 because 1.32 crashed during model loading on the ARM64 API 35 emulator.
- [Madina QPC V2 layout and fonts](https://github.com/zonetecde/mushaf-layout/tree/d826d1b6640483ae02707a050774e6b0665ffce2) provide the printed lines and calligraphy. Chapter names come from [Quran Foundation](https://api.quran.com/api/v4/chapters). The build aligns all 6,236 ayahs with the Tilawa reference derived from [Tanzil](https://tanzil.net).
- [Notices](src/main/assets/notices) include credits and third-party terms. The original font and data licenses apply to these assets.
