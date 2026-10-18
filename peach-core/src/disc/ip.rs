//! The system area's header, IP.BIN: the first data sector of a Saturn disc.
//!
//! Field positions were observed from the six exit discs (CLEAN-ROOM "Observed from titles");
//! ST-040 (Disc Format Standards) is the reference to check them against. Text fields are ASCII
//! padded with spaces; the longs at E0h-F7h are big-endian.

use super::{DATA, Disc, DiscError, LEAD_IN};

/// The hardware identifier every Saturn disc starts with.
pub const HARDWARE_ID: &[u8; 16] = b"SEGA SEGASATURN ";
/// Bytes of the header proper (the IP code follows it).
pub const HEADER: usize = 0x100;

/// The header's fields, text trimmed of trailing spaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpHeader {
    pub maker: String,
    pub product: String,
    pub version: String,
    /// YYYYMMDD.
    pub date: String,
    /// `CD-n/m`: disc n of m.
    pub device: String,
    /// One letter per region the disc runs in (J, T, U, B, K, A, E, L).
    pub areas: String,
    /// One letter per supported peripheral.
    pub peripherals: String,
    pub title: String,
    /// Bytes of IP.BIN (the header and the IP code after it).
    pub ip_size: u32,
    /// Initial stack pointers; 0 means the boot's default.
    pub master_stack: u32,
    pub slave_stack: u32,
    /// Where the first-read file is loaded, and how much of it (0 = all of it).
    pub first_read_addr: u32,
    pub first_read_size: u32,
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_end_matches([' ', '\0']).to_string()
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

impl IpHeader {
    /// Parses the first 256 bytes of the system area.
    pub fn parse(b: &[u8]) -> Result<IpHeader, DiscError> {
        if b.len() < HEADER {
            return Err(DiscError::NotSaturn("system area shorter than its header".into()));
        }
        if &b[..16] != HARDWARE_ID {
            return Err(DiscError::NotSaturn(format!("hardware id {:?}", String::from_utf8_lossy(&b[..16]))));
        }
        Ok(IpHeader {
            maker: text(&b[0x10..0x20]),
            product: text(&b[0x20..0x2A]),
            version: text(&b[0x2A..0x30]),
            date: text(&b[0x30..0x38]),
            device: text(&b[0x38..0x40]),
            areas: text(&b[0x40..0x4A]),
            peripherals: text(&b[0x50..0x60]),
            title: text(&b[0x60..0xD0]),
            ip_size: be32(b, 0xE0),
            master_stack: be32(b, 0xE8),
            slave_stack: be32(b, 0xEC),
            first_read_addr: be32(b, 0xF0),
            first_read_size: be32(b, 0xF4),
        })
    }

    /// Writes the header (for our own test discs). Fields longer than their slot are an error.
    pub fn write(&self, out: &mut [u8]) -> Result<(), String> {
        out[..HEADER].fill(b' ');
        out[..16].copy_from_slice(HARDWARE_ID);
        let mut put = |at: usize, len: usize, s: &str| {
            if s.len() > len {
                return Err(format!("{s:?} is longer than {len} bytes"));
            }
            out[at..at + s.len()].copy_from_slice(s.as_bytes());
            Ok(())
        };
        put(0x10, 16, &self.maker)?;
        put(0x20, 10, &self.product)?;
        put(0x2A, 6, &self.version)?;
        put(0x30, 8, &self.date)?;
        put(0x38, 8, &self.device)?;
        put(0x40, 10, &self.areas)?;
        put(0x50, 16, &self.peripherals)?;
        put(0x60, 0x70, &self.title)?;
        out[0xD0..0x100].fill(0);
        for (at, v) in [
            (0xE0, self.ip_size),
            (0xE8, self.master_stack),
            (0xEC, self.slave_stack),
            (0xF0, self.first_read_addr),
            (0xF4, self.first_read_size),
        ] {
            out[at..at + 4].copy_from_slice(&v.to_be_bytes());
        }
        Ok(())
    }

    /// True when the disc runs in region `area` (one of the area letters).
    pub fn has_area(&self, area: char) -> bool {
        self.areas.contains(area)
    }

    /// Disc number and count from `device` (`CD-1/4` gives (1, 4)); (1, 1) when unreadable.
    pub fn disc_of(&self) -> (u8, u8) {
        let parse = || {
            let (a, b) = self.device.strip_prefix("CD-")?.split_once('/')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        };
        parse().unwrap_or((1, 1))
    }
}

/// Reads the header from the disc's first data sector (LBA 150).
pub fn read_header(disc: &mut Disc) -> Result<IpHeader, DiscError> {
    let mut s = [0u8; DATA];
    disc.read_data(LEAD_IN, &mut s).map_err(|e| DiscError::NotSaturn(format!("no system area ({e})")))?;
    IpHeader::parse(&s)
}

/// Reads the whole IP.BIN (header and IP code): `ip_size` bytes from the system area's 16
/// sectors (the size is clamped to them).
pub fn read_ip(disc: &mut Disc, header: &IpHeader) -> Result<Vec<u8>, DiscError> {
    let size = (header.ip_size as usize).clamp(HEADER, 16 * DATA);
    let mut out = Vec::with_capacity(size);
    let mut s = [0u8; DATA];
    let mut lba = LEAD_IN;
    while out.len() < size {
        disc.read_data(lba, &mut s)?;
        let n = (size - out.len()).min(DATA);
        out.extend_from_slice(&s[..n]);
        lba += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> IpHeader {
        IpHeader {
            maker: "SEGA ENTERPRISES".into(),
            product: "MK-81035".into(),
            version: "V1.002".into(),
            date: "19960328".into(),
            device: "CD-1/4".into(),
            areas: "JTUE".into(),
            peripherals: "JA".into(),
            title: "SOME GAME".into(),
            ip_size: 0x2000,
            master_stack: 0,
            slave_stack: 0x06003700,
            first_read_addr: 0x06004000,
            first_read_size: 0,
        }
    }

    #[test]
    fn round_trips_and_reads_the_fields() {
        let mut b = vec![0u8; DATA];
        sample().write(&mut b).unwrap();
        assert_eq!(&b[..16], HARDWARE_ID);
        assert_eq!(&b[0x40..0x4A], b"JTUE      ");
        assert_eq!(&b[0xF0..0xF4], &[0x06, 0x00, 0x40, 0x00]);
        let h = IpHeader::parse(&b).unwrap();
        assert_eq!(h, sample());
        assert!(h.has_area('U') && !h.has_area('K'));
        assert_eq!(h.disc_of(), (1, 4));
    }

    #[test]
    fn refuses_other_discs() {
        let mut b = vec![b' '; DATA];
        b[..16].copy_from_slice(b"SEGA SEGAKATANA ");
        assert!(matches!(IpHeader::parse(&b), Err(DiscError::NotSaturn(_))));
        let mut long = sample();
        long.product = "TOO-LONG-PRODUCT".into();
        assert!(long.write(&mut vec![0u8; DATA]).is_err());
    }
}
