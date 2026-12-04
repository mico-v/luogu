# Changelog

## [0.3.1] - 2026-12-04

### Added
- Shared resumable single/training/contest downloads, per-problem completeness manifests, per-item collection checkpoints, and `--retry-failed`.
- Configurable finite transient HTTP retries with exponential backoff and Retry-After support.
- `config get/set/unset/edit`, argv-based editor configuration, `open`, `fetch --edit`, offline `doctor`, and local/collection `status`.
- Separate custom test management (`testcase add/list/remove`) and explicit source reset with confirmation and backups.
- Current-directory problem inference (including collection symlinks), Python/Rust judging, test selection, exact comparison, fail-fast, failed-test reruns, sequential debounced watch, and Ctrl-C cleanup.
- Bounded compiler execution and a conservative C++ content/dependency/compiler/environment-aware compile cache with a preprocessor validation probe. Custom compiler/link flags and Rust builds bypass caching.
- Versioned JSON output for commands, JSON errors on stderr, meaningful exit codes, and generated Bash/Zsh/Fish/PowerShell completions in release archives.
- Safe read-only web dashboard with text-only metadata rendering, search/status filters, statement/result details, local collection progress, request errors, and a bounded HTTP worker pool.

### Fixed
- Release tooling explicitly decodes CLI completions and metadata as UTF-8 on Windows; Unicode archive regression tests run on all CI platforms.
- Fetch refresh/force never overwrites existing solution source; modified legacy/generated data is backed up before refresh. Custom tests are never touched by downloads.
- Existing incomplete directories no longer falsely count as successful downloads; complete problems skip networking and repair metadata indexes. Partial collection failures exit with code 3.
- Problem metadata read/merge/write and history appends are protected by cross-process locks. History filters normalize problem IDs/URLs and apply before limits.
- Partial selected-test passes are distinguished from full local suite passes; local results are never represented as online acceptance.
- Unix process-group cleanup and best-effort Windows process-tree cleanup apply to both compilers and solutions. Exact comparison uses bytes, including invalid UTF-8 output.

### Migration
- Existing workspaces/configs/history remain readable. The first refresh creates a `.luogu-problem.json` manifest and preserves source; edited legacy samples are timestamp-backed-up.
- Custom tests live in `.luogu-tests`; move personally maintained tests there with `testcase add`. `--force` refreshes generated files only; source reset is an explicit separate command.
- Rust 1.89+ is required. `source` accepts C++/Python/Rust filenames, and internal `.luogu*` testcase directories are reserved.

## [0.3.0] - 2026-12-04

- Tag only: publication was blocked by Windows completion-script encoding. No public Release was created; use 0.3.1.

## [0.2.0] - 2026-12-04

### Added
- Global default workspace, ancestor project discovery, explicit `--workspace` / `--config`, and environment-variable overrides.
- `config init`, `config show`, `config check`, and `config path` commands.
- Layered network, C++ judge, and local web server configuration with strict field/path validation.
- Offline CLI integration tests, cross-platform CI, and tag-driven Linux/macOS/Windows release archives with SHA-256 checksums.

### Changed
- Workspace paths no longer depend on the directory from which the CLI is invoked.
- HTTP clients reuse connection pools across batch downloads.
- Configuration is loaded and validated once per invocation; inspection and queries no longer create configuration files implicitly.
- Existing `judge_cpp.json` and `testcases.directory` remain compatible; modern project settings take precedence.
- Metadata snapshots use atomic replacement; history queries retain only the requested number of records in memory.

### Fixed
- Local judge hangs caused by stdin not reaching EOF and stdout/stderr pipe buffers filling up.
- Invalid judge timeouts, unsafe testcase filenames, and problem IDs escaping the problem root.
- `--force` no longer recursively deletes real directories when replacing collection links.
- Added bounded solution output, child-process cleanup on timeout, Windows executable suffixes, and HTTP read/write timeouts.

### Migration
- Automatic creation of `luogu_config.json` is replaced by explicit `luogu config init`.
- Use `luogu config init --global --workspace <path>` to pin a default workspace.
- Relative directory settings resolve from the workspace; template paths resolve from their declaring config file.
- `--base-dir` remains a problem-directory-only override relative to the invocation directory; prefer `--workspace` to move all state together.
