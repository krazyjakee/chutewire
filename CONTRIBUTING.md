# Contributing

Start with the Linux dependencies in the [quick start](README.md#try-it). These checks include the Xvfb video test.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --include-ignored
```

For protocol changes, include a small synthetic JSONL example and cover cancellation or malformed input. For capture changes, describe the display server, pixel format and window dimensions. Keep any real desktop recordings, account credentials and private session logs out of issues and pull requests.

The FrameTap subset under `vendor/` tracks the [upstream project](https://github.com/krazyjakee/frametap). Make capture library fixes upstream and record the updated commit in [the protocol notes](docs/protocol.md).
