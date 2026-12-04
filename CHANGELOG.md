# Changelog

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
