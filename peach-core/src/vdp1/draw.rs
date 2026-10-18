//! The VDP1 command list (VDP1 User's Manual ST-013 chapters 5-8).
//!
//! STUB: fetches commands from VRAM 0 following the jump modes until the end command, drawing
//! nothing. The drawing arrives in this file.

use super::Vdp1;

/// Runs the command list into the draw framebuffer. Sets `copr` and `end_fetched`; returns the
/// estimated cycles the drawing takes.
pub fn execute(v: &mut Vdp1) -> u64 {
    let mut addr = 0usize;
    let mut cycles = 0u64;
    let mut ret: Option<usize> = None;
    v.end_fetched = false;
    // a list that never ends is cut off (a runaway jump loop)
    for _ in 0..0x4000 {
        let ctrl = u16::from_be_bytes([v.vram[addr], v.vram[addr + 1]]);
        let link = u16::from_be_bytes([v.vram[addr + 2], v.vram[addr + 3]]) as usize * 8;
        v.copr = (addr / 8) as u16;
        cycles += 16;
        if ctrl & 0x8000 != 0 {
            v.end_fetched = true;
            break;
        }
        let next = addr + 0x20;
        addr = match ctrl >> 12 & 7 {
            0 => next,
            1 => link,
            2 => {
                ret = Some(next);
                link
            }
            3 => ret.take().unwrap_or(next),
            4 => next,
            5 => link,
            6 => {
                ret = Some(next);
                link
            }
            _ => ret.take().unwrap_or(next),
        } & (super::VRAM_SIZE - 1);
    }
    cycles
}
