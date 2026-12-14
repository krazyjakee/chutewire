# Contributing

Start with the Linux dependencies in the [quick start](README.md#try-it). These checks include the Xvfb video test.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --include-ignored
```

For protocol changes, include a small synthetic JSONL example and cover cancellation or malformed input. For capture changes, describe the display server, pixel format and window dimensions. Keep any real desktop recordings, account credentials and private session logs out of issues and pull requests.

The FrameTap subset under `vendor/` tracks the [upstream project](https://github.com/krazyjakee/frametap). Make capture library fixes upstream and record the updated commit in [the protocol notes](docs/protocol.md).

To test the current FrameTap checkout before updating the pinned sources, set `FRAMETAP_DIR` to the root of the repository for the build. The default build uses only the vendored subset.

```sh
FRAMETAP_DIR=/path/to/frametap cargo test --locked -- --include-ignored
cargo run --locked -- connect --demo
```

The second command requires the Codex CLI on PATH. It exercises two snapshots on Xvfb without a model request.
