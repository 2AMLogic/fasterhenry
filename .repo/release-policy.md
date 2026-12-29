# FasterHenry release policy

## version-source

- read: `python3 tools/release_version.py`
- bump: `python3 tools/release_version.py "${1}"`

The workspace version, the CLI's library requirement and WASM's CLI requirement
move together. Stage `Cargo.toml`, `fasterhenry-wasm/Cargo.toml` and `Cargo.lock`
with the release notes. The helper uses Python 3.11+ or `tomli` and Cargo.
