//! Peach: a from-scratch Sega Saturn emulator core (Fruit Basket No. 13).
//!
//! No BIOS, no CD block ROM and no SMPC ROM, ever: the boot and those firmwares are HLE'd
//! (`docs/HLE-BIOS.md`, `docs/CD-BLOCK.md`). The machine arrives milestone by milestone
//! (`peach-prompt.md`); at M0 the core is the disc layer and the IP.BIN reader.

pub mod disc;
pub mod sh2;

/// The picture the machine shows: width, height and RGBA8 rows. Until VDP2 exists (M2) it is
/// the black 320 x 224 screen a Saturn shows with the display off.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn black(width: u32, height: u32) -> Picture {
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Picture { width, height, rgba }
    }
}

/// The Saturn. At M0 it holds the disc and its IP.BIN header; the processors arrive at M1.
pub struct Saturn {
    disc: Option<disc::Disc>,
    ip: Option<disc::ip::IpHeader>,
    frame: u64,
}

impl Saturn {
    /// A machine with the disc in the tray. The disc must carry a Saturn system area
    /// (`SEGA SEGASATURN ` at the start of its first data sector).
    pub fn with_disc(mut disc: disc::Disc) -> Result<Saturn, disc::DiscError> {
        let ip = disc::ip::read_header(&mut disc)?;
        Ok(Saturn { disc: Some(disc), ip: Some(ip), frame: 0 })
    }

    /// A machine with no disc (the tray empty).
    pub fn empty() -> Saturn {
        Saturn { disc: None, ip: None, frame: 0 }
    }

    /// The disc's IP.BIN header, if a disc is in.
    pub fn ip(&self) -> Option<&disc::ip::IpHeader> {
        self.ip.as_ref()
    }

    pub fn disc_mut(&mut self) -> Option<&mut disc::Disc> {
        self.disc.as_mut()
    }

    /// Runs one frame. At M0 nothing executes yet; the frame counter advances.
    pub fn run_frame(&mut self) {
        self.frame += 1;
    }

    /// Frames run since power-on.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The displayed picture.
    pub fn picture(&self) -> Picture {
        Picture::black(320, 224)
    }
}
