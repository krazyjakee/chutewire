//! The provider owns its grant and pending signalling state. Dropping it
//! cancels setup. Capture and input remain disabled until open() succeeds.
use crate::rtc::Pair;
use anyhow::{Result, anyhow, ensure};
use std::time::{Duration, Instant};

pub trait Provider {
    type Transport;
    fn authorise(&mut self, now: Instant) -> Result<Instant>;
    // Poll without waiting for external I/O. None means signalling is pending.
    fn negotiate(&mut self) -> Result<Option<Self::Transport>>;
    fn close(&mut self);
}

pub struct Local {
    granted: bool,
}
impl Provider for Local {
    type Transport = Pair;
    fn authorise(&mut self, now: Instant) -> Result<Instant> {
        self.granted = true;
        Ok(now + Duration::from_secs(30))
    }
    fn negotiate(&mut self) -> Result<Option<Pair>> {
        ensure!(self.granted, "no local grant");
        // Pair exchanges a real offer and answer entirely in memory.
        Ok(Some(Pair::new()?))
    }
    fn close(&mut self) {
        self.granted = false;
    }
}

pub struct Link<P: Provider = Local> {
    provider: Option<P>,
    transport: Option<P::Transport>,
}

impl Link {
    pub fn local(cancel: impl FnMut() -> Result<bool>) -> Result<Self> {
        Self::open(Local { granted: false }, Instant::now, cancel)
    }
}

impl<P: Provider> Link<P> {
    fn open(
        provider: P,
        mut now: impl FnMut() -> Instant,
        mut cancel: impl FnMut() -> Result<bool>,
    ) -> Result<Self> {
        let mut link = Self {
            provider: Some(provider),
            transport: None,
        };
        let provider = link.provider.as_mut().unwrap();
        let start = now();
        let deadline = start + Duration::from_secs(8);
        ensure!(!cancel()?, "startup cancelled");
        let expires = provider
            .authorise(start)
            .map_err(|_| anyhow!("authorisation denied"))?;
        loop {
            ensure!(!cancel()?, "startup cancelled");
            let t = now();
            ensure!(t < expires, "grant expired");
            ensure!(t < deadline, "negotiation timed out");
            if let Some(transport) = provider
                .negotiate()
                .map_err(|_| anyhow!("signalling failed"))?
            {
                ensure!(!cancel()?, "startup cancelled");
                let t = now();
                ensure!(t < expires, "grant expired");
                ensure!(t < deadline, "negotiation timed out");
                link.transport = Some(transport);
                return Ok(link);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn transport(&mut self) -> Result<&mut P::Transport> {
        self.transport
            .as_mut()
            .ok_or_else(|| anyhow!("session closed"))
    }
    pub fn close(&mut self) {
        self.transport.take();
        if let Some(mut provider) = self.provider.take() {
            provider.close();
        }
    }
}
impl<P: Provider> Drop for Link<P> {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Mock<'a> {
        mode: &'a str,
        closed: &'a Cell<usize>,
    }
    impl Provider for Mock<'_> {
        type Transport = ();
        fn authorise(&mut self, now: Instant) -> Result<Instant> {
            ensure!(self.mode != "denied", "private grant");
            Ok(if self.mode == "expired" {
                now
            } else {
                now + Duration::from_secs(60)
            })
        }
        fn negotiate(&mut self) -> Result<Option<()>> {
            ensure!(self.mode != "failed", "private signalling");
            Ok((self.mode != "timeout").then_some(()))
        }
        fn close(&mut self) {
            self.closed.set(self.closed.get() + 1);
        }
    }
    #[test]
    fn startup_cleanup_and_redaction() {
        for mode in ["ok", "denied", "expired", "timeout", "cancelled", "failed"] {
            let closed = Cell::new(0);
            let mut time = Instant::now();
            let mut calls = 0;
            let res = Link::open(
                Mock {
                    mode,
                    closed: &closed,
                },
                || {
                    time += Duration::from_secs(if mode == "timeout" { 4 } else { 1 });
                    time
                },
                || {
                    calls += 1;
                    Ok(mode == "cancelled" && calls == 2)
                },
            );
            if mode == "ok" {
                let mut link = res.unwrap();
                assert!(link.transport().is_ok());
                link.close();
                link.close();
                assert!(link.transport().is_err());
            } else {
                let msg = format!("{:#}", res.err().unwrap());
                assert!(!msg.contains("private"));
                assert!(
                    msg.contains(if mode == "timeout" { "timed out" } else { mode }),
                    "{msg}"
                );
            }
            assert_eq!(closed.get(), 1);
        }
    }
}
