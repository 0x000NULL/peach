//! VDP1: VRAM, the two framebuffers, the system registers and the frame change (VDP1 User's
//! Manual ST-013 chapters 2-4). The command list is drawn by `draw`.
//!
//! Choices (CLEAN-ROOM "Choices on ambiguities"): the frame change happens at V-blank-out (the
//! end of V-blank: "erase/write is interrupted and the frame is changed", p40; FCM/FCT written
//! after V-blank-out take effect at the next change, p38). At a change the buffer that stops
//! being displayed is erased with EWDR over the EWLR/EWRR area in 1-cycle mode (it was "display
//! and erase/write" during its field, Table 4.3) and in erase & change (VBE, in V-blank, p40).
//! A manual erase (FCM FCT = 1 0) latched at one change erases the displayed buffer at the next:
//! it is "Display and erase/write" in the field between (Table 4.3(a) p.41; p.39 alone doesn't
//! say before or during the display: a CHOICE, 2026-10-29). Then drawing
//! starts if PTM = 10b. A drawing runs to its end at once; its end (CEF, the sprite-draw-end
//! interrupt) comes after the cycles `draw::execute` estimates.

pub mod draw;

pub const VRAM_SIZE: usize = 0x8_0000;
pub const FB_SIZE: usize = 0x4_0000;

/// Register offsets (Table 2.1, p23).
pub mod reg {
    pub const TVMR: usize = 0x00;
    pub const FBCR: usize = 0x02;
    pub const PTMR: usize = 0x04;
    pub const EWDR: usize = 0x06;
    pub const EWLR: usize = 0x08;
    pub const EWRR: usize = 0x0A;
    pub const ENDR: usize = 0x0C;
    pub const EDSR: usize = 0x10;
    pub const LOPR: usize = 0x12;
    pub const COPR: usize = 0x14;
    pub const MODR: usize = 0x16;
}

pub struct Vdp1 {
    pub vram: Box<[u8]>,
    pub fb: [Box<[u8]>; 2],
    /// The framebuffer being drawn (the CPU sees this one); the other is displayed.
    pub draw_fb: usize,
    pub tvmr: u16,
    pub fbcr: u16,
    pub ptmr: u16,
    pub ewdr: u16,
    pub ewlr: u16,
    pub ewrr: u16,
    /// EDSR: CEF (bit 1), BEF (bit 0).
    pub edsr: u16,
    pub lopr: u16,
    pub copr: u16,
    /// FCM/FCT as latched at the last field change (they take effect per field, p35).
    fcm_fct: u16,
    /// A drawing in progress ends (CEF, the interrupt) at this time.
    pub draw_ends: Option<u64>,
    /// What the draw pass leaves for the draw-end: whether it fetched the end command.
    pub end_fetched: bool,
    /// The system clip, user clip and local coordinates, which persist between drawings.
    pub coords: draw::Regs,
}

impl Default for Vdp1 {
    fn default() -> Self {
        Vdp1 {
            vram: vec![0; VRAM_SIZE].into_boxed_slice(),
            fb: [vec![0; FB_SIZE].into_boxed_slice(), vec![0; FB_SIZE].into_boxed_slice()],
            draw_fb: 0,
            tvmr: 0,
            fbcr: 0,
            ptmr: 0,
            ewdr: 0,
            ewlr: 0,
            ewrr: 0,
            edsr: 0,
            lopr: 0,
            copr: 0,
            fcm_fct: 0,
            draw_ends: None,
            end_fetched: false,
            coords: draw::Regs::default(),
        }
    }
}

impl Vdp1 {
    /// 8 bits a pixel (TVM bit 0: high resolution and rotation 8, Table 4.2).
    pub fn eight_bit(&self) -> bool {
        self.tvmr & 1 != 0
    }

    /// Rotation 16 or rotation 8 (TVM 01xb, Table 4.2): VDP2 reads the framebuffer rotated
    /// (p.15). Rotated reads are only valid in these two modes.
    pub fn rotated(&self) -> bool {
        self.tvmr & 6 == 2
    }

    /// The framebuffer's width in pixels (Table 4.2): 1024 at 8 bits (high resolution), else
    /// 512.
    pub fn fb_width(&self) -> usize {
        if self.tvmr & 7 == 1 { 1024 } else { 512 }
    }

    /// The displayed framebuffer.
    pub fn display(&self) -> &[u8] {
        &self.fb[self.draw_fb ^ 1]
    }

    pub fn read(&self, off: usize) -> u16 {
        match off & 0x1E {
            reg::EDSR => self.edsr,
            reg::LOPR => self.lopr,
            reg::COPR => self.copr,
            reg::MODR => {
                // VER = 1 (p57), then the write-only registers' settings
                0x1000 | (self.ptmr >> 1 & 1) << 8 | (self.fbcr >> 2 & 7) << 5 | (self.fbcr >> 1 & 1) << 4 | (self.tvmr & 0xF)
            }
            _ => 0,
        }
    }

    /// A register write. Returns true when drawing must start now (PTM = 01b written, p45).
    pub fn write(&mut self, off: usize, v: u16) -> bool {
        match off & 0x1E {
            reg::TVMR => self.tvmr = v & 0xF,
            reg::FBCR => self.fbcr = v & 0x1F,
            reg::PTMR => {
                self.ptmr = v & 3;
                return v & 3 == 1;
            }
            reg::EWDR => self.ewdr = v,
            reg::EWLR => self.ewlr = v,
            reg::EWRR => self.ewrr = v,
            reg::ENDR => {
                // forced termination (p51): the drawing in progress ends now, without CEF
                self.draw_ends = None;
            }
            _ => {}
        }
        false
    }

    /// Starts drawing: runs the command list now, returns its estimated cycles.
    pub fn start_draw(&mut self) -> u64 {
        self.edsr &= !2;
        let cycles = draw::execute(self);
        cycles.max(1)
    }

    /// The drawing's end at its time: CEF if the end command was fetched (p52). Returns
    /// whether the sprite-draw-end interrupt fires (it does when the end command is fetched).
    pub fn finish_draw(&mut self) -> bool {
        self.draw_ends = None;
        if self.end_fetched {
            self.edsr |= 2;
        }
        self.end_fetched
    }

    /// The field change at V-blank-out (module note). Returns true when drawing starts.
    pub fn field_change(&mut self) -> bool {
        // FCM/FCT (and VBE) as written during the field just ended
        let mode = self.fbcr & 3;
        let vbe = self.tvmr & 8 != 0;
        let one_cycle = mode & 2 == 0;
        let change = one_cycle || mode == 3;
        // a manual erase latched at the last change was done in the field just ended, while that
        // buffer was shown ("Display and erase/write", Table 4.3(a) p.41)
        let manual_erase = self.fcm_fct == 2;
        let erase = one_cycle || manual_erase || (vbe && mode == 3);
        self.fcm_fct = mode;
        if erase {
            // the displayed buffer was erased while shown (1-cycle, manual), or in V-blank (VBE)
            let shown = self.draw_fb ^ 1;
            self.erase(shown);
        }
        if change {
            self.draw_fb ^= 1;
            // BEF takes CEF; LOPR the last command (p52-54)
            self.edsr = (self.edsr >> 1) & 1;
            self.lopr = self.copr;
            // a manual change applies to one frame only (p38)
            if mode == 3 {
                self.fbcr &= !1;
            }
        }
        change && self.ptmr == 2
    }

    /// Erase/write of framebuffer `which` with EWDR over the EWLR..EWRR area (p46-50).
    fn erase(&mut self, which: usize) {
        let eight = self.eight_bit();
        let unit = if eight { 16 } else { 8 };
        let x1 = (self.ewlr >> 9 & 0x3F) as usize * unit;
        let y1 = (self.ewlr & 0x1FF) as usize;
        let mut x3 = (self.ewrr >> 9 & 0x7F) as usize * unit;
        let mut y3 = (self.ewrr & 0x1FF) as usize;
        if x1 >= x3 || y1 > y3 {
            // one dot (p49)
            x3 = x1 + 1;
            y3 = y1;
        }
        let width = self.fb_width();
        let bytes_per_line = if eight { width } else { width * 2 };
        let lines = FB_SIZE / bytes_per_line;
        let fb = &mut self.fb[which];
        let data = self.ewdr.to_be_bytes();
        for y in y1..=y3.min(lines - 1) {
            let row = y * bytes_per_line;
            if eight {
                for x in x1..x3.min(width) {
                    fb[row + x] = data[x & 1];
                }
            } else {
                for x in x1..x3.min(width) {
                    fb[row + 2 * x..row + 2 * x + 2].copy_from_slice(&data);
                }
            }
        }
    }
}

crate::fields!(Vdp1 { vram, fb, draw_fb, tvmr, fbcr, ptmr, ewdr, ewlr, ewrr, edsr, lopr, copr, fcm_fct, draw_ends, end_fetched, coords });
