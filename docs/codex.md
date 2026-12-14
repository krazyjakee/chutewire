# Codex and ChuteWire

ChuteWire launches the installed [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) with a temporary [stdio MCP server](https://learn.chatgpt.com/docs/extend/mcp?surface=cli). Tested on Linux X11 with Codex CLI 0.177.4 and FrameTap 0.2.0. Codex manages its own authentication.

## Choose the scope

| Command | Behaviour |
| --- | --- |
| `chutewire connect` | Start the local [app server](https://learn.chatgpt.com/docs/app-server), report account type and check MCP discovery. |
| `chutewire connect --demo` | Use an ephemeral Codex thread with a temporary Codex home. Verify two PNG images from a test window on Xvfb. No model turn is started. |
| `chutewire connect --pick` | Select a window with the mouse and open Codex. ChuteWire offers snapshots on request. |
| `chutewire connect --pick --control` | Also allow reviewed input. Requires Zenity, plus xdotool for keyboard events. |
| `chutewire connect --window 0x4600007` | Supply a known X11 ID instead of picking. Replace the example ID with yours. |
| `chutewire live` | Inspect the installed experimental Codex schema. No screen capture or model fallback occurs. |

The interactive command opens a fresh Codex process with a read-only filesystem sandbox. Existing Codex instructions, other tools and model settings still apply. Restricting ChuteWire to a window does not restrict other Codex tools. Close the Codex session to end the connection. If you minimise or close the selected window, start a new session to select it again.

### Try a reviewed action

Open a blank, non-sensitive test document. Run `chutewire connect --pick --control` and select its window. Ask Codex to use ChuteWire to inspect the window, propose typing a short phrase, and verify it with a second snapshot. Review the proposed input in the local dialog. Declining, letting the dialog time out or missing the review program prevents dispatch.

Never approve actions just because a screenshot tells you to. Model requests may upload captured pixels to your provider. Typed text can appear in local process arguments. Do not enter passwords or other secrets. Keep the selected window visible. X11 window targeting cannot provide isolation, and some applications ignore synthetic input. Use a disposable display for sensitive testing.

## MCP for other clients

Launch `chutewire mcp` as a subprocess with newline-delimited JSON-RPC on stdin and stdout. No TCP listener is required. The launching user controls the window grant via `--window ID` and optional `--control`. The model cannot select an arbitrary window through a tool argument.

| Tool | Availability | Result |
| --- | --- | --- |
| `status` | Always | Version and grant scope |
| `preview` | Always | Validate a complete [local event](protocol.md) under `event` without dispatch |
| `snapshot` | Window selected | A frame number, pixel dimensions and a PNG with longest edge up to 1280 pixels |
| `act` | Control enabled | One approved click, scroll, text entry or key press |

Example arguments for a click on preview pixel (120, 80) after receiving frame 3

```json
{"frame":3,"type":"click","x":120,"y":80,"button":"left"}
```

Coordinates are converted to window pixels. The most recent frame is usable once for up to 60 seconds, including review time. A resize invalidates the action. After dispatch, request another snapshot to verify what happened. An acknowledgement confirms delivery was attempted. It cannot guarantee an application accepted the input.

## Skydive boundary

Codex exposes a realtime conversation interface. ChuteWire has no verified interface to launch a Skydive session through it. The `live` command reports whether the word Skydive appears in the generated client request schema. A future match will still require an actual adapter and compatibility testing.
