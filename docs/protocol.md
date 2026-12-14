# Local event format

See the [Mac client inspection](skydive.md) for the signalling paths, native data channel configuration and differences from the local simulation.

ChuteWire reads one JSON object per line. It writes a result object to stdout and a human-readable preview to stderr. The event names and command stages were informed by static inspection of the Skydive client shipped with ChatGPT for Mac 26.1212.21740. The JSON layouts, units, timing and result semantics here are experimental local conventions. Interoperability with OpenAI has not been tested.

## Replay

A single line can carry multiple updates. [The sample](../sample.jsonl) moves to (160, 90) and clicks. A command can also arrive over several lines.

```jsonl
{"type":"computer.commands","updates":[{"command_id":1,"op":"begin"}]}
{"type":"computer.commands","updates":[{"command_id":1,"op":"delta","field":"text","append":"Hello Linux"}]}
{"type":"computer.commands","updates":[{"command_id":1,"op":"ready","command_type":"text"}]}
```

Only `ready` dispatches an action. An explicit final `command` takes precedence over partial text. A `cancelled` update discards the preview. IDs are nonempty strings or unsigned integers and cannot be reused after completion or cancellation. Input is bounded to 64 KiB per line and 64 updates per batch.

| Type | Fields and units |
| --- | --- |
| `move` | `x`, `y` in pixels from the window’s top left |
| `click` | `button` of `left`, `middle` or `right` at the last position |
| `scroll` | `dx`, `dy` in wheel steps, up to 12 per axis |
| `press` | `key` as a single X11 keysym name |
| `text` | `text` up to 2048 UTF-8 bytes without control characters |
| `sleep` | `ms` up to 2000 |
| `inspect` | Report the window geometry during applied replay |
| `release` | Clear the remembered pointer position |
| `stop`, `hangup` | End the replay |

A dry-run result of `ok` means the command passed validation. Applied replay additionally requires a terminal confirmation and a successful local dispatch. Only test with non-sensitive input. Text appears on stderr and can be visible in xdotool process arguments.

## Scope

The demo uses two local peers. It sends a scripted text request and an independently scripted reply. No speech processing, inference, remote signalling or authentication is implemented. The replay review events exercise local state transitions. They never replace the per-action confirmation for applied input.

FrameTap’s X11 backend is pinned to [0.2.0 · 4456826](https://github.com/krazyjakee/frametap/tree/4456826a4e5e948bd4c39999d48f98ddd212d101). Only the capture sources and required headers are vendored. The target must be a visible, local X11 window with 32-bit pixel storage. Resize or close the window and you may need to restart capture. Window targeting does not isolate applications. Use Xvfb for untrusted workloads.

## Simulation contract

`simulate` uses a synthetic grant valid for setup only. The local provider has eight seconds to complete negotiation. Its two WebRTC peers exchange an offer and answer in memory. Cancellation, denial, grant expiry and setup failure release the provider before capture starts. While connected, the selected window is the only video source. Local approval is required for each requested gesture. Stopping discards outstanding input, closes both peers and reaps the encoder.

The simulation encodes independent H.264 frames at a target of 15 fps. A nonblocking reader drains up to four complete frames per tick and sends the freshest of them. At most one frame is in flight and the receiver keeps only the latest frame. This drop policy depends on independent frames. The ordinary capture and demo paths retain their predictive frames. The data channel keeps up to 64 messages per recipient, including in-flight messages, and fails on overflow. Each message is limited to 64 KiB.

The scripted peer sends a `computer.commands` event with a top-level `frame` number identifying the last received frame, starting at one. A move and left click are reviewed together as a single gesture. The client rejects missing, stale and reused frame numbers. Video continues during review. The proposal expires 40 seconds after receipt of the referenced frame. A single cancellation for either command during review withdraws the entire gesture. Results use the original command IDs and the local status `ok`, `declined` or `cancelled`. These restrictions are specific to the simulation. JSONL replay continues to accept events without a frame number.

The [input fixture](../tests/fixtures/commands.jsonl) and [expected replies](../tests/fixtures/results.jsonl) show text fragments, cancellation and batching. For example, neither line below dispatches an action.

```jsonl
{"type":"computer.commands","updates":[{"command_id":1,"op":"begin"}]}
{"type":"computer.commands","updates":[{"command_id":1,"op":"cancelled"}]}
```

The two local peers explicitly negotiate SCTP stream 0 with an empty channel label, matching the inspected Mac client. Live negotiation, codecs, frame numbering, coordinate units, field names, command stages, timeouts and acknowledgements still need verification. See the [readiness checklist](codex.md#skydive-readiness-checklist).
