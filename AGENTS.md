# Hifz

The web app and the native apps ship separately.

- **Web:** every push to `main` deploys it through the Pages workflow. It has no version or release; Settings shows the commit it was built from. After a web-only change, commit, push to `main`, and verify the Pages workflow deployed it.
- **Native apps:** a change ships natively when it touches what they bundle: `src/` (the shared Rust core and the Android host), `book/`, `desktop/`, `macos/`, `ios/`, `Cargo.toml`, `Cargo.lock`, or native packaging in `tools/`. Before testing such a change, set the root Hifz package version in `Cargo.toml` to the next release version and refresh `Cargo.lock`. Native Settings uses that version to check for updates. After completing and testing it, commit, push to `main`, and publish a new GitHub release. Match the tag to the package version and include English and Arabic release notes. Verify that the release workflow attaches all six builds and `SHA256SUMS`.

The practice rules exist in Rust (`src/practice/`) and Elm (`web/src/Practice.elm`). Change both together, then record the replays again (see README) so the Elm tests check the new behavior.
