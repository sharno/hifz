# Hifz

Hifz ships as an Android app and a web app, separately.

- **Web:** every push to `main` deploys it through the Pages workflow. It has no version or release; Settings shows the commit it was built from. After a web-only change, commit, push to `main`, and verify the Pages workflow deployed it.
- **Android:** a change ships in the APK when it touches what it bundles: `src/` (the Rust core and the Kotlin host), `book/`, `build.gradle.kts`, `Cargo.toml`, `Cargo.lock`, or asset generation in `tools/`. Changes only to `replay/` or `tools/src/web.rs` don't. Before testing such a change, set the root Hifz package version in `Cargo.toml` to the next release version and refresh `Cargo.lock`. Settings uses that version to check for updates. After completing and testing it, commit and push to `main`, then push a tag matching the package version (`v1.2.0`). The release workflow attaches the signed APK and `SHA256SUMS` to a draft release. Add English and Arabic notes to the draft (`gh release edit --notes-file`), wait for the workflow to succeed, then run `cargo run --locked -p xtask -- publish v1.2.0` to sign and publish it. Never edit a published release's files: the app refuses an APK that doesn't match the signed checksums.

The practice rules exist in Rust (`src/practice/`) and Elm (`web/src/Practice.elm`). Change both together, then record the replays again with the `replay` tool (see README) so the Elm tests check the new behavior.

Back (Android system Back, the Back gesture, Escape) goes up one screen. Each screen names its parent in `Screen::parent` (`src/ui.rs`); only the main menu is the root, where Back leaves the app. A new screen must name its parent there.
