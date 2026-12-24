//! Gives frames to the window from a thread of its own. Mesa's software driver has whoever does wait until the frame is
//! drawn, by the processor: some milliseconds, which the thread that lays out the next has better to do with.

use std::sync::{Arc, mpsc};

/// One frame at a time: what touches the surface waits for it ([`Presenter::settle`]).
pub(crate) struct Presenter {
    frames: mpsc::Sender<wgpu::SurfaceTexture>,
    given: mpsc::Receiver<()>,
    giving: bool,
}

impl Presenter {
    /// `None` where no thread can be had.
    pub(crate) fn new(queue: Arc<wgpu::Queue>) -> Option<Presenter> {
        let (frames, those) = mpsc::channel::<wgpu::SurfaceTexture>();
        let (said, given) = mpsc::channel();
        // It ends with the renderer, whose end of the channel goes then.
        std::thread::Builder::new()
            .name("gpui presents".into())
            .spawn(move || {
                for frame in those {
                    queue.present(frame);
                    if said.send(()).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Presenter {
            frames,
            given,
            giving: false,
        })
    }

    /// Gives a frame to the window, or back where it can't.
    pub(crate) fn present(
        &mut self,
        frame: wgpu::SurfaceTexture,
    ) -> Result<(), Box<wgpu::SurfaceTexture>> {
        self.frames
            .send(frame)
            .map_err(|mpsc::SendError(frame)| Box::new(frame))?;
        self.giving = true;
        Ok(())
    }

    /// Waits until the window has the last frame.
    pub(crate) fn settle(&mut self) {
        if std::mem::take(&mut self.giving) {
            // An error is the thread gone: it gives nothing either.
            let _ = self.given.recv();
        }
    }
}

impl Drop for Presenter {
    /// The window may go next: it isn't given a frame then.
    fn drop(&mut self) {
        self.settle();
    }
}
