# Local event format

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

FrameTap’s X11 backend is pinned to [0.2.0 · 002254a](https://github.com/krazyjakee/frametap/tree/002254a722a6a9bb85a673baa0071094ddc16553). Only the capture sources and required headers are vendored. The target must be a visible, local X11 window with 32-bit pixel storage. Resize or close the window and you may need to restart capture. Window targeting does not isolate applications. Use Xvfb for untrusted workloads.
