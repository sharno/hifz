# Hifz

Before testing an app change, set the root Hifz package version in `Cargo.toml` to the next release version and refresh `Cargo.lock`. Settings uses that version to check for updates.

After completing and testing the change, always commit it, push to `main`, and publish a new GitHub release. Match the tag to the package version and include English and Arabic release notes. Verify that the release workflow attaches all six builds and `SHA256SUMS`.
