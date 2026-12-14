# Codex and ChuteWire

ChuteWire launches the installed [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) with a temporary [stdio MCP server](https://learn.chatgpt.com/docs/extend/mcp?surface=cli). Tested on Linux X11 with Codex CLI 0.177.4 and FrameTap 0.2.0. Codex manages its own authentication.

## Account isolation

Run `chutewire auth login` once and select your Business workspace in the browser. Run `chutewire auth status` to check it or `chutewire auth logout` to sign out of that profile. A normal `codex` command keeps using its original account.

ChuteWire gives its Codex child processes a separate [Codex home](https://learn.chatgpt.com/docs/config-file/config-advanced) at `~/.local/share/chutewire/codex` with mode 0700. Codex uses its [file credential store](https://learn.chatgpt.com/docs/auth). Treat this directory as private. The login persists across launches. Signing out leaves local settings and session files in place.

Before opening a window, ChuteWire checks the plan and workspace ID with `account/read`. It rejects personal plans, API keys and missing workspace IDs. Interactive launches use `forced_chatgpt_workspace_id` for the verified workspace and run without a shared daemon. The check confirms a Business plan only. It cannot establish Premium seat assignment or Skydive access.

Running `chutewire mcp` inside an existing Codex session leaves that session's billing account unchanged. To keep window work on Business, launch it with `chutewire connect --pick`. The local WebRTC simulation and the snapshot demo do not need either account.

## Choose the scope

| Command | Behaviour |
| --- | --- |
| `chutewire connect` | Start the local [app server](https://learn.chatgpt.com/docs/app-server), verify Business sign-in and check MCP discovery. |
| `chutewire connect --demo` | Use an ephemeral Codex thread with a temporary Codex home. Verify two PNG images from a test window on Xvfb. No model turn is started. |
| `chutewire connect --pick` | Select a window with the mouse and open Codex. ChuteWire offers snapshots on request. |
| `chutewire connect --pick --control` | Also allow reviewed input. Requires Zenity, plus xdotool for keyboard events. |
| `chutewire connect --window 0x4600007` | Supply a known X11 ID instead of picking. Replace the example ID with yours. |
| `chutewire simulate --window ID [--control]` | Start a local WebRTC simulation with an X11 sharing panel. |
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

## Local sharing panel

Use a visible disposable X11 window, ideally below the top 76 pixels of the display. From a source checkout, run

```sh
cargo run --locked -- simulate --window "$(xdotool selectwindow)"
```

The panel appears at the top left before capture begins. Check that it shows the target's X11 ID and **view only**. The scripted receiver holds one encoded frame in memory. It cannot send input in this mode. Click **STOP** and check that the panel disappears and the terminal prints the frame count.

Repeat with `--control` at the end of the command. The peer requests a single move and left click at the centre of the selected window. Check the coordinates. The following checks each use a fresh run.

- Click **Decline** or wait 40 seconds. The terminal should report a declined result and the target should receive no click.
- Click **STOP** during the review. The session should end without sending the input. Hiding the panel, closing the target or changing its size also ends sharing.
- In a disposable application only, click **Send once**. Verify the effect in the target. The session continues streaming until stopped. Some applications ignore X11 synthetic events.

Do not use a sensitive window. X11 clients on the same display can interfere with each other. The panel applies to `simulate` only. Interactive Codex still uses the snapshot and Zenity review flow above.

## Skydive readiness checklist

**14 December 2026 · Live test blocked before capture.** [OpenAI’s setup guide](https://learn.chatgpt.com/docs/features/skydive) describes a gradual rollout in ChatGPT for macOS. We verified a Business Premium seat and found no Linux session interface to test. ChuteWire did not request a session grant or send any frames to Skydive.

| Check | Result |
| --- | --- |
| Codex CLI 0.177.4 and 0.178.0-alpha.7 | Neither experimental app-server schema contained a Skydive entry. The stable CLI advertises `thread/realtime/start` for conversation. The [`realtime_frames_local` flag](https://github.com/openai/codex/blob/main/codex-rs/features/src/lib.rs) concerns local thread history. |
| ChuteWire `fc01918` on Linux | All 18 tests passed with `cargo test --locked -- --include-ignored`. The local Xvfb simulation covered 11 scenarios, including approval, refusal, cancellation, stale input and peer loss. |
| Video and snapshots | The local WebRTC demo verified a colour change across 12 decoded frames. The Codex MCP demo verified two 320 × 180 PNGs without a model turn. |

Check the active plan in the intended client before starting a metered test. The browser and Codex CLI can use different workspaces. The schema check runs locally and cannot establish which features a workspace has received.

Run `chutewire doctor` or `chutewire live` after a Codex upgrade. Both inspect request method names in the experimental app-server schema. A failed check means the schema could not be generated or understood. A candidate means a method name contains “skydive”, which still requires contract review. Neither command starts a session. The `live` command exits unsuccessfully in all three cases, including when no method is found.

### Before adding a service adapter

- [ ] Identify an authorised Linux client interface and record its version, supported plans, regions and account permissions.
- [ ] Verify how to obtain, refresh, revoke and close a session grant without logging credentials. Check refusal, timeout and cancellation behaviour.
- [ ] Confirm the signalling exchange, connection establishment, supported codecs, video dimensions, timing and data channel negotiation. Confirm that a single-window grant can be honoured.
- [ ] Verify [event assumptions](protocol.md#simulation-contract) using synthetic examples. Check frame identity, coordinates, cancellation, result ordering and how the service handles declined input.
- [ ] Verify the local stop control remains usable during setup, review and network loss. Check that disconnect closes the remote session and releases local resources.

### First authorised smoke test

Keep the service disabled by default while testing. With explicit user consent, share a synthetic window on a disposable display. Confirm the first frame arrives. Decline one request, cancel a second, then approve one centre click from a fresh frame. Verify the visible change in a subsequent frame. Stop during a pending review, check for late input and confirm capture, signalling and session teardown. Repeat with a forced disconnect.

Record only client and interface versions, test dimensions, timings, pass/fail results and sanitised error categories. Keep grants, raw signalling, private logs and recordings out of CI and issues. Enable `live` and describe the tested compatibility only after the contract checks, opt-in smoke test and teardown checks pass on a supported configuration.
