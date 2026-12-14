<p align="center">
  <img src="docs/chutewire.svg" alt="ChuteWire — a live desktop loop from your terminal" width="100%">
</p>

<p align="center">
  <a href="https://github.com/krazyjakee/chutewire/actions/workflows/ci.yml"><img alt="Linux CI" src="https://github.com/krazyjakee/chutewire/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-66e4c6?style=flat-square"></a>
  <a href="https://github.com/krazyjakee/frametap"><img alt="Capture by FrameTap" src="https://img.shields.io/badge/capture-FrameTap-ff9977?style=flat-square"></a>
</p>

**Give Codex a view of one Linux window.** ChuteWire is a Rust CLI that connects [FrameTap](https://github.com/krazyjakee/frametap) to Codex over MCP. Pick a window, request a screenshot, and review each proposed click or keystroke before it happens.

[Download the Linux release](https://github.com/krazyjakee/chutewire/releases/latest) · [Codex guide](docs/codex.md) · [Local protocol](docs/protocol.md)

The goal is to let you open a terminal, name a window, and steer a desktop agent by voice or text while it works. You should be able to see what it sees, interrupt any action, and close the session with a keystroke.

> [!IMPORTANT]
> **Live Skydive access is still unavailable.** ChuteWire is an independent project inspired by [OpenAI Skydive](https://openai.com/index/meet-skydive/). Codex receives individual screenshots on request. The continuous WebRTC demo runs locally with scripted actions. Neither demo requires a model or API key.

## Try it

On Debian or Ubuntu with a recent stable Rust toolchain and Cargo installed, run

```sh
sudo apt-get install -y build-essential cmake libx11-dev libxext-dev ffmpeg xvfb xauth xdotool zenity
git clone https://github.com/krazyjakee/chutewire.git
cd chutewire
cargo install --locked --path .
chutewire demo
```

The demo takes over a **disposable virtual display**. Your desktop stays untouched. FrameTap captures a blue window, a scripted peer sends a click, and the window turns green. The receiver checks that the colour change survived encoding, transport, and decoding.

```text
FrameTap · X11 320×180 → H.264 → in-memory WebRTC peer
Text → scripted move and click → X11 event → results → 12 decoded frames with verified colour change
Local demo passed. No OpenAI session or model was used.
```

## Connect Codex

With [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) installed, check the connection and verify two real screenshots on a private virtual display.

```sh
chutewire connect
chutewire connect --demo
```

**To share a window with your configured model provider**, start a session and click the window you want to share.

```sh
chutewire connect --pick
```

Try asking Codex *“Use ChuteWire’s snapshot tool. What is the selected window showing?”* ChuteWire adds an MCP server for this session only. Your global Codex settings stay unchanged.

For reviewed input, use `chutewire connect --pick --control`. Each action needs a fresh frame and your approval in a local Zenity dialog. Try this on a disposable application first. [Read about window scope and privacy](docs/codex.md).

## Work locally

| Command | What happens |
| --- | --- |
| `chutewire live` | Check the installed Codex protocol for Skydive support. Exits with an error while unavailable. |
| `chutewire doctor` | Check the X11 connection and local tools. |
| `chutewire replay < sample.jsonl` | Inspect the actions and print JSON results. Works without a display. |
| `chutewire capture WINDOW` | Write an H.264 stream to stdout at a target of 15 fps. |
| `chutewire replay --apply WINDOW < sample.jsonl` | Review each action in your terminal before sending it. |

To preview a window locally, run the following and click the window you want to share. Leave it visible and keep its size fixed during capture.

```sh
window=$(xdotool selectwindow) && chutewire capture "$window" | ffplay -loglevel error -fflags nobuffer -flags low_delay -f h264 -
```

Use **Ctrl+C** to stop. Capture can include sensitive pixels. Only send the stream to a destination you trust. For input tests, use a disposable app and read the JSON first. Some X11 applications ignore synthetic events. A successful send alone cannot confirm the app changed.

## Inside the loop

| Stage | Implementation |
| --- | --- |
| Codex | An [MCP server](src/mcp.rs) serves on-demand PNGs and optional reviewed input. |
| Capture | [FrameTap](https://github.com/krazyjakee/frametap) delivers RGBA frames through a small [C++ bridge](native/frametap.cpp). |
| Video | [Rust](src/capture.rs) pipes frames to FFmpeg with low-latency H.264 settings. No GPU required. |
| Transport | [Two WebRTC peers](src/rtc.rs) exchange video and data in memory using str0m. The demo opens no network listener. |
| Control | The [event parser](src/protocol.rs) buffers partial text, honours cancellations, and rejects unknown actions and duplicate IDs. |
| Feedback | The [integration demo](src/demo.rs) verifies the click coordinates and decodes the resulting video. |

## Where this is headed

- **Lower latency.** Measure capture-to-decode latency and publish repeatable benchmarks for integrated GPUs and CPU-only laptops.
- **Wayland.** Add portal-based window selection and PipeWire capture through FrameTap.
- **Live steering.** Add push-to-talk, an immediate stop control, and a visible indicator for every active stream.
- **Skydive.** Connect the Linux adapter to an authorised service when an interoperable interface becomes available. Verify the event format against live sessions before claiming compatibility.

[Protocol notes](docs/protocol.md) · [Contributing](CONTRIBUTING.md) · [MIT licence](LICENSE)

ChuteWire is independent of OpenAI. The included [FrameTap source subset](vendor/frametap) retains its [original MIT licence](vendor/frametap/LICENSE).
