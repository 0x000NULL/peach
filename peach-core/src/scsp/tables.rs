//! The SCSP's curves, computed once in integers so every platform builds the same tables (no
//! floating point: the goldens are hashes of the output).
//!
//! Levels are attenuations in 1/64 octave of amplitude (0.09375 dB): ST-077's TL step 0.375 dB
//! (Table 4.18) is 4 units, its EG range 3FFh is 96 dB, ALFOS 7 is 24 dB (Table 4.24), a pan step
//! 3 dB (Table 4.28) is 32 units and the send levels' 6 dB steps (Table 4.27) are 64.

use std::sync::OnceLock;

/// 2^(i/64) for i in 0..64 has 2^(-i/64) = MANT[i] / 65536, 65536 at i = 0.
pub fn mant() -> &'static [u32; 64] {
    static T: OnceLock<[u32; 64]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0u32; 64];
        for (i, m) in t.iter_mut().enumerate() {
            // 2^(-i/64) = 2^((64 - i)/64) / 2
            let f = ((64 - i as u64) << 32) / 64;
            *m = if i == 0 { 65536 } else { ((exp2_frac(f as u32) + (1 << 16)) >> 17) as u32 };
        }
        t
    })
}

/// Scales `v` by 2^(-att/64).
#[inline]
pub fn attenuate(v: i32, att: u32) -> i32 {
    let sh = att >> 6;
    if sh >= 24 {
        return 0;
    }
    ((v as i64 * mant()[(att & 63) as usize] as i64) >> (16 + sh)) as i32
}

/// The pitch LFO's frequency factors, Q16, indexed `[PLFOS][PLFO as u8]`. Full scale (PLFO
/// -128 or +127 of 128) is Table 4.24's displacement: 7, 13.5, 27, 55, 112, 230, 494 cents.
pub fn plfo() -> &'static [[u32; 256]; 8] {
    static T: OnceLock<Box<[[u32; 256]; 8]>> = OnceLock::new();
    T.get_or_init(|| {
        // twice the cents, so 13.5 stays exact
        const CENTS2: [i64; 8] = [0, 14, 27, 54, 110, 224, 460, 988];
        let mut t = Box::new([[65536u32; 256]; 8]);
        for (s, row) in t.iter_mut().enumerate() {
            for (u, f) in row.iter_mut().enumerate() {
                let p = u as u8 as i8 as i64;
                // octaves = p/128 * cents/1200, as a Q32 fraction offset by +1 octave
                let q = (1i64 << 32) + ((p * CENTS2[s]) << 32) / (128 * 2 * 1200);
                let (whole, frac) = (q >> 32, q as u32);
                let m = exp2_frac(frac) >> 16; // Q16 in [1, 2)
                *f = ((m << whole) >> 1) as u32;
            }
        }
        t
    })
}

/// 2^f for a Q32 fraction f, as Q32 (in [2^32, 2^33)): the product of 2^(2^-k) for f's set
/// bits, each constant an integer square root of the one before.
pub fn exp2_frac(f: u32) -> u64 {
    static C: OnceLock<[u128; 33]> = OnceLock::new();
    let c = C.get_or_init(|| {
        let mut c = [0u128; 33];
        c[0] = 2 << 62; // 2.0 in Q62
        for k in 1..33 {
            c[k] = isqrt(c[k - 1] << 62);
        }
        c
    });
    let mut r: u128 = 1 << 62;
    for (k, ck) in c.iter().enumerate().skip(1) {
        if f >> (32 - k) & 1 != 0 {
            r = (r * ck) >> 62;
        }
    }
    (r >> 30) as u64
}

fn isqrt(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << (128 - n.leading_zeros()).div_ceil(2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Table 4.21's LFO frequencies, in hundredths of a hertz.
const LFO_HZ100: [u32; 32] = [
    17, 19, 23, 27, 34, 39, 45, 55, 68, 78, 92, 110, 139, 160, 187, 227, 287, 331, 392, 479, 615, 718, 860, 1080, 1440, 1720, 2150, 2870,
    4310, 5740, 8610, 17230,
];

/// Samples per LFO step (256 steps a cycle) for LFOF, rounded: 1 at 172.3 Hz, 1013 at 0.17 Hz.
pub fn lfo_period(lfof: u16) -> u32 {
    let hz = LFO_HZ100[lfof as usize & 31];
    ((4_410_000 + hz * 128) / (hz * 256)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp2_is_exact_where_it_can_be() {
        assert_eq!(exp2_frac(0), 1 << 32);
        // sqrt(2) = 1.41421356237...
        let r = exp2_frac(1 << 31);
        assert!((r as i64 - 6_074_000_999).abs() < 2, "{r}");
        assert_eq!(mant()[0], 65536);
        assert_eq!(mant()[32], 46341); // 1/sqrt(2)
    }

    #[test]
    fn attenuation_steps() {
        assert_eq!(attenuate(1 << 14, 64), 1 << 13); // 6 dB halves
        assert_eq!(attenuate(1 << 14, 0), 1 << 14);
        assert_eq!(attenuate(32767, 64 * 24), 0);
    }

    #[test]
    fn plfo_full_scale_is_the_table() {
        let t = plfo();
        assert_eq!(t[0][0x7F], 65536);
        assert_eq!(t[3][0], 65536);
        // +127/128 of 55 cents: 2^(54.57/1200) = 1.03203
        assert!((t[4][0x7F] as i64 - 67_635).abs() <= 2, "{}", t[4][0x7F]);
        // -494 cents: 2^(-494/1200) = 0.75175
        assert!((t[7][0x80] as i64 - 49_267).abs() <= 2, "{}", t[7][0x80]);
    }

    #[test]
    fn lfo_periods() {
        assert_eq!(lfo_period(0x1F), 1);
        assert_eq!(lfo_period(0), 1013);
    }
}
