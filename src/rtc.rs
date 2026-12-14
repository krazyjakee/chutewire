// Local WebRTC harness. ICE datagrams are delivered in memory, without sockets.
use anyhow::{Context, Result, bail, ensure};
use std::time::{Duration, Instant};
use str0m::{
    Candidate, Event, Input, Output, Rtc, RtcConfig,
    channel::ChannelId,
    media::{Direction, MediaKind, MediaTime, Mid},
    net::Receive,
};

pub struct Pair {
    peers: [Rtc; 2],
    video: Mid,
    channels: [Option<ChannelId>; 2],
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
        let mut change = peers[0].sdp_api();
        let video = change.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
        change.add_channel("skydive_v1_event".into());
        let (offer, pending) = change.apply().context("no offer")?;
        let answer = peers[1].sdp_api().accept_offer(offer)?;
        peers[0].sdp_api().accept_answer(pending, answer)?;
        let mut pair = Self {
            peers,
            video,
            channels: [None, None],
            now,
            timestamp: 0,
        };
        while pair.channels.contains(&None) {
            let (i, event) = pair.next()?;
            if let Event::ChannelOpen(id, _) = event {
                pair.channels[i] = Some(id);
            }
        }
        Ok(pair)
    }
    fn next(&mut self) -> Result<(usize, Event)> {
        let deadline = self.now + Duration::from_secs(8);
        for _ in 0..20000 {
            let mut wake = deadline;
            let mut sent = false;
            for i in 0..2 {
                match self.peers[i].poll_output()? {
                    Output::Timeout(t) => wake = wake.min(t),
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
    pub fn message(&mut self, from: usize, data: &[u8]) -> Result<Vec<u8>> {
        let mut ch = self.peers[from]
            .channel(self.channels[from].context("no channel")?)
            .context("channel closed")?;
        ensure!(ch.write(false, data)?, "channel full");
        for _ in 0..500 {
            if let (i, Event::ChannelData(msg)) = self.next()? {
                ensure!(i != from && msg.data == data, "unexpected message");
                return Ok(msg.data);
            }
        }
        bail!("missing message")
    }
    pub fn send_frame(&mut self, frame: Vec<u8>) -> Result<Vec<u8>> {
        let writer = self.peers[0].writer(self.video).context("no video track")?;
        let pt = writer
            .payload_params()
            .next()
            .context("no H.264 payload")?
            .pt();
        self.timestamp += 6000;
        writer.write(pt, self.now, MediaTime::from_90khz(self.timestamp), frame)?;
        for _ in 0..500 {
            if let (1, Event::MediaData(media)) = self.next()? {
                ensure!(!media.data.is_empty(), "empty video");
                return Ok(media.data.to_vec());
            }
        }
        bail!("missing video")
    }
}
