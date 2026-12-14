use anyhow::{Context, Result, ensure};
use std::{
    io::Read,
    os::fd::AsRawFd,
    process::{Child, ChildStdin, Command, Stdio},
    thread::{self, JoinHandle},
};

unsafe extern "C" {
    fn stream_window(id: u32, width: u16, height: u16, fd: i32) -> i32;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub id: u32,
    pub width: u16,
    pub height: u16,
}

impl Source {
    fn pump(self, pipe: ChildStdin) -> Result<()> {
        // SAFETY: the descriptor stays open for this synchronous call. The
        // native worker joins before returning and never closes the descriptor.
        let status = unsafe { stream_window(self.id, self.width, self.height, pipe.as_raw_fd()) };
        ensure!(status != 2, "FrameTap stopped receiving frames");
        ensure!(
            status == 0,
            "capture stopped (window, encoder or output closed)"
        );
        Ok(())
    }
    fn encoder(&self, output: Stdio, independent: bool) -> Result<Child> {
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgba",
                "-video_size",
                &format!("{}x{}", self.width, self.height),
                "-framerate",
                "15",
                "-probesize",
                "32",
                "-analyzeduration",
                "1",
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-pix_fmt",
                "yuv420p",
                "-g",
                if independent { "1" } else { "30" },
                "-x264-params",
                "aud=1:repeat-headers=1",
                "-f",
                "h264",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(output)
            .spawn()
            .context("start FFmpeg")
    }
    pub fn stream(self) -> Result<()> {
        let mut encoder = self.encoder(Stdio::inherit(), false)?;
        let result = self.pump(encoder.stdin.take().unwrap());
        ensure!(encoder.wait()?.success(), "encoder exited");
        result
    }
}

// libx264 emits one access unit delimiter per frame with aud=1.
pub struct Frames {
    encoder: Child,
    worker: Option<JoinHandle<Result<()>>>,
    pending: Vec<u8>,
}
impl Frames {
    pub fn start(source: Source) -> Result<Self> {
        Self::open(source, false)
    }
    pub fn interactive(source: Source) -> Result<Self> {
        use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
        let frames = Self::open(source, true)?;
        let pipe = frames
            .encoder
            .stdout
            .as_ref()
            .context("encoder unavailable")?;
        fcntl_setfl(pipe, fcntl_getfl(pipe)? | OFlags::NONBLOCK)?;
        Ok(frames)
    }
    fn open(source: Source, independent: bool) -> Result<Self> {
        let mut encoder = source.encoder(Stdio::piped(), independent)?;
        let pipe = encoder.stdin.take().unwrap();
        let worker = Some(thread::spawn(move || source.pump(pipe)));
        Ok(Self {
            encoder,
            worker,
            pending: Vec::new(),
        })
    }
    pub fn next(&mut self) -> Result<Vec<u8>> {
        self.read_frame()?.context("expected a blocking frame")
    }
    // Drain a bounded number of independent frames per UI tick. Never
    // discard predictive frames from the normal capture or demo paths.
    pub fn latest(&mut self) -> Result<Option<Vec<u8>>> {
        let mut latest = None;
        for _ in 0..4 {
            let Some(frame) = self.read_frame()? else {
                break;
            };
            latest = Some(frame);
        }
        Ok(latest)
    }
    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.encoder.id()
    }
    fn read_frame(&mut self) -> Result<Option<Vec<u8>>> {
        const AUD: &[u8] = &[0, 0, 0, 1, 9];
        let mut buf = [0u8; 16384];
        let mut offset = 1;
        loop {
            if let Some(i) = self
                .pending
                .get(offset..)
                .and_then(|bytes| bytes.windows(AUD.len()).position(|w| w == AUD))
            {
                let rest = self.pending.split_off(offset + i);
                return Ok(Some(std::mem::replace(&mut self.pending, rest)));
            }
            ensure!(
                self.pending.len() < 16 * 1024 * 1024,
                "no H.264 frame delimiter"
            );
            offset = self.pending.len().saturating_sub(AUD.len() - 1).max(1);
            let n = match self
                .encoder
                .stdout
                .as_mut()
                .context("encoder unavailable")?
                .read(&mut buf)
            {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
                result => result?,
            };
            ensure!(n > 0, "capture ended");
            self.pending.extend_from_slice(&buf[..n]);
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.encoder.kill();
        let _ = self.encoder.wait();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

unsafe extern "C" {
    fn open_preview(id: u32) -> *mut std::ffi::c_void;
    fn close_preview(handle: *mut std::ffi::c_void);
    fn window_preview(
        handle: *mut std::ffi::c_void,
        width: u16,
        height: u16,
        w: u16,
        h: u16,
        rgb: *mut u8,
    ) -> bool;
}

impl Source {
    pub fn preview_size(&self) -> (u16, u16) {
        let max = self.width.max(self.height).max(1280) as u32;
        let scaled = |v: u16| ((u32::from(v) * 1280 / max).max(1)) as u16;
        (scaled(self.width), scaled(self.height))
    }
}

pub struct Preview(std::ptr::NonNull<std::ffi::c_void>);

impl Drop for Preview {
    fn drop(&mut self) {
        // SAFETY: the sole owner releases the handle once after the last borrow.
        unsafe { close_preview(self.0.as_ptr()) }
    }
}

impl Preview {
    pub fn open(source: &Source) -> Result<Self> {
        // SAFETY: FrameTap takes the window ID by value and returns a newly
        // allocated backend or null. This handle never leaves the MCP thread.
        let handle = unsafe { open_preview(source.id) };
        Ok(Self(
            std::ptr::NonNull::new(handle).context("FrameTap could not open window")?,
        ))
    }

    pub fn png(&mut self, source: &Source) -> Result<Vec<u8>> {
        let (w, h) = source.preview_size();
        let mut rgb = vec![0u8; usize::from(w) * usize::from(h) * 3];
        // SAFETY: the buffer is writable for w*h RGB pixels. FrameTap checks
        // the source dimensions and only borrows this pointer during the call.
        ensure!(
            unsafe {
                window_preview(
                    self.0.as_ptr(),
                    source.width,
                    source.height,
                    w,
                    h,
                    rgb.as_mut_ptr(),
                )
            },
            "FrameTap could not capture this window. Check visibility and retry."
        );
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, w.into(), h.into());
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&rgb)?;
        Ok(bytes)
    }
}
