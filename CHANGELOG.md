# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Security
- Bumped `rustls-webpki` 0.103.11 → 0.103.13, clearing RUSTSEC-2026-0098,
  -0099, and -0104 (CRL parsing panic + name-constraint handling flaws in
  the transitive TLS dependency).
- Introduced opaque `Secret` wrapper (`src/utils/secret.rs`) that redacts its
  value in `Debug`/`Display` and only reveals raw bytes through an explicit
  `expose()` call at the subprocess/HTTP boundary.
- `config::read_secret` now returns `Secret` and, on Unix, refuses to read
  secret files whose mode grants group/world bits — the error prints the
  exact `chmod 600 <path>` remediation.
- `shipper init` now appends missing credential patterns
  (`*.keystore`, `*.jks`, `*.p8`, `*.p12`, `credentials.json`,
  `google-services.json`, `GoogleService-Info.plist`, `play-store-sa.json`,
  `*-service-account.json`) to an existing `.gitignore` under a
  `# shipper: credential guards` block; skipped silently when `.gitignore`
  is absent.

### Changed
- Dependencies updated: reqwest 0.13 (rustls, no OpenSSL), toml 1.0,
  jsonwebtoken 12, which 8, indicatif 0.18, console 0.16, dirs 7,
  thiserror 2. `chrono` (unmaintained advisory) replaced by `time`;
  the `number_prefix` advisory is gone, so CI no longer ignores
  RUSTSEC-2025-0119. Minimum Rust version is now 1.88.

- Store API calls now go through `stores::http::send_with_retry`, a
  bounded exponential-backoff helper (3 attempts, 500ms → 5s cap) that
  retries on network errors, `408`, `429`, and `5xx`, and maps terminal
  failures to typed `ShipperError` variants. Idempotent endpoints
  (ASC builds GET, Google OAuth token exchange, Play Store
  `create_edit`, `assign_to_track`) are wrapped; state-changing ones
  (bundle upload, edit commit, TestFlight submit) bypass retry and use
  `map_status_to_error` / `map_upload_failure` directly. Auth-class
  failures at the Google token endpoint collapse to
  `ShipperError::AuthError`.
- `ShipperError::ApiError`, `AuthError`, and `UploadFailed` are now
  live variants (no more `#[allow(dead_code)]`). Their doc comments
  describe when each fires so future call-sites pick the right shape.
- Narrowed `tokio` feature set to `macros`, `rt-multi-thread`, `process`, `time` (was `full`).
- Dropped `chrono` default features; only `clock` is enabled.
- `utils::logger::init` now reads the default level from
  `global.log_level` in `~/.shipper/config.toml`. Precedence:
  `RUST_LOG` > `--verbose` > config > `"info"`.
- Tool-lookup failures (`xcodebuild`, `xcrun`, `apksigner`/`jarsigner`)
  now return a typed `ShipperError::ToolNotFound { tool, hint }` with a
  concrete remediation string instead of an ad-hoc `anyhow!` message.
- `deploy_ios` / `deploy_android` are annotated with
  `#[tracing::instrument(name = "deploy", fields(platform, app))]` and
  emit an `info!`/`error!` line on completion with `elapsed_ms` (and
  `version`/`build`/`track` on success).
- `main` loads the global config once and threads it through
  `commands::deploy::run` / `Config::with_global`, removing a redundant
  read+parse of `~/.shipper/config.toml` on every `deploy` invocation.
- `logger::init` takes `config_level: &str` directly (the `Option` was
  dead shape — the caller always has a value, since
  `GlobalSection::log_level` has a serde default).
- `ShipperError` trimmed to variants that are either live or scheduled
  for the next two phases (`ToolNotFound`, `ApiError`, `AuthError`,
  `UploadFailed`, `BuildFailed`); speculative shapes removed.

### Removed
- Unused `base64` and `tokio-util` dependencies.
- Empty `patch_gradle_properties` Android helper and its no-op call site.
- Unused `run_command` helper in `platforms/ios.rs`.
- Unused `AppVersion::bump_patch` and `progress::failure` helpers.
- Unused `version` (marketing) parameter on `appstore::poll_build_processing`.

### Added
- **Web UI** (`shipper web`): a local browser interface with the same
  capabilities as the CLI — add projects (with a folder picker), `init`
  form pre-filled from the project, validation report, `deploy
  ios|android|all` with dry-run/verbose, live log with colours, answering
  prompts from the browser (optionally hidden), cancel (stops xcodebuild /
  Gradle too), `shipper.toml` and `~/.shipper/config.toml` editors that
  validate before saving and keep a `.bak`, key upload with `chmod 600`,
  Telegram test message, deploy history with logs and per-platform results,
  stale lock cleanup, Turkish and English. Listens on `127.0.0.1:7878`,
  every API call needs the token in `~/.shipper/web/token`, strict CSP.
  Deploys run the real CLI as a child process, so both paths share code.
  See `docs/web.md`.
- `shipper service start|stop|restart|status|install|uninstall`: run the web
  UI in the background, or at login via launchd (macOS) / systemd --user
  (Linux).
- `shipper doctor`: checks the toolchain (Xcode, CocoaPods, JDK, Android SDK,
  Node/EAS…).
- Deploy history in `~/.shipper/history/` (JSON + log), including deploys
  started from the terminal. Projects and settings of the web UI are plain
  JSON in `~/.shipper/web/` — no database.

- Automatic draft-release fallback for brand-new apps. A "draft app"
  with no published release rejects any non-draft track release with
  HTTP 400 ("Only releases with status draft may be created on draft
  app"). shipper now detects this at commit time and transparently
  re-commits the same edit as a `draft` release — no config change
  needed. Once the first rollout is published in the Play Console,
  subsequent deploys commit as `completed` as usual.
- `[android] draft` config option to force every release to status
  `draft` (bundle uploaded but not rolled out). Optional — the
  fallback above covers the common first-release case. Takes
  precedence over `rollout_fraction`.
- `stores/http.rs`: shared retry + error-mapping boundary for store
  API clients. Pure `classify_status` + `map_status_to_error` +
  `map_upload_failure` helpers with unit tests for the success /
  retry / fail classification and for the auth-vs-api-vs-upload
  routing.
- `CHANGELOG.md` (this file).
- `[dev-dependencies]`: `assert_cmd`, `predicates` (moved `tempfile` here
  from runtime deps since it is only used in `#[cfg(test)]` blocks).
- Unit tests for `AppVersion::bump_build`, plist extract/replace, Expo
  iOS/Android version round-trips, Gradle version round-trip, and
  `expand_path` / `read_secret` in `config`.
- CLI smoke tests under `tests/cli.rs` (`--version`, `--help`,
  `deploy --help`).
- GitHub Actions CI workflow (`.github/workflows/ci.yml`):
  rustfmt, clippy (`-D warnings`) and test matrix on macOS + Linux,
  `cargo-audit`, and `cargo-deny`. Uses `Swatinem/rust-cache` and a
  `concurrency` group to cancel superseded runs.
- `deny.toml` baseline configuration (permissive licenses, deny unknown
  registries, warn on duplicate versions).

### Fixed
- Deploy lock: two deploys of the same project could both acquire the lock
  (check-then-write race); now an atomic create.
- Android: a signed artifact from an earlier run was re-uploaded instead of
  the new build; it is now removed after upload.
- Android: the keystore password was passed to `keytool` on the command line
  (visible in `ps`) and the password file was world-readable; generating a
  keystore always failed with a broken pipe (`keytool -v` wrote to a closed
  stderr). The new keystore is now `chmod 600`.
- Android: APKs were uploaded to the bundles endpoint; APK path fallback
  (`app-release.apk`), Gradle Kotlin DSL (`build.gradle.kts`) support,
  `JAVA_HOME` now honoured first, Linux arm64 JDK detection, Play upload
  timeout scaled with file size (was a fixed 5 minutes).
- Android: preflight checks (gradlew, SDK, signing tools) now run before the
  version bump, so a missing tool no longer burns a build number.
- iOS: TestFlight group names were not URL-encoded; a stale `.ipa` from an
  earlier export could be uploaded; the workspace scan ignored the configured
  workspace and assumed `ios/`.
- `deploy all` failed when only one platform was configured (and bumped the
  missing one); it now deploys the configured platforms.
- `validate` reported a broken `~/.shipper/config.toml` as OK and missed
  missing key files / insecure permissions.
- Telegram: success notifications were always rejected (unescaped
  MarkdownV2 characters); the bot token could appear in error messages;
  notification failures were silent.
- `init`: values were written without TOML escaping; invalid track/build
  type were accepted; Expo scheme names were not sanitised; a commented-out
  section was treated as configured; adding iOS later did not add
  `[credentials.apple]`; Gradle `.kts` signing configs were ignored;
  `storeFile` paths were resolved against the wrong directory.

- Play Store `edits:commit` now sends an explicit `Content-Length: 0`
  header. The commit request has no body, and reqwest omits
  `Content-Length` for body-less POSTs, which Google's frontend rejected
  with `411 Length Required` — failing every Android deploy at the final
  commit step.
- `clippy::manual_split_once` in `read_mobileprovision` bundle-id parsing.
- `clippy::manual_strip` in `config::expand_path`.
- `clippy::doc_lazy_continuation` in `ensure_signing_setup` docs.
- Applied `cargo fmt` across the tree so `--check` is clean in CI.

## [0.1.0] - 2025-04-12

Initial release.
