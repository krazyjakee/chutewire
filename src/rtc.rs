// Local WebRTC harness. ICE datagrams are delivered in memory, without sockets.
use anyhow::{Context, Result, bail, ensure};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig,
    channel::{ChannelConfig, ChannelId},
    media::{Direction, MediaKind, MediaTime, Mid},
    net::Receive,
};

pub const CLIENT: usize = 0;
pub const PEER: usize = 1;

#[derive(Default)]
struct Inbox {
    data: VecDeque<Vec<u8>>,
    pending: usize,
}

pub struct Pair {
    inbox: [Inbox; 2],
    frame_pending: bool,
    latest: Option<Vec<u8>>,
    peers: [Rtc; 2],
    video: Mid,
    channels: [ChannelId; 2],
    now: Instant,
    timestamp: u64,
}
impl Pair {
    pub fn new() -> Result<Self> {
        str0m::crypto::from_feature_flags().install_process_default();
        let now = Instant::now();
        let make = || RtcConfig::new().clear_codecs().enable_h264(true).build(now);
        let mut peers = [make(), make()];
        for (i, peer) in peers.iter_mut().enumerate() {
            peer.add_local_candidate(Candidate::host(
                ([127, 0, 0, 1], 45000 + i as u16).into(),
                "udp",
            )?);
        }
        // Both local peers agree on stream 0 before opening the channel.
        // The Mac client supplies an empty label (see docs/skydive.md).
        let channel = ChannelConfig {
            negotiated: Some(0),
            ..Default::default()
        };
        let mut change = peers[CLIENT].sdp_api();
        let video = change.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
        let client_id = change.add_channel_with_config(channel.clone());
        let (offer, pending) = change.apply().context("no offer")?;
        let answer = peers[PEER].sdp_api().accept_offer(offer)?;
        let peer_id = peers[PEER].direct_api().create_data_channel(channel);
        peers[CLIENT].sdp_api().accept_answer(pending, answer)?;
        let mut pair = Self {
            peers,
            inbox: Default::default(),
            frame_pending: false,
            latest: None,
            video,
            channels: [client_id, peer_id],
            now,
            timestamp: 0,
        };
        let mut ready = [false; 2];
        for _ in 0..500 {
            let (i, event) = pair.next()?;
            if let Event::ChannelOpen(id, opened) = event {
                ensure!(
                    id == pair.channels[i] && opened.is_empty(),
                    "unexpected channel"
                );
                ready[i] = true;
                if ready[CLIENT] && ready[PEER] {
                    return Ok(pair);
                }
            }
        }
        bail!("channel setup timed out")
    }
    fn next(&mut self) -> Result<(usize, Event)> {
        let deadline = self.now + Duration::from_secs(8);
        for _ in 0..20000 {
            ensure!(self.peers.iter().all(Rtc::is_alive), "peer disconnected");
            let mut wake = deadline;
            let mut sent = false;
            for i in 0..2 {
                match self.peers[i].poll_output()? {
                    Output::Timeout(t) => wake = wake.min(t),
                    Output::Event(
                        Event::ChannelClose(_)
                        | Event::IceConnectionStateChange(IceConnectionState::Disconnected),
                    ) => bail!("peer disconnected"),
                    Output::Event(event) => return Ok((i, event)),
                    Output::Transmit(t) => {
                        self.peers[1 - i].handle_input(Input::Receive(
                            self.now,
                            Receive {
                                proto: t.proto,
                                source: t.source,
                                destination: t.destination,
                                contents: (&t.contents[..]).try_into()?,
                            },
                        ))?;
                        sent = true;
                    }
                }
            }
            if !sent {
                self.now = wake.max(self.now + Duration::from_micros(1));
                ensure!(self.now < deadline, "WebRTC event timeout");
                for peer in &mut self.peers {
                    peer.handle_input(Input::Timeout(self.now))?;
                }
            }
        }
        bail!("WebRTC event loop exceeded its limit")
    }
    pub fn send(&mut self, from: usize, data: &[u8]) -> Result<()> {
        let inbox = &mut self.inbox[1 - from];
        ensure!(
            data.len() <= 65536 && inbox.pending + inbox.data.len() < 64,
            "channel capacity exceeded"
        );
        let mut ch = self.peers[from]
            .channel(self.channels[from])
            .context("channel closed")?;
        ensure!(ch.write(false, data)?, "channel full");
        inbox.pending += 1;
        Ok(())
    }
    pub fn video(&mut self, frame: Vec<u8>) -> Result<()> {
        ensure!(!self.frame_pending, "frame in flight");
        let writer = self.peers[0].writer(self.video).context("no video track")?;
        let pt = writer
            .payload_params()
            .next()
            .context("no H.264 payload")?
            .pt();
        self.timestamp += 6000;
        writer.write(pt, self.now, MediaTime::from_90khz(self.timestamp), frame)?;
        self.frame_pending = true;
        Ok(())
    }

    // Advance the in-memory clock only while there is work in flight. Route
    // both directions even if a video packet is the next expected output.
    #[cfg(test)]
    pub fn lose_peer(&mut self) {
        self.peers[PEER].disconnect();
    }
    pub fn drive(&mut self) -> Result<()> {
        ensure!(self.peers.iter().all(Rtc::is_alive), "peer disconnected");
        for _ in 0..500 {
            if !self.frame_pending && self.inbox.iter().all(|q| q.pending == 0) {
                return Ok(());
            }
            match self.next()? {
                (side, Event::ChannelData(msg)) => {
                    let inbox = &mut self.inbox[side];
                    ensure!(
                        msg.id == self.channels[side] && inbox.pending > 0,
                        "unexpected channel data"
                    );
                    inbox.pending -= 1;
                    inbox.data.push_back(msg.data);
                }
                (PEER, Event::MediaData(media)) => {
                    ensure!(
                        self.frame_pending && !media.data.is_empty(),
                        "unexpected video"
                    );
                    self.latest = Some(media.data.to_vec());
                    self.frame_pending = false;
                }
                _ => {}
            }
        }
        bail!("transport stalled")
    }
    pub fn receive(&mut self, side: usize) -> Option<Vec<u8>> {
        self.inbox[side].data.pop_front()
    }
    pub fn take_video(&mut self) -> Option<Vec<u8>> {
        self.latest.take()
    }
    pub fn message(&mut self, from: usize, data: &[u8]) -> Result<Vec<u8>> {
        self.send(from, data)?;
        self.drive()?;
        let msg = self.receive(1 - from).context("missing data")?;
        ensure!(msg == data, "message mismatch");
        Ok(msg)
    }
    pub fn send_frame(&mut self, frame: Vec<u8>) -> Result<Vec<u8>> {
        self.video(frame)?;
        self.drive()?;
        self.take_video().context("missing video")
    }
}
impl Drop for Pair {
    fn drop(&mut self) {
        for peer in &mut self.peers {
            peer.disconnect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiplex_and_disconnect() -> Result<()> {
        let mut pair = Pair::new()?;
        for (peer, id) in pair.peers.iter_mut().zip(pair.channels) {
            let channel = peer.channel(id).context("missing negotiated channel")?;
            let config = channel.config().context("missing channel configuration")?;
            assert_eq!(config.negotiated, Some(0));
            assert!(config.label.is_empty());
        }
        for i in 1..=4 {
            pair.video(vec![0, 0, 0, 1, 0x65, i])?;
            pair.send(PEER, b"command")?;
            pair.send(PEER, b"cancel")?;
            pair.send(CLIENT, b"result")?;
            pair.drive()?;
            assert_eq!(pair.receive(CLIENT).unwrap(), b"command");
            assert_eq!(pair.receive(CLIENT).unwrap(), b"cancel");
            assert_eq!(pair.receive(PEER).unwrap(), b"result");
        }
        // A slow reader keeps only the newest independent frame.
        assert_eq!(pair.take_video().unwrap().last(), Some(&4));
        assert!(pair.take_video().is_none());
        pair.lose_peer();
        assert!(pair.drive().is_err());
        Ok(())
    }
}
