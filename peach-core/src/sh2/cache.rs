//! The SH7604's 4 KB cache (SH7604 Hardware Manual section 8; notes `sh7604-modules.md` §2):
//! four ways of 64 entries of 16-byte lines, tags A28-A10, a six-bit pseudo-LRU per entry
//! (Tables 8.3/8.4), write-through with no write-allocate, no snooping. CCR at FFFFFE92h.
//!
//! The data array is kept as the manual addresses it at C0000000h: way = A11-A10, entry = A9-A4,
//! byte = A3-A0, so the two-way mode's RAM (ways 0 and 1) and the CE=0 4 KB RAM are this same
//! storage.

/// CCR bits (p230-231).
pub const CE: u8 = 0x01;
pub const ID: u8 = 0x02;
pub const OD: u8 = 0x04;
pub const TW: u8 = 0x08;
pub const CP: u8 = 0x10;

const VALID: u32 = 1 << 31;

pub struct Cache {
    /// Per entry and way: the tag (A28-A10, as `addr >> 10 & 0x7FFFF`) and VALID.
    tags: [[u32; 4]; 64],
    /// Per entry: the six LRU bits (b5 = 0-1, b4 = 0-2, b3 = 0-3, b2 = 1-2, b1 = 1-3, b0 = 2-3).
    lru: [u8; 64],
    /// The data array, as addressed at C0000000h.
    pub data: Box<[u8; 4096]>,
    pub ccr: u8,
}

impl Default for Cache {
    fn default() -> Self {
        Cache { tags: [[0; 4]; 64], lru: [0; 64], data: Box::new([0; 4096]), ccr: 0 }
    }
}

/// What a cached read found.
pub enum Lookup {
    /// The line is in way `w`.
    Hit(usize),
    /// Not in the cache: fill way `w` (the LRU victim) with the line.
    Fill(usize),
    /// Not in the cache and replacement is off (OD/ID): read memory directly.
    Bypass,
}

#[inline]
fn entry(addr: u32) -> usize {
    (addr >> 4 & 63) as usize
}

#[inline]
fn tag(addr: u32) -> u32 {
    addr >> 10 & 0x7FFFF
}

impl Cache {
    pub fn enabled(&self) -> bool {
        self.ccr & CE != 0
    }

    /// Writes CCR. CP purges every line (V and LRU cleared) and always reads back 0 (p230).
    pub fn write_ccr(&mut self, v: u8) {
        if v & CP != 0 {
            self.purge_all();
        }
        self.ccr = v & !(CP | 0x20);
    }

    pub fn purge_all(&mut self) {
        for t in self.tags.iter_mut() {
            for w in t.iter_mut() {
                *w &= !VALID;
            }
        }
        self.lru = [0; 64];
    }

    #[inline]
    fn find(&self, addr: u32) -> Option<usize> {
        let (e, t) = (entry(addr), tag(addr) | VALID);
        self.tags[e].iter().position(|&x| x == t)
    }

    /// Table 8.3: marks way `w` of `addr`'s entry most recently used.
    #[inline]
    fn touch(&mut self, e: usize, w: usize) {
        let l = &mut self.lru[e];
        *l = match w {
            0 => *l & !0b111000,
            1 => (*l & !0b100110) | 0b100000,
            2 => (*l & !0b010101) | 0b010100,
            _ => *l | 0b001011,
        };
    }

    /// Table 8.4: the way to replace (two-way mode replaces only ways 2 and 3, p238).
    fn victim(&self, e: usize) -> usize {
        let l = self.lru[e];
        if self.ccr & TW != 0 {
            return if l & 1 != 0 { 2 } else { 3 };
        }
        if l & 0b111000 == 0b111000 {
            0
        } else if l & 0b100110 == 0b000110 {
            1
        } else if l & 0b010101 == 0b000001 {
            2
        } else {
            3
        }
    }

    /// The data-array offset of `addr`'s line if it is cached, touching nothing.
    #[inline]
    pub fn peek(&self, addr: u32) -> Option<usize> {
        self.find(addr).map(|w| Self::line(addr, w))
    }

    /// A cached-area read of `addr` by an instruction fetch (`fetch`) or a data access.
    #[inline]
    pub fn lookup(&mut self, addr: u32, fetch: bool) -> Lookup {
        let e = entry(addr);
        if let Some(w) = self.find(addr) {
            self.touch(e, w);
            return Lookup::Hit(w);
        }
        let no_replace = if fetch { self.ccr & ID != 0 } else { self.ccr & OD != 0 };
        if no_replace {
            return Lookup::Bypass;
        }
        let w = self.victim(e);
        // The tag and V are written at once, before the memory read (p238).
        self.tags[e][w] = tag(addr) | VALID;
        self.touch(e, w);
        Lookup::Fill(w)
    }

    /// The data-array offset of `addr`'s line in way `w`.
    #[inline]
    pub fn line(addr: u32, w: usize) -> usize {
        w << 10 | entry(addr) << 4
    }

    /// A write to the cached area: on a hit the data array is updated too (p235). Returns the
    /// way when it hit.
    #[inline]
    pub fn write_hit(&mut self, addr: u32) -> Option<usize> {
        let w = self.find(addr)?;
        self.touch(entry(addr), w);
        Some(w)
    }

    /// A write to the associative purge area: invalidates `addr`'s line in every way (p240).
    pub fn purge_line(&mut self, addr: u32) {
        let (e, t) = (entry(addr), tag(addr) | VALID);
        for w in self.tags[e].iter_mut() {
            if *w == t {
                *w &= !VALID;
            }
        }
    }

    /// Address array read (60000000h-600003FFh, longword): the way from CCR.W1-W0; tag in
    /// 28-10, LRU in 9-4, V in 2 (Fig 8.11 as reconstructed in the notes).
    pub fn read_address_array(&self, addr: u32) -> u32 {
        let (e, w) = (entry(addr), (self.ccr >> 6) as usize);
        let t = self.tags[e][w];
        (t & 0x7FFFF) << 10 | (self.lru[e] as u32) << 4 | if t & VALID != 0 { 4 } else { 0 }
    }

    /// Address array write: tag and V from the address, LRU from the data (p241).
    pub fn write_address_array(&mut self, addr: u32, data: u32) {
        let (e, w) = (entry(addr), (self.ccr >> 6) as usize);
        self.tags[e][w] = tag(addr) | if addr & 4 != 0 { VALID } else { 0 };
        self.lru[e] = (data >> 4 & 0x3F) as u8;
    }

    #[cfg(feature = "savestate")]
    pub fn save(&self, out: &mut Vec<u8>) {
        for e in &self.tags {
            for w in e {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        out.extend_from_slice(&self.lru);
        out.extend_from_slice(&self.data[..]);
        out.push(self.ccr);
    }
}

crate::fields!(Cache { tags, lru, data, ccr });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_replaces_three_two_one_zero_from_reset() {
        // p238: from LRU = 000000 the first victims are ways 3, 2, 1, 0
        let mut c = Cache { ccr: CE, ..Default::default() };
        let order: Vec<usize> = (0..4)
            .map(|i| match c.lookup(0x0600_0000 + i * 0x400, false) {
                Lookup::Fill(w) => w,
                _ => panic!("expected a fill"),
            })
            .collect();
        assert_eq!(order, [3, 2, 1, 0]);
        // all four in: hits now, and a fifth line replaces the least recently used (way 3)
        assert!(matches!(c.lookup(0x0600_0000, false), Lookup::Hit(3)));
        assert!(matches!(c.lookup(0x0600_1000, false), Lookup::Fill(2)));
    }

    #[test]
    fn two_way_mode_uses_ways_two_and_three() {
        let mut c = Cache { ccr: CE | TW, ..Default::default() };
        let mut ways = vec![];
        for i in 0..4 {
            if let Lookup::Fill(w) = c.lookup(0x0600_0000 + i * 0x400, false) {
                ways.push(w);
            }
        }
        assert_eq!(ways, [3, 2, 3, 2]);
    }

    #[test]
    fn purges_and_the_address_array() {
        let mut c = Cache { ccr: CE, ..Default::default() };
        assert!(matches!(c.lookup(0x0600_0040, false), Lookup::Fill(3)));
        c.purge_line(0x0600_0048);
        assert!(matches!(c.lookup(0x0600_0040, false), Lookup::Fill(_)), "the line was invalidated");
        c.write_ccr(CE | 0xC0 | CP);
        assert_eq!(c.ccr, CE | 0xC0, "CP reads 0");
        assert_eq!(c.read_address_array(0x6000_0040) & 4, 0, "purged");
        c.write_address_array(0x6000_0040 | 0x0600_0000 & 0x1FFF_FC00 | 4, 0);
        assert_eq!(c.read_address_array(0x6000_0040) >> 10, 0x0600_0000 >> 10 & 0x7FFFF);
        assert!(matches!(c.lookup(0x0600_0040, false), Lookup::Hit(3)), "way 3 per CCR.W1-W0");
    }
}
