//! The A-bus cartridge slot. Only the Extended RAM Cartridge is modelled (Technical Bulletin #47):
//! DRAM0 at 22400000h and DRAM1 at 22600000h, 512 KB each on the 8 Mbit cart and 2 MB each on the
//! 32 Mbit one, and the ID byte at 24FFFFFFh (5Ah / 5Ch). An empty slot reads all ones.
//!
//! Which cart is in comes from the disc: a title that supports the RAM cart lists "W" among its
//! peripherals in IP.BIN (TB#47 §6), and gets the 32 Mbit cart (the larger one serves titles
//! written for either, since they must accept both IDs; TB#47 §5). Settings can override it.
//!
//! Not in the bulletin, so taken as simplest: the 8 Mbit cart's DRAMs do not mirror into the rest
//! of their 2 MB windows (that space reads as open bus); the initialisation write (257EFFFEh) and
//! the A-bus set registers change nothing here; the cart's accesses take the A-bus wait states.

use crate::state::{Field, Reader, StateError, Writer};

/// The cartridge in the slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CartKind {
    #[default]
    None,
    /// 8 Mbit Extended RAM Cartridge (1 MB).
    Ram1M,
    /// 32 Mbit Extended RAM Cartridge (4 MB).
    Ram4M,
}

impl CartKind {
    /// The cart a disc asks for: the RAM cart when its peripherals list "W" (TB#47 §6).
    pub fn for_peripherals(peripherals: &str) -> CartKind {
        if peripherals.contains('W') { CartKind::Ram4M } else { CartKind::None }
    }

    /// The bytes of RAM on the cart.
    pub fn ram_size(self) -> usize {
        match self {
            CartKind::None => 0,
            CartKind::Ram1M => 0x10_0000,
            CartKind::Ram4M => 0x40_0000,
        }
    }

    /// The ID read at 24FFFFFFh (TB#47 Table 2), or None for an empty slot.
    pub fn id(self) -> Option<u8> {
        match self {
            CartKind::None => None,
            CartKind::Ram1M => Some(0x5A),
            CartKind::Ram4M => Some(0x5C),
        }
    }

    fn code(self) -> u8 {
        self as u8
    }
}

/// The slot: the cart's kind and its RAM.
#[derive(Default)]
pub struct Cart {
    pub kind: CartKind,
    pub ram: Box<[u8]>,
}

/// The cart's ID address, A28-A0.
pub const ID_ADDR: u32 = 0x04FF_FFFF;

impl Cart {
    pub fn new(kind: CartKind) -> Cart {
        Cart { kind, ram: vec![0u8; kind.ram_size()].into_boxed_slice() }
    }

    /// The offset in `ram` of address `a` (A28-A0), or None when no RAM answers there.
    #[inline]
    pub fn ram_offset(&self, a: u32) -> Option<usize> {
        let half = match self.kind {
            CartKind::None => return None,
            CartKind::Ram1M => 0x8_0000,
            CartKind::Ram4M => 0x20_0000,
        };
        let (base, i) = match a {
            0x0240_0000..=0x025F_FFFF => (0, a - 0x0240_0000),
            0x0260_0000..=0x027F_FFFF => (half, a - 0x0260_0000),
            _ => return None,
        };
        (i < half).then_some((base + i) as usize)
    }
}

impl Field for Cart {
    fn put(&self, w: &mut Writer) {
        self.kind.code().put(w);
        self.ram.put(w);
    }
    fn get(&mut self, r: &mut Reader) -> Result<(), StateError> {
        let mut code = 0u8;
        code.get(r)?;
        // a state for another cart is not this machine's (its RAM would not fit)
        if code != self.kind.code() {
            return Err(StateError::Section(*b"CART"));
        }
        self.ram.get(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_of_both_carts() {
        let big = Cart::new(CartKind::Ram4M);
        assert_eq!(big.ram_offset(0x0240_0000), Some(0));
        assert_eq!(big.ram_offset(0x025F_FFFF), Some(0x1F_FFFF));
        assert_eq!(big.ram_offset(0x0260_0000), Some(0x20_0000));
        assert_eq!(big.ram_offset(0x027F_FFFF), Some(0x3F_FFFF));
        assert_eq!(big.ram_offset(0x0280_0000), None);
        let small = Cart::new(CartKind::Ram1M);
        assert_eq!(small.ram_offset(0x0247_FFFF), Some(0x7_FFFF));
        assert_eq!(small.ram_offset(0x0248_0000), None);
        assert_eq!(small.ram_offset(0x0260_0000), Some(0x8_0000));
        assert_eq!(small.ram_offset(0x0267_FFFF), Some(0xF_FFFF));
        assert_eq!(small.ram_offset(0x0268_0000), None);
        assert_eq!(Cart::default().ram_offset(0x0240_0000), None);
    }

    #[test]
    fn the_bus_reaches_the_cart() {
        use crate::sh2::Sh2Bus;
        let mut b = crate::bus::Bus::default();
        // an empty slot: open bus, ID included
        assert_eq!(b.read8(0, 0x24FF_FFFF, 0), 0xFF);
        assert_eq!(b.read32(0, 0x2240_0000, 0), 0xFFFF_FFFF);
        b.cart = Cart::new(CartKind::Ram4M);
        assert_eq!(b.read8(0, 0x24FF_FFFF, 0), 0x5C);
        assert_eq!(b.read16(0, 0x24FF_FFFE, 0) & 0xFF, 0x5C);
        // the initialisation write (TB#47 §4) is accepted and changes nothing
        b.write16(0, 0x257E_FFFE, 1, 0);
        // every width, both DRAMs, and the cache-through mirror
        b.write32(0, 0x2240_0000, 0x1234_5678, 0);
        b.write16(0, 0x227F_FFFE, 0xBEEF, 0);
        b.write8(0, 0x2260_0001, 0x42, 0);
        assert_eq!(b.read32(0, 0x0240_0000, 0), 0x1234_5678);
        assert_eq!(b.read16(0, 0x227F_FFFE, 0), 0xBEEF);
        assert_eq!(b.read8(0, 0x2260_0001, 0), 0x42);
        assert_eq!(b.cart.ram[0x20_0001], 0x42);
        // the small cart: the rest of each window is open bus
        b.cart = Cart::new(CartKind::Ram1M);
        assert_eq!(b.read8(0, 0x24FF_FFFF, 0), 0x5A);
        b.write8(0, 0x2248_0000, 7, 0);
        assert_eq!(b.read8(0, 0x2248_0000, 0), 0xFF);
    }

    #[test]
    fn the_disc_picks_the_cart() {
        assert_eq!(CartKind::for_peripherals("JW"), CartKind::Ram4M);
        assert_eq!(CartKind::for_peripherals("JA"), CartKind::None);
        assert_eq!(CartKind::Ram4M.id(), Some(0x5C));
        assert_eq!(CartKind::Ram1M.id(), Some(0x5A));
    }
}
