//! VDP2's render worker: a thread that draws the field's lines while the CPUs run on.
//!
//! Deterministic by construction (CONTRIBUTING.md "One renderer, deterministic"): the worker keeps
//! its own copy of VRAM, CRAM and the registers and replays, in order, every write the machine
//! logged before each line; it gets a copy of the displayed VDP1 framebuffer at each frame
//! change. So a line is drawn from exactly the state it would be drawn from on the emulation
//! thread, whatever either thread's timing. The machine collects the field at V-blank-in.

use super::render::{SpriteLayer, render_line};
use super::{Vdp2, Write};
use crate::Picture;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

enum Msg {
    Writes(Vec<Write>),
    /// The displayed VDP1 framebuffer.
    Sprite(Box<[u8]>),
    /// Draw `line` of a field of `width` x `height`, with the sprite layer `sprite_width` wide,
    /// 8 or 16 bits a dot, read rotated or not.
    Line {
        line: u32,
        width: u32,
        height: u32,
        sprite_width: usize,
        eight_bit: bool,
        rotated: bool,
    },
    /// Send the field back; with `weave` (double-density interlace) keep drawing the next
    /// field over it.
    EndField(bool),
    /// Send a copy of the field drawn so far, and keep drawing it (a save state).
    Peek,
    /// Start over from this state (a loaded save state): the mirror, the sprite layer and the
    /// field drawn so far.
    Reset(Box<(Vdp2, Box<[u8]>, Picture)>),
}

pub struct Worker {
    tx: Option<Sender<Msg>>,
    rx: Receiver<Picture>,
    handle: Option<JoinHandle<()>>,
}

/// Apple platforms: the worker asks for QoS user-interactive itself (docs/ffi-v1.8.md rule (b);
/// Pear's `performance_cores`, house code), since each field waits for it, and on an efficiency
/// core or preempted it would stall the emulation thread. Elsewhere, nothing.
fn performance_cores() {
    #[cfg(target_vendor = "apple")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
        }
        const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
        // SAFETY: plain FFI call on the current thread with constant arguments; a failure only
        // leaves the default QoS.
        let _ = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
    }
}

impl Worker {
    pub fn new() -> Worker {
        let (tx, jobs) = channel::<Msg>();
        let (done, rx) = channel::<Picture>();
        let handle = std::thread::Builder::new()
            .name("peach-vdp2".into())
            .spawn(move || {
                performance_cores();
                let mut mirror = Vdp2::default();
                let mut sprite: Box<[u8]> = vec![0; crate::vdp1::FB_SIZE].into_boxed_slice();
                let mut field = Picture::black(320, 224);
                for msg in jobs {
                    match msg {
                        Msg::Writes(ws) => ws.iter().for_each(|w| mirror.apply(w)),
                        Msg::Sprite(fb) => sprite = fb,
                        Msg::Line { line, width, height, sprite_width, eight_bit, rotated } => {
                            if (field.width, field.height) != (width, height) {
                                field = Picture::black(width, height);
                            }
                            let row = width as usize * 4;
                            let layer = SpriteLayer { fb: &sprite, width: sprite_width, eight_bit, rotated };
                            render_line(&mirror, &layer, line, &mut field.rgba[line as usize * row..(line as usize + 1) * row]);
                        }
                        Msg::EndField(weave) => {
                            let shown = if weave {
                                field.clone()
                            } else {
                                let next = Picture::black(field.width, field.height);
                                std::mem::replace(&mut field, next)
                            };
                            if done.send(shown).is_err() {
                                return;
                            }
                        }
                        Msg::Peek => {
                            if done.send(field.clone()).is_err() {
                                return;
                            }
                        }
                        Msg::Reset(state) => (mirror, sprite, field) = *state,
                    }
                }
            })
            .expect("spawn the VDP2 worker");
        Worker { tx: Some(tx), rx, handle: Some(handle) }
    }

    fn send(&self, m: Msg) {
        if let Some(tx) = &self.tx {
            tx.send(m).expect("the VDP2 worker stopped");
        }
    }

    /// Hands over the writes logged since the last line, then line `line` to draw.
    pub fn line(&self, writes: Vec<Write>, line: u32, size: (u32, u32), sprite_width: usize, eight_bit: bool, rotated: bool) {
        if !writes.is_empty() {
            self.send(Msg::Writes(writes));
        }
        self.send(Msg::Line { line, width: size.0, height: size.1, sprite_width, eight_bit, rotated });
    }

    /// The displayed VDP1 framebuffer changed (a frame change or an erase): the worker's copy.
    pub fn sprite(&self, fb: &[u8]) {
        self.send(Msg::Sprite(fb.into()));
    }

    /// The field drawn so far (every line handed over), the worker drawing on.
    pub fn peek(&self) -> Picture {
        self.send(Msg::Peek);
        self.rx.recv().expect("the VDP2 worker stopped")
    }

    /// Replaces the worker's state: the mirror (its log dropped), the sprite layer and the
    /// field drawn so far.
    pub fn reset(&self, vdp2: &Vdp2, sprite: &[u8], field: Picture) {
        let mut mirror = vdp2.clone();
        mirror.log = None;
        self.send(Msg::Reset(Box::new((mirror, sprite.into(), field))));
    }

    /// Waits for the field's lines and returns the picture (woven over the last field's with
    /// `weave`).
    pub fn end_field(&self, weave: bool) -> Picture {
        self.send(Msg::EndField(weave));
        self.rx.recv().expect("the VDP2 worker stopped")
    }
}

impl Default for Worker {
    fn default() -> Self {
        Worker::new()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
