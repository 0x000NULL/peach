//! The VDP2 renderer (VDP2 User's Manual ST-058): the scroll screens, the sprite layer from the
//! VDP1 framebuffer, priorities and color RAM into the displayed picture.
//!
//! STUB: the back screen's absence: black at the display resolution. The renderer arrives in
//! this file.

use super::Vdp2;
use crate::Picture;

/// The VDP1 framebuffer being displayed, as VDP2's sprite layer sees it.
pub struct SpriteLayer<'a> {
    /// Big-endian pixels, `width` a line.
    pub fb: &'a [u8],
    pub width: usize,
    /// 8 bits a pixel (else 16).
    pub eight_bit: bool,
}

/// The picture of one field at the current register state.
pub fn render(v: &Vdp2, _sprite: &SpriteLayer) -> Picture {
    let (w, _) = v.hres();
    Picture::black(w as u32, v.vres())
}
