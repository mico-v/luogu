# Contributing

Install Rust 1.89+ (recommended: stable) (rustfmt/clippy) and Python 3.11+ for release tooling.
C++, Python, and Rust compilers/interpreters are exercised on all CI platforms.
Local C++ tests may be skipped if g++ is absent; CI requires it.
Tests use a loopback mock server for retry behavior, never live Luogu requests.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
python3 scripts/release.py check
python3 -m unittest discover -s tests -p "test_*.py"
```

Tests are offline and isolate their config/environment in temporary directories.
Do not add live API calls to the test suite or commit cookies, personal configs,
problem downloads, build outputs, or release archives.
Windows collection symlinks require Developer Mode or symlink privileges.

## Releasing

1. Update `Cargo.toml`, regenerate `Cargo.lock`, and add a dated `CHANGELOG.md` entry.
2. Run the checks above, review the diff, commit, and push to `main`.
3. Tag that commit: `git tag -a vX.Y.Z -m 'Release vX.Y.Z'`; push the tag.
4. The Release workflow checks version/tag consistency, runs CI, and builds five
   native target archives. It verifies binary versions and generates SHA256SUMS.
5. All artifacts are uploaded to a draft before it becomes a public Release.
   Failures leave no partially published release. Rerun a failed tag workflow;
   already published releases are never overwritten automatically.

To retry manually, select the existing version **tag** for workflow_dispatch.
No personal access token or crates.io secret is required; only the publish job
has `contents: write`. Actions are pinned to commit SHAs and maintained by Dependabot.
Linux builds target glibc 2.35+; macOS binaries are not signed/notarized.
The project currently has no declared license; do not publish it to crates.io or
add a license without the owner's explicit choice.
