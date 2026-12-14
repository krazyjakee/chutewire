# Skydive on macOS · 14 December 2026

The Mac client builds an HTTPS signalling URL at `https://chatgpt.com/realtime/sd`.
The binary contains separate code for exchanging a WebRTC offer and answer.
After opening the data channel, the client waits for `session.created` and checks
the session against the answer. Opening the channel alone does not establish a
usable session.

This is evidence from a shipped client. We did not contact the service, use
account credentials or capture network traffic. [OpenAI's setup guide](https://learn.chatgpt.com/docs/features/skydive)
describes the Mac app. We found no published Linux session contract.

## Build and scope

The first entry in the [Mac update feed](https://persistent.oaistatic.com/codex-app-prod/appcast.xml)
was [ChatGPT 26.1212.21740 for Apple silicon](https://persistent.oaistatic.com/codex-app-prod/ChatGPT-darwin-arm64-26.1212.21740.zip),
published at 16:45 UTC. Its SHA-256 matched the [Homebrew cask](https://formulae.brew.sh/cask/chatgpt).

| Artifact | Version or SHA-256 |
| --- | --- |
| ChatGPT | 26.1212.21740, build 41015 |
| Downloaded ZIP | `ffde48e78773064dd022d03b3e2403a935cad306ffc6437ca4a39e9385e28103` |
| Embedded Skydive | 26.1213.1002518, build 1002518, bundle ID `com.openai.sky.dive` |
| Skydive executable | `c6dfa0abf5501b8c53484a120be7c5f487249180c50e381c9316dc7205dcf172` |

Under `ChatGPT.app/Contents/Resources/`, the Electron bootstrap in `app.asar`
launches Skydive and handles settings. The native code is in
`Skydive.app/Contents/MacOS/Skydive`. Its app bundle includes LiveKitWebRTC.
The ZIP contains no Skydive Swift source files. The observations below use
ARM64 instructions, imported Foundation functions, Objective-C selectors and
Swift reflection metadata. Offsets are relative to this executable only.

## Signalling and related paths

| Evidence | Interpretation |
| --- | --- |
| `https+skydive-v1://chatgpt.com/realtime/sd` | Internal route descriptor. The client recognises a custom scheme. |
| `https://chatgpt.com/realtime/sd` | The URL builder sets the scheme, host and path separately using Foundation's URL components at `0xb74414–0xb74474`. It then constructs a query item. The base URL alone is insufficient to establish a session. |
| `/v1/connect` | Appears among path comparison values at `0xffd6f0`. The code at `0xb746f0–0xb747e4` checks the input path and copies the constructed URL's path. There is no evidence here for appending this string to `/realtime/sd`. |
| `/backend-api/wham/usage` and `/backend-api/conversation/voice/skydive/feedback/complete` | Usage and feedback URL literals. Neither establishes where to send a WebRTC offer. |

One request built with the URL helper sets `HEAD`. The transceiver code also
sets `POST` and contains `CallSdpExchangeClient`. A POST for offer exchange is
plausible. No complete HTTP request, response or session grant has been verified.

## Implications for ChuteWire

| Mac client evidence | Linux implementation |
| --- | --- |
| The peer setup routine calls `setIsNegotiated:` with true and `setChannelId:` with zero, then passes an empty string to `dataChannelForLabel:configuration:` at `0xbd5cd4–0xbd5d04`. | [Both local peers](../src/rtc.rs) now configure SCTP stream 0 out of band and check the empty label. The literal `skydive_v1_event` elsewhere in the binary was previously mistaken for the label. |
| Peer setup includes an Opus and H.264 negotiation error. | The simulation exercises H.264 video only. It cannot establish whether a remote peer accepts an offer without audio. |
| Swift metadata describes an answer with `session` and `transport`, a session with `id`, and a transport with `type` and `sdp`. The client reports missing and mismatched `session.created` events. | [The local provider](../src/link.rs) exchanges SDP in memory. A future service adapter must validate session identity before releasing frames or accepting input. |
| Event names include `computer.commands` and `computer.command.results`. The update type includes `id` and `inputVideoCaptureNTPMilliseconds`. The operation cases are `begin`, `delta`, `ready` and `cancelled`. | [The simulation](protocol.md#simulation-contract) checks a local frame counter. A capture timestamp cannot be substituted for that counter. Confirm how commands identify captured frames before allowing remote actions. |
| Diagnostics mention a 65,536-byte event limit. The client constructs both text and binary WebRTC buffers, including binary history chunks. | [The decoder](../src/wire.rs) limits local JSON to 64 KiB. It implements a subset of events and has no history transfer support. |

The [readiness checklist](codex.md#skydive-readiness-checklist) tracks the remaining live tests.
Recheck the URL builder and channel setup whenever the embedded executable hash changes.
