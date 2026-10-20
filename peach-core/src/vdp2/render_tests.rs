//! Host-side checks of the VDP2 renderer: registers, VRAM and color RAM set directly, pixels
//! read back. Expected colors follow from the setups by the manual's rules cited in render.rs.

use super::*;

fn vdp() -> Vdp2 {
    let mut v = Vdp2::default();
    // display on, 320 x 224
    v.write(reg::TVMD, 0x8000);
    v
}

fn vram16(v: &mut Vdp2, a: usize, x: u16) {
    v.vram[a..a + 2].copy_from_slice(&x.to_be_bytes());
}

fn vram32(v: &mut Vdp2, a: usize, x: u32) {
    v.vram[a..a + 4].copy_from_slice(&x.to_be_bytes());
}

fn cram16(v: &mut Vdp2, i: usize, x: u16) {
    v.cram[2 * i..2 * i + 2].copy_from_slice(&x.to_be_bytes());
}

fn no_sprite() -> Vec<u8> {
    vec![0; 512 * 256 * 2]
}

fn draw(v: &Vdp2) -> Picture {
    let fb = no_sprite();
    render(v, &SpriteLayer { fb: &fb, width: 512, eight_bit: false, rotated: false })
}

fn px(p: &Picture, x: usize, y: usize) -> [u8; 3] {
    let i = (y * p.width as usize + x) * 4;
    [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
}

/// RGB555 as the renderer widens it.
fn c15(r: u16, g: u16, b: u16) -> u16 {
    b << 10 | g << 5 | r
}

fn wide(r: u16, g: u16, b: u16) -> [u8; 3] {
    [(r << 3) as u8, (g << 3) as u8, (b << 3) as u8]
}

/// A back screen of one color at VRAM 7FFFEh.
fn back(v: &mut Vdp2, color: u16) {
    vram16(v, 0x7FFFE, color);
    v.write(reg::BKTAU, 0x0003);
    v.write(reg::BKTAL, 0xFFFF);
}

/// NBG0: one-word 16-color 1x1 cells, plane 1x1, map A..D at VRAM 0 (page 0), characters at
/// 4000h (character number 200h), increments 1.
fn nbg0_cells(v: &mut Vdp2) {
    v.write(reg::BGON, 0x0001);
    v.write(reg::CHCTLA, 0x0000);
    v.write(reg::PNCN0, 0x8000);
    v.write(reg::PRINA, 0x0003);
    v.write(reg::SCXIN0 + 8, 1);
    v.write(reg::SCXIN0 + 12, 1);
}

#[test]
fn display_off_is_black_or_the_back_screen() {
    let mut v = Vdp2::default();
    back(&mut v, c15(31, 0, 0));
    assert_eq!(px(&draw(&v), 10, 10), [0, 0, 0]);
    v.write(reg::TVMD, 0x0100);
    assert_eq!(px(&draw(&v), 10, 10), wide(31, 0, 0));
}

#[test]
fn back_screen_one_color_or_per_line() {
    let mut v = vdp();
    back(&mut v, c15(1, 2, 3));
    let p = draw(&v);
    assert_eq!((p.width, p.height), (320, 224));
    assert_eq!(px(&p, 0, 0), wide(1, 2, 3));
    assert_eq!(px(&p, 319, 223), wide(1, 2, 3));
    // per line: BKCLMD, the table at 10000h
    for line in 0..224u16 {
        vram16(&mut v, 0x10000 + 2 * line as usize, c15(line & 31, 0, 0));
    }
    v.write(reg::BKTAU, 0x8000);
    v.write(reg::BKTAL, 0x8000);
    let p = draw(&v);
    assert_eq!(px(&p, 5, 7), wide(7, 0, 0));
    assert_eq!(px(&p, 5, 40), wide(8, 0, 0));
}

#[test]
fn nbg0_16_color_cells_with_palette_flip_and_scroll() {
    let mut v = vdp();
    back(&mut v, c15(0, 0, 31));
    nbg0_cells(&mut v);
    // pattern name (0,0): palette 3, character 200h; (1,0): the same, horizontally flipped
    vram16(&mut v, 0, 0x3000 | 0x200);
    vram16(&mut v, 2, 0x3000 | 0x400 | 0x200);
    // character 200h at 4000h: row 0 = dots 1..8 (the high nibble first)
    vram32(&mut v, 0x4000, 0x1234_5678);
    for i in 1..9 {
        cram16(&mut v, 0x30 + i, c15(i as u16, 0, 0));
    }
    let p = draw(&v);
    assert_eq!(px(&p, 0, 0), wide(1, 0, 0));
    assert_eq!(px(&p, 7, 0), wide(8, 0, 0));
    assert_eq!(px(&p, 8, 0), wide(8, 0, 0), "flipped");
    assert_eq!(px(&p, 15, 0), wide(1, 0, 0), "flipped");
    // row 1 is all 0: transparent, the back screen shows
    assert_eq!(px(&p, 0, 1), wide(0, 0, 31));
    // ... unless the transparency code is off
    v.write(reg::BGON, 0x0101);
    cram16(&mut v, 0x30, c15(0, 31, 0));
    assert_eq!(px(&draw(&v), 0, 1), wide(0, 31, 0));
    // scroll x by 3: dot 3 at the left edge
    v.write(reg::SCXIN0, 3);
    assert_eq!(px(&draw(&v), 0, 0), wide(4, 0, 0));
    // a half increment doubles the dots
    v.write(reg::SCXIN0, 0);
    v.write(reg::SCXIN0 + 8, 0);
    v.write(reg::SCXIN0 + 10, 0x8000);
    let p = draw(&v);
    assert_eq!((px(&p, 2, 0), px(&p, 3, 0)), (wide(2, 0, 0), wide(2, 0, 0)));
}

#[test]
fn one_word_supplement_data_and_both_modes() {
    // 1x1, 16 colors, mode 0: palette 7-4 from bits 15-12, 6-4 from SPLT, character 14-10 from SCN
    let pn = decode_pattern_name(0xA_C05, false, 0x00A0 | 0x0003, false, true);
    assert_eq!(pn, PatternName { character: 0x0C05, palette: 0x5A, vflip: true, hflip: true, pr: false, cc: false });
    // mode 1: twelve character bits, no flips, SCN 4-2 on top
    let pn = decode_pattern_name(0xAC05, false, 0x4000 | 0x0014, false, true);
    assert_eq!((pn.character, pn.vflip, pn.hflip), (0x5C05, false, false));
    // 2x2, 256 colors, mode 0: bits 9-0 are character 11-2, SCN 1-0 the bottom
    let pn = decode_pattern_name(0x7003, false, 0x0203, true, false);
    assert_eq!(pn, PatternName { character: 0x000F, palette: 0x70, vflip: false, hflip: false, pr: true, cc: false });
    // 2x2 mode 1: bits 11-0 are 13-2, SCN bit 4 is 14
    let pn = decode_pattern_name(0x0FFF, false, 0x4000 | 0x0013, true, false);
    assert_eq!(pn.character, 0x7FFF);
    // two words: flips, PR, palette, fifteen character bits
    let pn = decode_pattern_name(0xE07F_7FFF, true, 0, false, false);
    assert_eq!(pn, PatternName { character: 0x7FFF, palette: 0x7F, vflip: true, hflip: true, pr: true, cc: false });
    // the special color calculation bit: bit 28, or the supplement data's bit 8
    assert!(decode_pattern_name(0x1000_0000, true, 0, false, false).cc);
    assert!(decode_pattern_name(0, false, 0x8100, false, true).cc);
}

#[test]
fn nbg1_256_colors_two_word_names_2x2_characters() {
    let mut v = vdp();
    back(&mut v, 0);
    v.write(reg::BGON, 0x0002);
    // NBG1: 256 colors, 2x2
    v.write(reg::CHCTLA, 0x1100);
    v.write(reg::PNCN0 + 2, 0x0000);
    v.write(reg::PRINA, 0x0100);
    v.write(reg::SCXIN1 + 8, 1);
    v.write(reg::SCXIN1 + 12, 1);
    // map value 2 (2-word, 2x2: 1000h a page) for all planes
    v.write(reg::MPABN0 + 4, 0x0202);
    v.write(reg::MPABN0 + 6, 0x0202);
    // character (0,0): palette 10h (256 colors use palette bits 6-4: bank 1), character
    // number 200h at 4000h, vertically flipped
    vram32(&mut v, 0x2000, 0x8010_0200);
    // cells 0..3 of the character, each 64 bytes; fill each cell with its own dot code
    for cell in 0..4 {
        for i in 0..64 {
            v.vram[0x4000 + cell * 64 + i] = 0x10 + cell as u8;
        }
    }
    for cell in 0..4u16 {
        // palette 10h -> 256-color bank 1 (bits 6-4): color 100h + code
        cram16(&mut v, 0x110 + cell as usize, c15(0, cell + 1, 0));
    }
    let p = draw(&v);
    // vflip: the bottom cells (2, 3) on top
    assert_eq!(px(&p, 0, 0), wide(0, 3, 0));
    assert_eq!(px(&p, 8, 0), wide(0, 4, 0));
    assert_eq!(px(&p, 0, 8), wide(0, 1, 0));
    assert_eq!(px(&p, 15, 15), wide(0, 2, 0));
}

#[test]
fn priorities_sort_and_ties_go_by_table_11_1() {
    let mut v = vdp();
    back(&mut v, 0);
    // NBG2 and NBG3, 16 colors 1x1 one-word, sharing one solid character at 0x1000
    v.write(reg::BGON, 0x000C);
    v.write(reg::PNCN0 + 4, 0x8000);
    v.write(reg::PNCN0 + 6, 0x8000);
    v.write(reg::MPABN0 + 8, 0x0000);
    v.write(reg::MPABN0 + 12, 0x0101);
    v.write(reg::MPABN0 + 14, 0x0101);
    // NBG2: page 0 names -> character 80h (1000h), palette 1; NBG3: page 1 (2000h) names ->
    // the same character, palette 2
    for i in 0..64 * 64 {
        vram16(&mut v, 2 * i, 0x1080);
        vram16(&mut v, 0x2000 + 2 * i, 0x2080);
    }
    for i in 0..32 {
        v.vram[0x1000 + i] = 0x11;
    }
    cram16(&mut v, 0x11, c15(10, 0, 0));
    cram16(&mut v, 0x21, c15(0, 10, 0));
    v.write(reg::PRINB, 0x0302);
    assert_eq!(px(&draw(&v), 4, 4), wide(0, 10, 0), "NBG3 at 3 over NBG2 at 2");
    v.write(reg::PRINB, 0x0303);
    assert_eq!(px(&draw(&v), 4, 4), wide(10, 0, 0), "a tie: NBG2 over NBG3");
    v.write(reg::PRINB, 0x0300);
    assert_eq!(px(&draw(&v), 4, 4), wide(0, 10, 0), "priority 0 is transparent");
    // special priority mode 1: the pattern name's PR bit (the supplement data) sets the LSB
    v.write(reg::PRINB, 0x0302);
    v.write(reg::PNCN0 + 4, 0x8200);
    v.write(reg::SFPRMD, 0x0010);
    assert_eq!(px(&draw(&v), 4, 4), wide(10, 0, 0), "NBG2 becomes 3 and wins the tie");
}

#[test]
fn bitmaps_rgb_and_palette() {
    let mut v = vdp();
    back(&mut v, 0);
    v.write(reg::BGON, 0x0001);
    v.write(reg::PRINA, 0x0001);
    v.write(reg::SCXIN0 + 8, 1);
    v.write(reg::SCXIN0 + 12, 1);
    // NBG0: bitmap 512x256, 32768 colors, at map offset 1 (20000h)
    v.write(reg::CHCTLA, 0x0032);
    v.write(reg::MPOFN, 0x0001);
    vram16(&mut v, 0x20000 + (3 * 512 + 5) * 2, 0x8000 | c15(5, 6, 7));
    let p = draw(&v);
    assert_eq!(px(&p, 5, 3), wide(5, 6, 7));
    assert_eq!(px(&p, 6, 3), [0, 0, 0], "MSB 0: transparent");
    // 256 colors with the bitmap palette number 2 (palette bits 6-4 = 2: bank 200h)
    v.write(reg::CHCTLA, 0x0012);
    v.write(reg::BMPNA, 0x0002);
    v.vram[0x20000 + 10 * 512 + 20] = 0x33;
    cram16(&mut v, 0x233, c15(31, 31, 0));
    assert_eq!(px(&draw(&v), 20, 10), wide(31, 31, 0));
    // the bitmap repeats past its size
    v.write(reg::SCXIN0, 512);
    assert_eq!(px(&draw(&v), 20, 10), wide(31, 31, 0));
}

#[test]
fn color_ram_modes_and_offsets() {
    let mut v = vdp();
    back(&mut v, 0);
    nbg0_cells(&mut v);
    vram16(&mut v, 0, 0x1200);
    v.vram[0x4000] = 0x50;
    // mode 1: the offset puts the color at 100h * offset + 15h
    v.write(reg::RAMCTL, 0x1000);
    v.write(reg::CRAOFA, 0x0003);
    cram16(&mut v, 0x315, c15(9, 9, 9));
    assert_eq!(px(&draw(&v), 0, 0), wide(9, 9, 9));
    // mode 0: 1024 colors, address bit 10 dropped (offset 7: 715h -> 315h)
    v.write(reg::RAMCTL, 0x0000);
    v.write(reg::CRAOFA, 0x0007);
    assert_eq!(px(&draw(&v), 0, 0), wide(9, 9, 9));
    // mode 2: 32-bit colors, B G R in bits 23-0, the same 1024 addresses
    v.write(reg::RAMCTL, 0x2000);
    v.cram[0x315 * 4..0x315 * 4 + 4].copy_from_slice(&[0, 0x30, 0x20, 0x10]);
    assert_eq!(px(&draw(&v), 0, 0), [0x10, 0x20, 0x30]);
}

#[test]
fn deep_nbg0_hides_nbg2() {
    let mut v = vdp();
    back(&mut v, c15(3, 3, 3));
    // NBG0 off but at 2048 colors: NBG2 still cannot show (p.61)
    v.write(reg::BGON, 0x0004);
    v.write(reg::CHCTLA, 0x0020);
    v.write(reg::BGON, 0x0404);
    v.write(reg::PRINB, 0x0007);
    v.write(reg::PNCN0 + 4, 0x8000);
    v.write(reg::CHCTLA, 0x0000);
    cram16(&mut v, 0, c15(31, 0, 0));
    // with NBG0 at 16 colors NBG2 (all-zero names, transparency code off) shows color 0
    assert_eq!(px(&draw(&v), 1, 1), wide(31, 0, 0));
    v.write(reg::CHCTLA, 0x0020);
    assert_eq!(px(&draw(&v), 1, 1), wide(3, 3, 3));
}

#[test]
fn sprites_palette_types_rgb_and_priority() {
    let mut v = vdp();
    back(&mut v, 0);
    let mut fb = vec![0u8; 512 * 256 * 2];
    let set = |fb: &mut Vec<u8>, x: usize, y: usize, d: u16| fb[(y * 512 + x) * 2..(y * 512 + x) * 2 + 2].copy_from_slice(&d.to_be_bytes());
    // type 0: PR1-0 in bits 15-14, dot color in 10-0
    set(&mut fb, 1, 1, 0x4000 | 0x123);
    set(&mut fb, 2, 1, 0x0000);
    // priority registers: 0 -> 0 (transparent), 1 -> 5
    v.write(reg::PRISA, 0x0500);
    // sprite color RAM offset 1: 123h + 100h
    v.write(reg::CRAOFB, 0x0010);
    v.write(reg::RAMCTL, 0x1000);
    cram16(&mut v, 0x223, c15(20, 21, 22));
    let p = render(&v, &layer(&fb));
    assert_eq!(px(&p, 1, 1), wide(20, 21, 22));
    assert_eq!(px(&p, 2, 1), [0, 0, 0], "all bits 0: transparent");
    // priority 0 selected: transparent
    set(&mut fb, 3, 1, 0x0123);
    assert_eq!(px(&render(&v, &layer(&fb)), 3, 1), [0, 0, 0]);
    // RGB dots with SPCLMD use priority register 0
    v.write(reg::SPCTL, 0x0020);
    v.write(reg::PRISA, 0x0502);
    set(&mut fb, 4, 1, 0x8000 | c15(1, 2, 3));
    assert_eq!(px(&render(&v, &layer(&fb)), 4, 1), wide(1, 2, 3));
    // a scroll screen above the sprite's priority covers it
    nbg0_cells(&mut v);
    v.write(reg::PRINA, 0x0006);
    v.write(reg::BGON, 0x0101);
    cram16(&mut v, 0, c15(31, 31, 31));
    assert_eq!(px(&render(&v, &layer(&fb)), 1, 1), wide(31, 31, 31));
    v.write(reg::PRINA, 0x0005);
    assert_eq!(px(&render(&v, &layer(&fb)), 1, 1), wide(20, 21, 22), "a tie: the sprite wins");
}

fn layer(fb: &[u8]) -> SpriteLayer<'_> {
    SpriteLayer { fb, width: 512, eight_bit: false, rotated: false }
}

#[test]
fn eight_bit_sprites_share_bits() {
    let mut v = vdp();
    back(&mut v, 0);
    v.write(reg::RAMCTL, 0x1000);
    // type C: bit 7 is PR0 and dot color bit 7
    v.write(reg::SPCTL, 0x000C);
    v.write(reg::PRISA, 0x0700);
    let mut fb = vec![0u8; 1024 * 256];
    fb[2 * 1024 + 9] = 0x85;
    cram16(&mut v, 0x85, c15(7, 7, 7));
    let p = render(&v, &SpriteLayer { fb: &fb, width: 1024, eight_bit: true, rotated: false });
    assert_eq!(px(&p, 9, 2), wide(7, 7, 7));
}

#[test]
fn color_offset_adds_and_clamps() {
    let mut v = vdp();
    back(&mut v, c15(16, 16, 16));
    // the back screen through offset B: red +127, green -200 (9-bit), blue +1
    v.write(reg::CLOFEN, 0x0020);
    v.write(reg::CLOFSL, 0x0020);
    v.write(reg::COAR + 6, 0x007F);
    v.write(reg::COAR + 8, 0x1FF & (-200i16 as u16));
    v.write(reg::COAR + 10, 0x0001);
    assert_eq!(px(&draw(&v), 0, 0), [255, 0, 129]);
}

#[test]
fn widths_follow_the_mode() {
    let mut v = vdp();
    v.write(reg::TVMD, 0x8013);
    let p = draw(&v);
    assert_eq!((p.width, p.height), (704, 240));
    assert_eq!(p.rgba.len(), 704 * 240 * 4);
}

const RED: [u8; 3] = [248, 0, 0];
const GREEN: [u8; 3] = [0, 248, 0];
const BLUE: [u8; 3] = [0, 0, 248];

/// NBG0 and NBG1 as 512x256 256-color bitmaps filling the screen: NBG0 (at 0) is color 1, red,
/// at priority 2; NBG1 (at 40000h) color 2, green, at priority 1; the back screen blue.
fn two_screens(v: &mut Vdp2) {
    back(v, c15(0, 0, 31));
    v.write(reg::BGON, 0x0003);
    v.write(reg::CHCTLA, 0x1212);
    v.write(reg::MPOFN, 0x0020);
    v.write(reg::PRINA, 0x0102);
    for b in [reg::SCXIN0, reg::SCXIN1] {
        v.write(b + 8, 1);
        v.write(b + 12, 1);
    }
    v.vram[..0x20000].fill(1);
    v.vram[0x40000..0x60000].fill(2);
    cram16(v, 1, c15(31, 0, 0));
    cram16(v, 2, c15(0, 31, 0));
}

/// Window 0 (or 1) as a rectangle, in normal-mode register units (dots * 2).
fn rect(v: &mut Vdp2, w: usize, x0: u16, y0: u16, x1: u16, y1: u16) {
    for (i, r) in [x0 * 2, y0, x1 * 2, y1].into_iter().enumerate() {
        v.write(reg::WPSX0 + 8 * w + 2 * i, r);
    }
}

#[test]
fn rectangle_windows_inside_outside_and_logic() {
    let mut v = vdp();
    two_screens(&mut v);
    rect(&mut v, 0, 10, 5, 19, 9);
    rect(&mut v, 1, 15, 5, 29, 9);
    // NBG0 transparent inside window 0: the borders are inside
    v.write(reg::WCTLA, 0x0002);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 5), px(&p, 19, 9)), (GREEN, GREEN));
    assert_eq!((px(&p, 9, 5), px(&p, 20, 5), px(&p, 10, 4), px(&p, 10, 10)), (RED, RED, RED, RED));
    // outside
    v.write(reg::WCTLA, 0x0003);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 5), px(&p, 9, 5), px(&p, 10, 10)), (RED, GREEN, GREEN));
    // OR and AND of windows 0 and 1
    v.write(reg::WCTLA, 0x000A);
    let p = draw(&v);
    assert_eq!((px(&p, 12, 6), px(&p, 25, 6), px(&p, 30, 6)), (GREEN, GREEN, RED));
    v.write(reg::WCTLA, 0x008A);
    let p = draw(&v);
    assert_eq!((px(&p, 12, 6), px(&p, 17, 6), px(&p, 25, 6)), (RED, GREEN, RED));
    // nothing enabled: OR is nowhere, AND everywhere (p.193)
    v.write(reg::WCTLA, 0x0080);
    assert_eq!(px(&draw(&v), 100, 100), GREEN);
    v.write(reg::WCTLA, 0x0000);
    assert_eq!(px(&draw(&v), 12, 6), RED);
    // NBG1's control byte is the high byte; a start past the end leaves the window empty
    v.write(reg::WCTLA, 0x0200);
    v.write(reg::PRINA, 0x0201);
    assert_eq!(px(&draw(&v), 12, 6), RED);
    rect(&mut v, 0, 19, 5, 10, 9);
    assert_eq!(px(&draw(&v), 12, 6), GREEN);
}

#[test]
fn hi_res_window_units() {
    let mut v = vdp();
    two_screens(&mut v);
    // 640 dots: the registers are dots
    v.write(reg::TVMD, 0x8002);
    for (i, r) in [100, 0, 101, 0].into_iter().enumerate() {
        v.write(reg::WPSX0 + 2 * i, r);
    }
    v.write(reg::WCTLA, 0x0002);
    let p = draw(&v);
    assert_eq!((px(&p, 99, 0), px(&p, 100, 0), px(&p, 101, 0), px(&p, 102, 0)), (RED, GREEN, GREEN, RED));
    assert_eq!(window_h(0x1FF, 6, false), 0x3FE);
    assert_eq!(window_h(0x1FF, 6, true), 0x3FF);
    assert_eq!(window_h(0x1FF, 4, false), 0x1FF);
}

#[test]
fn line_window_table() {
    let mut v = vdp();
    two_screens(&mut v);
    // the vertical range from the rectangle (lines 5-6), the span per line from the table at
    // 60000h (LWTA = 30000h)
    rect(&mut v, 0, 0, 5, 0, 6);
    v.write(reg::LWTA0U, 0x8003);
    v.write(reg::LWTA0U + 2, 0x0000);
    vram16(&mut v, 0x60000 + 5 * 4, 30 * 2);
    vram16(&mut v, 0x60000 + 5 * 4 + 2, 39 * 2);
    vram16(&mut v, 0x60000 + 6 * 4, 50 * 2);
    vram16(&mut v, 0x60000 + 6 * 4 + 2, 50 * 2);
    vram16(&mut v, 0x60000 + 7 * 4 + 2, 300 * 2);
    v.write(reg::WCTLA, 0x0002);
    let p = draw(&v);
    assert_eq!((px(&p, 29, 5), px(&p, 30, 5), px(&p, 39, 5), px(&p, 40, 5)), (RED, GREEN, GREEN, RED));
    assert_eq!((px(&p, 49, 6), px(&p, 50, 6), px(&p, 51, 6)), (RED, GREEN, RED));
    assert_eq!(px(&p, 100, 7), RED, "outside the vertical range");
}

/// A 16-bit sprite dot.
fn sprite_at(fb: &mut [u8], x: usize, y: usize, d: u16) {
    fb[(y * 512 + x) * 2..(y * 512 + x) * 2 + 2].copy_from_slice(&d.to_be_bytes());
}

#[test]
fn sprite_window() {
    let mut v = vdp();
    two_screens(&mut v);
    let mut fb = no_sprite();
    // type 2 with SPWINEN: bit 15 is the window bit; nothing else set marks the window only
    v.write(reg::SPCTL, 0x0012);
    v.write(reg::PRISA, 0x0500);
    cram16(&mut v, 5, c15(31, 31, 0));
    sprite_at(&mut fb, 3, 3, 0x8000);
    sprite_at(&mut fb, 5, 3, 0x8000 | 0x4000 | 5);
    v.write(reg::WCTLA, 0x0020);
    let p = render(&v, &layer(&fb));
    assert_eq!((px(&p, 3, 3), px(&p, 4, 3), px(&p, 5, 3)), (GREEN, RED, wide(31, 31, 0)));
    // the sprite's own transparency window (WCTLC high byte)
    v.write(reg::WCTLC, 0x2000);
    assert_eq!(px(&render(&v, &layer(&fb)), 5, 3), GREEN);
    // outside the sprite window
    v.write(reg::WCTLC, 0x0000);
    v.write(reg::WCTLA, 0x0030);
    let p = render(&v, &layer(&fb));
    assert_eq!((px(&p, 3, 3), px(&p, 4, 3)), (RED, GREEN));
}

#[test]
fn color_calculation_ratio_add_and_ratio_source() {
    let mut v = vdp();
    two_screens(&mut v);
    // NBG0 over NBG1 at NBG0's ratio 15: half each
    v.write(reg::CCCTL, 0x0001);
    v.write(reg::CCRNA, 0x000F);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
    // ratio 0: top 31/32, second 1/32
    v.write(reg::CCRNA, 0x1F00);
    assert_eq!(px(&draw(&v), 0, 0), [240, 7, 0]);
    // CCRTMD: the second image's ratio (NBG1's 31: top 0/32)
    v.write(reg::CCCTL, 0x0201);
    assert_eq!(px(&draw(&v), 0, 0), GREEN);
    // add mode, clamped
    v.write(reg::CCCTL, 0x0101);
    cram16(&mut v, 2, c15(20, 31, 0));
    assert_eq!(px(&draw(&v), 0, 0), [255, 248, 0]);
    // only the top image's enable counts
    v.write(reg::CCCTL, 0x0102);
    assert_eq!(px(&draw(&v), 0, 0), RED);
    // over the back screen when NBG1 is off
    v.write(reg::CCCTL, 0x0101);
    v.write(reg::BGON, 0x0001);
    assert_eq!(px(&draw(&v), 0, 0), [248, 0, 248]);
}

#[test]
fn color_calculation_window() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::CCCTL, 0x0001);
    v.write(reg::CCRNA, 0x000F);
    rect(&mut v, 0, 10, 0, 19, 0);
    // WCTLD's high byte: no calculation in the active area
    v.write(reg::WCTLD, 0x0200);
    let p = draw(&v);
    assert_eq!((px(&p, 9, 0), px(&p, 10, 0)), ([124, 124, 0], RED));
}

#[test]
fn special_color_calculation_modes() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::CCCTL, 0x0001);
    v.write(reg::CCRNA, 0x000F);
    // mode 1 on a bitmap: BMPNA's BMCC bit
    v.write(reg::SFCCMD, 0x0001);
    assert_eq!(px(&draw(&v), 0, 0), RED);
    v.write(reg::BMPNA, 0x0010);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
    // mode 3: the color RAM color's MSB
    v.write(reg::SFCCMD, 0x0003);
    assert_eq!(px(&draw(&v), 0, 0), RED);
    cram16(&mut v, 1, 0x8000 | c15(31, 0, 0));
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
    // mode 2: the CC bit and the special function code for the dot's code (code 1: bit 0)
    v.write(reg::SFCCMD, 0x0002);
    v.write(reg::SFCODE, 0x0001);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
    v.write(reg::SFCODE, 0x0002);
    assert_eq!(px(&draw(&v), 0, 0), RED);
}

#[test]
fn sprite_color_calculation_conditions_and_ratios() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::BGON, 0x0002);
    let mut fb = no_sprite();
    // type 0: priority bits 15-14 (1: register 1 = 5), ratio bits 13-11 (1: register 1)
    sprite_at(&mut fb, 1, 1, 0x4000 | 0x0800 | 1);
    v.write(reg::PRISA, 0x0500);
    v.write(reg::CCRSA, 0x0F00);
    v.write(reg::CCCTL, 0x0040);
    let at = |v: &Vdp2| px(&render(v, &layer(&fb)), 1, 1);
    let half = [124, 124, 0];
    v.write(reg::SPCTL, 0x0400);
    assert_eq!(at(&v), RED, "5 <= 4 fails");
    v.write(reg::SPCTL, 0x0500);
    assert_eq!(at(&v), half, "5 <= 5");
    v.write(reg::SPCTL, 0x1500);
    assert_eq!(at(&v), half, "5 == 5");
    v.write(reg::SPCTL, 0x1400);
    assert_eq!(at(&v), RED, "5 == 4 fails");
    v.write(reg::SPCTL, 0x2400);
    assert_eq!(at(&v), half, "5 >= 4");
    v.write(reg::SPCTL, 0x3000);
    assert_eq!(at(&v), RED, "color MSB 0");
    cram16(&mut v, 1, 0x8000 | c15(31, 0, 0));
    assert_eq!(at(&v), half, "color MSB 1");
    // ratio bits 0: ratio register 0
    sprite_at(&mut fb, 1, 1, 0x4000 | 1);
    assert_eq!(px(&render(&v, &layer(&fb)), 1, 1), [240, 7, 0]);
    // an RGB dot with SPCCCS 3 always calculates, at ratio register 0
    v.write(reg::SPCTL, 0x3020);
    v.write(reg::PRISA, 0x0005);
    sprite_at(&mut fb, 1, 1, 0x8000 | c15(31, 0, 0));
    assert_eq!(px(&render(&v, &layer(&fb)), 1, 1), [240, 7, 0]);
}

#[test]
fn line_color_screen_insert() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::CCCTL, 0x0001);
    v.write(reg::CCRNA, 0x000F);
    // one line color for the screen: color RAM 3, the table at 61000h (LCTA = 30800h)
    v.write(reg::LCTAU, 0x0003);
    v.write(reg::LCTAL, 0x0800);
    vram16(&mut v, 0x61000, 3);
    cram16(&mut v, 3, c15(31, 31, 31));
    v.write(reg::LNCLEN, 0x0001);
    assert_eq!(px(&draw(&v), 0, 0), [248, 124, 124]);
    // per line
    v.write(reg::LCTAU, 0x8003);
    vram16(&mut v, 0x61000 + 2 * 7, 4);
    cram16(&mut v, 4, c15(0, 0, 31));
    assert_eq!(px(&draw(&v), 0, 7), [124, 0, 124]);
    // only when the top image's bit is set
    v.write(reg::LNCLEN, 0x0002);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
}

#[test]
fn extended_color_calculation() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::CCRNA, 0x000F);
    // NBG0 over (NBG1 + back) / 2, NBG1's enable set
    v.write(reg::CCCTL, 0x0403);
    assert_eq!(px(&draw(&v), 0, 0), [124, 62, 62]);
    // NBG1's enable off: NBG1 alone
    v.write(reg::CCCTL, 0x0401);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
    // not in hi-res
    v.write(reg::CCCTL, 0x0403);
    v.write(reg::TVMD, 0x8002);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
}

#[test]
fn color_ram_mode_limits_outside_normal_mode() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::TVMD, 0x8002);
    v.write(reg::CCCTL, 0x0001);
    v.write(reg::CCRNA, 0x000F);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0], "mode 0");
    // mode 1 with a palette-format second image: no calculation (Table 12.1)
    v.write(reg::RAMCTL, 0x1000);
    assert_eq!(px(&draw(&v), 0, 0), RED);
    // the same in normal mode
    v.write(reg::TVMD, 0x8000);
    assert_eq!(px(&draw(&v), 0, 0), [124, 124, 0]);
}

#[test]
fn gradation_shades_the_second_image() {
    let mut v = vdp();
    two_screens(&mut v);
    // NBG0's dot 10 on every line is color 4 (half red)
    cram16(&mut v, 4, c15(16, 0, 0));
    for y in 0..256 {
        v.vram[y * 512 + 10] = 4;
    }
    // gradation on NBG0 (BOKN 2), NBG0's ratio 31: the second image (NBG0 shaded) alone
    v.write(reg::CCCTL, 0xA001);
    v.write(reg::CCRNA, 0x001F);
    let p = draw(&v);
    let red = |x| px(&p, x, 0)[0];
    assert_eq!((red(9), red(10), red(11), red(12), red(13)), (248, 188, 218, 218, 248));
    // color RAM mode 1: no gradation, plain calculation with NBG1
    v.write(reg::RAMCTL, 0x1000);
    assert_eq!(px(&draw(&v), 10, 0), GREEN);
}

#[test]
fn normal_shadow() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::BGON, 0x0002);
    let mut fb = no_sprite();
    // type 0: dot color 7FEh is a shadow; priority register 1 = 5
    sprite_at(&mut fb, 1, 1, 0x4000 | 0x7FE);
    v.write(reg::PRISA, 0x0500);
    let at = |v: &Vdp2, fb: &[u8]| px(&render(v, &layer(fb)), 1, 1);
    assert_eq!(at(&v, &fb), GREEN, "NBG1's SDEN off");
    v.write(reg::SDCTL, 0x0002);
    assert_eq!(at(&v, &fb), [0, 124, 0]);
    // the back screen's bit
    v.write(reg::BGON, 0x0000);
    assert_eq!(at(&v, &fb), BLUE);
    v.write(reg::SDCTL, 0x0020);
    assert_eq!(at(&v, &fb), [0, 0, 124]);
    // a screen above the shadow: no shadow
    v.write(reg::BGON, 0x0002);
    v.write(reg::SDCTL, 0x0002);
    v.write(reg::PRINA, 0x0600);
    assert_eq!(at(&v, &fb), GREEN);
}

#[test]
fn msb_shadow() {
    let mut v = vdp();
    two_screens(&mut v);
    v.write(reg::BGON, 0x0002);
    let mut fb = no_sprite();
    // type 2: priority bit 14, bit 15 the MSB shadow bit
    v.write(reg::SPCTL, 0x0002);
    v.write(reg::PRISA, 0x0706);
    v.write(reg::SDCTL, 0x0002);
    // a sprite shadow: the sprite halved
    sprite_at(&mut fb, 1, 1, 0x8000 | 0x4000 | 1);
    // a transparent shadow (MSB alone): transparent without TPSDSL, a shadow with it
    sprite_at(&mut fb, 2, 1, 0x8000);
    let p = render(&v, &layer(&fb));
    assert_eq!((px(&p, 1, 1), px(&p, 2, 1)), ([124, 0, 0], GREEN));
    v.write(reg::SDCTL, 0x0102);
    assert_eq!(px(&render(&v, &layer(&fb)), 2, 1), [0, 124, 0]);
}

// ---- rotation scroll screens (Chapter 6) and line / vertical cell scroll (§5.3) ----

/// A 15-bit RGB dot that names its bitmap position: R = x mod 32, G = y mod 32, B = x / 32 mod
/// 16 with y / 32's LSB on top.
fn enc(x: u32, y: u32) -> u16 {
    let (x, y) = (x as u16, y as u16);
    0x8000 | ((x >> 5 & 15) | (y >> 5 & 1) << 4) << 10 | (y & 31) << 5 | (x & 31)
}

/// The color `enc(x, y)` shows as, the bitmap's 512x256 repeat applied.
fn at(x: i64, y: i64) -> [u8; 3] {
    rgb15(enc(x.rem_euclid(512) as u32, y.rem_euclid(256) as u32))
}

/// A 512x256 RGB bitmap of `enc` dots at 20000h (map offset 1).
fn coordinate_bitmap(v: &mut Vdp2) {
    for y in 0..256 {
        for x in 0..512 {
            vram16(v, 0x2_0000 + ((y * 512 + x) * 2) as usize, enc(x, y));
        }
    }
}

/// A rotation parameter set as the table holds it (Figs 6.2-6.3), values in dots.
#[derive(Clone, Copy)]
struct Rp {
    xst: f64,
    yst: f64,
    zst: f64,
    dxst: f64,
    dyst: f64,
    dx: f64,
    dy: f64,
    /// A-F.
    m: [f64; 6],
    p: [i16; 3],
    c: [i16; 3],
    mx: f64,
    my: f64,
    kx: f64,
    ky: f64,
    kast: f64,
    dkast: f64,
    dkax: f64,
}

/// The identity: X = H, Y = V.
const IDENTITY: Rp = Rp {
    xst: 0.0,
    yst: 0.0,
    zst: 0.0,
    dxst: 0.0,
    dyst: 1.0,
    dx: 1.0,
    dy: 0.0,
    m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
    p: [0; 3],
    c: [0; 3],
    mx: 0.0,
    my: 0.0,
    kx: 1.0,
    ky: 1.0,
    kast: 0.0,
    dkast: 0.0,
    dkax: 0.0,
};

/// 16 fractional bits.
fn fx(f: f64) -> u32 {
    (f * 65536.0).round() as i64 as u32
}

fn put_param(v: &mut Vdp2, lead: usize, r: Rp) {
    let words = [r.xst, r.yst, r.zst, r.dxst, r.dyst, r.dx, r.dy, r.m[0], r.m[1], r.m[2], r.m[3], r.m[4], r.m[5]];
    for (i, w) in words.into_iter().enumerate() {
        vram32(v, lead + 4 * i, fx(w));
    }
    for (i, w) in r.p.into_iter().chain([0]).chain(r.c).chain([0]).enumerate() {
        vram16(v, lead + 0x34 + 2 * i, w as u16);
    }
    for (i, w) in [r.mx, r.my, r.kx, r.ky, r.kast, r.dkast, r.dkax].into_iter().enumerate() {
        vram32(v, lead + 0x44 + 4 * i, fx(w));
    }
}

/// Rotation parameter A's table at 70000h, B's at 70080h (RPTA = 38000h).
const PARAM_A: usize = 0x70000;
const PARAM_B: usize = 0x70080;

/// RBG0 alone: the coordinate bitmap through rotation parameter A (or B), both the
/// identity, priority 3, the back screen blue.
fn rbg0_bitmap(v: &mut Vdp2) {
    back(v, c15(0, 0, 31));
    v.write(reg::BGON, 0x0010);
    // R0CHCN 3 (32,768 colors), R0BMEN, 512x256
    v.write(reg::CHCTLB, 0x3200);
    v.write(reg::PRIR, 3);
    v.write(reg::MPOFR, 0x0011);
    v.write(reg::RPTAU, 0x0003);
    v.write(reg::RPTAL, 0x8000);
    coordinate_bitmap(v);
    put_param(v, PARAM_A, IDENTITY);
    put_param(v, PARAM_B, IDENTITY);
}

#[test]
fn rotation_identity_and_the_table_lead() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    let p = draw(&v);
    assert_eq!((px(&p, 0, 0), px(&p, 10, 5), px(&p, 319, 223)), (at(0, 0), at(10, 5), at(319, 223)));
    // the manual's example (p.159): RPTA 170h (or 130h, RPTA6 ignored) puts A at 260h, B at 2E0h
    put_param(&mut v, 0x260, Rp { mx: 7.0, ..IDENTITY });
    put_param(&mut v, 0x2E0, Rp { mx: 9.0, ..IDENTITY });
    for rpta in [0x170, 0x130] {
        v.write(reg::RPTAU, 0);
        v.write(reg::RPTAL, rpta);
        v.write(reg::RPMD, 0);
        assert_eq!(px(&draw(&v), 10, 5), at(17, 5));
        v.write(reg::RPMD, 1);
        assert_eq!(px(&draw(&v), 10, 5), at(19, 5));
    }
}

#[test]
fn rotation_coordinates_follow_section_6_1() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    // scaling and shift: Xsp = A(Xst - Px) = 0.5 * 10 = 5, Ysp = E(Yst + V) = 2(20 + V),
    // Xp = Mx = 3, Yp = My = 4, dX = A = 0.5, dY = 0: X = 8 + H/2, Y = 44 + 2V (p.147)
    let r = Rp { xst: 10.0, yst: 20.0, m: [0.5, 0.0, 0.0, 0.0, 2.0, 0.0], mx: 3.0, my: 4.0, ..IDENTITY };
    put_param(&mut v, PARAM_A, r);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 5), px(&p, 11, 5), px(&p, 12, 5)), (at(13, 54), at(13, 54), at(14, 54)));
    assert_eq!(px(&p, 0, 100), at(8, 244));
    // a quarter turn about the center (100, 50) with the viewpoint there: Xp = Cx, Yp = Cy,
    // Xsp = B(V - Py) = 50 - V, Ysp = D(-Px) = -100, dX = A = 0, dY = D = 1:
    // X = 150 - V, Y = H - 50
    let r = Rp { m: [0.0, -1.0, 0.0, 1.0, 0.0, 0.0], p: [100, 50, 0], c: [100, 50, 0], ..IDENTITY };
    put_param(&mut v, PARAM_A, r);
    let p = draw(&v);
    assert_eq!((px(&p, 60, 10), px(&p, 61, 12)), (at(140, 10), at(138, 11)));
    // outside the area: screen-over 0 repeats it
    assert_eq!(px(&p, 20, 10), at(140, -30));
    // kx and ky from the table scale about the viewpoint: X = kx(Xsp + dX H) + Xp
    put_param(&mut v, PARAM_A, Rp { kx: 2.0, ky: 0.5, mx: 1.0, ..IDENTITY });
    assert_eq!(px(&draw(&v), 10, 9), at(21, 4));
    // the perspective term: Zst - Pz through C and F (Xsp += C(Zst - Pz))
    put_param(&mut v, PARAM_A, Rp { zst: 3.0, p: [0, 0, -5], m: [1.0, 0.0, 2.0, 0.0, 1.0, -1.0], ..IDENTITY });
    // Xsp = 0 + 2 * 8 = 16, Ysp = V - 8, Xp = 2 * -5 = -10, Yp = -1 * -5 = 5: X = H + 6, Y = V - 3
    assert_eq!(px(&draw(&v), 10, 9), at(16, 6));
}

#[test]
fn screen_over_processes() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    let r = Rp { m: [0.0, -1.0, 0.0, 1.0, 0.0, 0.0], p: [100, 50, 0], c: [100, 50, 0], ..IDENTITY };
    put_param(&mut v, PARAM_A, r);
    // 10b: transparent outside the area
    v.write(reg::PLSZ, 0x0800);
    let p = draw(&v);
    assert_eq!((px(&p, 20, 10), px(&p, 60, 10)), (BLUE, at(140, 10)));
    // 11b: the area is 512x512 whatever the bitmap; the 256-line bitmap shows twice (p.81)
    v.write(reg::PLSZ, 0x0C00);
    put_param(&mut v, PARAM_A, Rp { my: 300.0, ..IDENTITY });
    assert_eq!(px(&draw(&v), 5, 0), at(5, 44));
    put_param(&mut v, PARAM_A, Rp { my: 600.0, ..IDENTITY });
    assert_eq!(px(&draw(&v), 5, 0), BLUE);
    // parameter B's own bits (15-14)
    v.write(reg::RPMD, 1);
    v.write(reg::PLSZ, 0x8000);
    put_param(&mut v, PARAM_B, Rp { mx: -10.0, ..IDENTITY });
    let p = draw(&v);
    assert_eq!((px(&p, 5, 0), px(&p, 15, 0)), (BLUE, at(5, 0)));
}

/// RBG0 in cells: 16 colors, 1-word names (PNCR supplement 2: characters from 800h at
/// 10000h), every plane on page 0 at VRAM 0 holding character 800h (color 1, red); the
/// screen-over pattern name 0001h is character 801h: colors 2 (green) then 3 (blue) across.
fn rbg0_cells(v: &mut Vdp2) {
    back(v, c15(31, 31, 31));
    v.write(reg::BGON, 0x0010);
    v.write(reg::CHCTLB, 0x0000);
    v.write(reg::PNCN0 + 8, 0x8002);
    v.write(reg::PRIR, 3);
    v.write(reg::RPTAU, 0x0003);
    v.write(reg::RPTAL, 0x8000);
    v.vram[0x1_0000..0x1_0020].fill(0x11);
    for row in 0..8 {
        vram32(v, 0x1_0020 + 4 * row, 0x2222_3333);
    }
    v.write(reg::OVPNRA, 0x0001);
    cram16(v, 1, c15(31, 0, 0));
    cram16(v, 2, c15(0, 31, 0));
    cram16(v, 3, c15(0, 0, 31));
    put_param(v, PARAM_B, IDENTITY);
}

#[test]
fn rotation_cells_planes_and_the_screen_over_character() {
    let mut v = vdp();
    rbg0_cells(&mut v);
    // X = H - 8: left of the map the screen-over character repeats (01b)
    put_param(&mut v, PARAM_A, Rp { mx: -8.0, ..IDENTITY });
    v.write(reg::PLSZ, 0x0400);
    let p = draw(&v);
    assert_eq!((px(&p, 2, 0), px(&p, 4, 0), px(&p, 20, 0)), (GREEN, BLUE, RED));
    // planes A-P: plane F (second row, second column; 512-dot planes) on page 1 at 2000h,
    // holding character 801h
    v.write(reg::PLSZ, 0x0000);
    v.write(reg::MPABRA + 4, 0x0100);
    for i in 0..64 * 64 {
        vram16(&mut v, 0x2000 + 2 * i, 0x0001);
    }
    put_param(&mut v, PARAM_A, Rp { mx: 512.0, my: 512.0, ..IDENTITY });
    let p = draw(&v);
    assert_eq!((px(&p, 0, 0), px(&p, 4, 0)), (GREEN, BLUE));
    // and the map is 2048 wide: plane H (fourth column) is page 0 again
    put_param(&mut v, PARAM_A, Rp { mx: 1536.0, my: 512.0, ..IDENTITY });
    assert_eq!(px(&draw(&v), 0, 0), RED);
}

/// Coefficients for parameter A: per line (dKAst 1) at VRAM 0 (2 words) unless changed.
fn coefficient(v: &mut Vdp2, ktctl: u16, r: Rp) {
    v.write(reg::KTCTL, ktctl);
    put_param(v, PARAM_A, Rp { dkast: 1.0, ..r });
}

#[test]
fn coefficient_data_modes_and_sizes() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    for line in 0..224 {
        vram32(&mut v, 4 * line, fx(2.0) & 0xFF_FFFF);
    }
    // the MSB makes line 7 transparent
    vram32(&mut v, 4 * 7, 0x8000_0000 | fx(2.0));
    // mode 0: kx and ky
    coefficient(&mut v, 0x0001, IDENTITY);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 5), px(&p, 10, 7)), (at(20, 10), BLUE));
    // modes 1 and 2: kx or ky only
    coefficient(&mut v, 0x0005, IDENTITY);
    assert_eq!(px(&draw(&v), 10, 5), at(20, 5));
    coefficient(&mut v, 0x0009, IDENTITY);
    assert_eq!(px(&draw(&v), 10, 5), at(10, 10));
    // mode 3: Xp, with 8 fractional bits (20000h reads as 512)
    coefficient(&mut v, 0x000D, IDENTITY);
    assert_eq!(px(&draw(&v), 10, 5), at(10 + 512, 5));
    vram32(&mut v, 4 * 5, 100 << 8);
    assert_eq!(px(&draw(&v), 10, 5), at(110, 5));
    // 1 word (KDBS): sign, 4-bit integer, 10-bit fraction, at the offset * 20000h + 2n
    v.write(reg::KTAOF, 0x0003);
    for line in 0..224 {
        vram16(&mut v, 0x6_0000 + 2 * line, 2 << 10);
    }
    coefficient(&mut v, 0x0003, IDENTITY);
    assert_eq!(px(&draw(&v), 10, 5), at(20, 10));
    vram16(&mut v, 0x6_0000 + 2 * 5, 0x7C00);
    assert_eq!(px(&draw(&v), 10, 5), at(-10, -5));
    vram16(&mut v, 0x6_0000 + 2 * 5, 0x8000 | 2 << 10);
    assert_eq!(px(&draw(&v), 10, 5), BLUE);
    // the table start: KAst's integer part in entries (2 words: 4 bytes each)
    v.write(reg::KTAOF, 0);
    coefficient(&mut v, 0x0001, Rp { kast: 100.0, ..IDENTITY });
    vram32(&mut v, 4 * 105, fx(3.0));
    assert_eq!(px(&draw(&v), 10, 5), at(30, 15));
}

#[test]
fn coefficients_per_dot_and_from_color_ram() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    // per dot: dKAx 1, dKAst 0; transparent from dot 100
    for h in 0..320 {
        vram32(&mut v, 4 * h, if h < 100 { fx(1.0) } else { 0x8000_0000 | fx(1.0) });
    }
    v.write(reg::KTCTL, 0x0001);
    put_param(&mut v, PARAM_A, Rp { dkax: 1.0, ..IDENTITY });
    let p = draw(&v);
    assert_eq!((px(&p, 50, 5), px(&p, 150, 5)), (at(50, 5), BLUE));
    // half a step a dot: dot 199 still reads entry 99
    put_param(&mut v, PARAM_A, Rp { dkax: 0.5, ..IDENTITY });
    let p = draw(&v);
    assert_eq!((px(&p, 199, 5), px(&p, 200, 5)), (at(199, 5), BLUE));
    // color RAM (CRKTE, color RAM mode 1): 1-word coefficients from 800h
    v.write(reg::RAMCTL, 0x9000);
    v.write(reg::KTCTL, 0x0003);
    put_param(&mut v, PARAM_A, Rp { dkast: 1.0, ..IDENTITY });
    for line in 0..224 {
        cram16(&mut v, 0x400 + line, 2 << 10);
    }
    assert_eq!(px(&draw(&v), 10, 5), at(20, 10));
}

#[test]
fn parameter_modes_switch_a_and_b() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    put_param(&mut v, PARAM_B, Rp { mx: 100.0, ..IDENTITY });
    // mode 2: A's coefficient MSB (per dot, from dot 160) switches to B
    for h in 0..320 {
        vram32(&mut v, 4 * h, if h < 160 { fx(1.0) } else { 0x8000_0000 | fx(1.0) });
    }
    v.write(reg::RPMD, 2);
    v.write(reg::KTCTL, 0x0001);
    put_param(&mut v, PARAM_A, Rp { dkax: 1.0, ..IDENTITY });
    let p = draw(&v);
    assert_eq!((px(&p, 150, 5), px(&p, 170, 5)), (at(150, 5), at(270, 5)));
    // B's own coefficients (1000h on): their MSB is transparency, and they are read per line
    // while A's are read per dot (p.162)
    v.write(reg::KTCTL, 0x0101);
    put_param(&mut v, PARAM_B, Rp { mx: 100.0, kast: 0x1000 as f64, dkast: 1.0, dkax: 1.0, ..IDENTITY });
    for line in 0..224 {
        vram32(&mut v, 0x4000 + 4 * line, fx(1.0));
    }
    vram32(&mut v, 0x4000 + 4 * 5, 0x8000_0000 | fx(1.0));
    vram32(&mut v, 0x4000 + 4 * (6 + 170), 0x8000_0000 | fx(1.0));
    let p = draw(&v);
    assert_eq!((px(&p, 170, 5), px(&p, 170, 6), px(&p, 150, 5)), (BLUE, at(270, 6), at(150, 5)));
    // mode 3: B in the rotation parameter window's active area (window 0 inside, x < 100)
    v.write(reg::KTCTL, 0);
    v.write(reg::RPMD, 3);
    put_param(&mut v, PARAM_A, IDENTITY);
    put_param(&mut v, PARAM_B, Rp { mx: 200.0, ..IDENTITY });
    rect(&mut v, 0, 0, 0, 99, 223);
    v.write(reg::WCTLD, 0x0002);
    let p = draw(&v);
    assert_eq!((px(&p, 50, 5), px(&p, 150, 5)), (at(250, 5), at(150, 5)));
}

#[test]
fn coefficient_line_color_data() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    // one line color, color RAM 100h; the coefficients carry line color data 5
    v.write(reg::LCTAU, 0x0003);
    v.write(reg::LCTAL, 0xF000);
    vram16(&mut v, 0x7E000, 0x0100);
    cram16(&mut v, 0x100, c15(0, 31, 0));
    cram16(&mut v, 0x105, c15(0, 0, 31));
    for line in 0..224 {
        vram32(&mut v, 4 * line, 0x0500_0000 | fx(1.0));
    }
    // RBG0's line color insert and color calculation in add mode
    v.write(reg::LNCLEN, 0x0010);
    v.write(reg::CCCTL, 0x0110);
    // without KLCE the table's color
    coefficient(&mut v, 0x0001, IDENTITY);
    let top = at(10, 5);
    assert_eq!(px(&draw(&v), 10, 5), [top[0], 255, top[2]]);
    // with KLCE: the table's top 4 bits over the coefficient's 7 (Fig 6.6)
    coefficient(&mut v, 0x0011, IDENTITY);
    assert_eq!(px(&draw(&v), 10, 5), [top[0], top[1], 248]);
    // 1-word coefficients have no line color data
    v.write(reg::KTAOF, 0x0003);
    for line in 0..224 {
        vram16(&mut v, 0x6_0000 + 2 * line, 1 << 10);
    }
    coefficient(&mut v, 0x0013, IDENTITY);
    assert_eq!(px(&draw(&v), 10, 5), [top[0], 255, top[2]]);
}

#[test]
fn rbg0_priority_window_color_calculation_and_offset() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    // NBG0 as a 256-color bitmap of color 1 (red) at 0, priority 3: RBG0 wins ties (Table 11.1)
    v.write(reg::BGON, 0x0011);
    v.write(reg::CHCTLA, 0x0012);
    v.write(reg::PRINA, 0x0003);
    v.write(reg::SCXIN0 + 8, 1);
    v.write(reg::SCXIN0 + 12, 1);
    v.vram[..0x2_0000].fill(1);
    cram16(&mut v, 1, c15(31, 0, 0));
    assert_eq!(px(&draw(&v), 10, 5), at(10, 5));
    v.write(reg::PRIR, 2);
    assert_eq!(px(&draw(&v), 10, 5), RED);
    // RBG0's transparency window: WCTLC's low byte
    v.write(reg::PRIR, 4);
    rect(&mut v, 0, 0, 0, 19, 223);
    v.write(reg::WCTLC, 0x0002);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 5), px(&p, 30, 5)), (RED, at(30, 5)));
    v.write(reg::WCTLC, 0);
    // color calculation: CCCTL bit 4, CCRR's ratio (half and half over NBG0's red)
    v.write(reg::CCCTL, 0x0010);
    v.write(reg::CCRNA + 4, 15);
    let top = at(30, 5);
    assert_eq!(px(&draw(&v), 30, 5), [((top[0] as u16 + 248) / 2) as u8, top[1] / 2, top[2] / 2]);
    v.write(reg::CCCTL, 0);
    // color offset A on RBG0 (bit 4)
    v.write(reg::CLOFEN, 0x0010);
    v.write(reg::COAR, 0x0008);
    assert_eq!(px(&draw(&v), 30, 5), [top[0] + 8, top[1], top[2]]);
    // RBG0's own transparency code bit (12) and color count: a 0 dot shows with R0TPON
    v.write(reg::CLOFEN, 0);
    vram16(&mut v, 0x2_0000 + (5 * 512 + 30) * 2, 0x0000);
    assert_eq!(px(&draw(&v), 30, 5), RED);
    v.write(reg::BGON, 0x1011);
    assert_eq!(px(&draw(&v), 30, 5), [0, 0, 0]);
}

#[test]
fn rbg1_uses_parameter_b_and_nbg0s_registers() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    // RBG1: NBG0's 16-color 1x1 cells with 1-word names (supplement 2: character 800h at
    // 10000h, color 1 green); parameter B's map: offset 0, every plane page 0 at VRAM 0;
    // transparent outside, X = H - 100
    v.write(reg::BGON, 0x0032);
    v.write(reg::MPOFR, 0x0001);
    v.write(reg::CHCTLA, 0x3200);
    v.write(reg::PNCN0, 0x8002);
    v.write(reg::PRINA, 0x0703);
    v.write(reg::PRIR, 2);
    v.write(reg::PLSZ, 0x8000);
    v.vram[..0x2000].fill(0);
    v.vram[0x1_0000..0x1_0020].fill(0x11);
    cram16(&mut v, 1, c15(0, 31, 0));
    put_param(&mut v, PARAM_B, Rp { mx: -100.0, ..IDENTITY });
    // NBG1 (an RGB bitmap at priority 7) is not shown beside RBG1
    v.write(reg::MPOFN, 0x0010);
    v.write(reg::SCXIN1, 7);
    v.write(reg::SCXIN1 + 8, 1);
    v.write(reg::SCXIN1 + 12, 1);
    let p = draw(&v);
    assert_eq!((px(&p, 50, 5), px(&p, 150, 5)), (at(50, 5), GREEN));
    // equal priorities: RBG0 first
    v.write(reg::PRINA, 0x0702);
    assert_eq!(px(&draw(&v), 150, 5), at(150, 5));
    // without RBG1, NBG1 shows
    v.write(reg::BGON, 0x0012);
    assert_eq!(px(&draw(&v), 150, 5), at(157, 5));
}

/// NBG0 as the coordinate bitmap (map offset 1), increments 1; the line scroll table at
/// 60000h, the vertical cell scroll table at 61000h.
fn nbg0_coordinates(v: &mut Vdp2) {
    back(v, c15(0, 0, 31));
    v.write(reg::BGON, 0x0001);
    v.write(reg::CHCTLA, 0x0032);
    v.write(reg::MPOFN, 0x0001);
    v.write(reg::PRINA, 0x0003);
    v.write(reg::SCXIN0 + 8, 1);
    v.write(reg::SCXIN0 + 12, 1);
    v.write(reg::LSTA0U, 0x0003);
    v.write(reg::LSTA0U + 2, 0x0000);
    v.write(reg::VCSTAU, 0x0003);
    v.write(reg::VCSTAU + 2, 0x0800);
    coordinate_bitmap(v);
}

#[test]
fn line_scroll_horizontal_vertical_and_zoom() {
    let mut v = vdp();
    nbg0_coordinates(&mut v);
    // horizontal: the table's value plus the register (p.131), each line
    v.write(reg::SCXIN0, 5);
    for line in 0..224 {
        vram32(&mut v, 0x6_0000 + 4 * line, (2 * line as u32) << 16);
    }
    vram32(&mut v, 0x6_0000 + 4 * 8, 16 << 16 | 0x8000);
    v.write(reg::SCRCTL, 0x0002);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 7), px(&p, 10, 8), px(&p, 10, 9)), (at(29, 7), at(31, 8), at(33, 9)));
    // vertical, every 2 lines: the block's value, then the vertical increment (p.133)
    v.write(reg::SCXIN0, 0);
    for b in 0..112 {
        vram32(&mut v, 0x6_0000 + 4 * b, (100 + 10 * b as u32) << 16);
    }
    v.write(reg::SCRCTL, 0x0014);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 6), px(&p, 10, 7), px(&p, 10, 8)), (at(10, 130), at(10, 131), at(10, 140)));
    // every 4 lines with a vertical increment of 2
    v.write(reg::SCXIN0 + 12, 2);
    v.write(reg::SCRCTL, 0x0024);
    assert_eq!(px(&draw(&v), 10, 7), at(10, 110 + 6));
    v.write(reg::SCXIN0 + 12, 1);
    // line zoom: the horizontal increment from the table
    for line in 0..224 {
        vram32(&mut v, 0x6_0000 + 4 * line, 2 << 16);
    }
    v.write(reg::SCRCTL, 0x0008);
    assert_eq!(px(&draw(&v), 10, 3), at(20, 3));
    // all three, in table order: horizontal, vertical, increment (12 bytes a line)
    for line in 0..224u32 {
        let e = 0x6_0000 + 12 * line as usize;
        vram32(&mut v, e, line << 16);
        vram32(&mut v, e + 4, 50 << 16);
        vram32(&mut v, e + 8, 1 << 16 | 0x8000);
    }
    v.write(reg::SCRCTL, 0x000E);
    let p = draw(&v);
    assert_eq!((px(&p, 10, 4), px(&p, 11, 4)), (at(19, 50), at(20, 50)));
    // NBG1's bits are the high byte: NBG0 ignores them
    v.write(reg::SCRCTL, 0x0E00);
    assert_eq!(px(&draw(&v), 10, 4), at(10, 4));
}

#[test]
fn vertical_cell_scroll() {
    let mut v = vdp();
    nbg0_coordinates(&mut v);
    for c in 0..40u32 {
        vram32(&mut v, 0x6_1000 + 4 * c as usize, (3 * c) << 16);
    }
    v.write(reg::SCRCTL, 0x0001);
    let p = draw(&v);
    assert_eq!((px(&p, 7, 5), px(&p, 20, 5), px(&p, 319, 5)), (at(7, 5), at(20, 11), at(319, 5 + 3 * 39)));
    // with NBG1's on too the entries alternate: NBG0's every 8 bytes
    for c in 0..40u32 {
        vram32(&mut v, 0x6_1000 + 8 * c as usize, (3 * c) << 16);
        vram32(&mut v, 0x6_1000 + 8 * c as usize + 4, 99 << 16);
    }
    v.write(reg::SCRCTL, 0x0101);
    assert_eq!(px(&draw(&v), 20, 5), at(20, 11));
    // with the vertical line scroll: both add
    v.write(reg::SCRCTL, 0x0105);
    for line in 0..224 {
        vram32(&mut v, 0x6_0000 + 4 * line, 40 << 16);
    }
    assert_eq!(px(&draw(&v), 20, 5), at(20, 46));
}

#[test]
fn reduction_enables_hide_nbg2_and_nbg3() {
    let mut v = vdp();
    back(&mut v, c15(3, 3, 3));
    // NBG2 and NBG3 alone, all-zero names, transparency code off: color 0 (red)
    v.write(reg::BGON, 0x0C0C);
    v.write(reg::PRINB, 0x0707);
    v.write(reg::PNCN0 + 4, 0x8000);
    v.write(reg::PNCN0 + 6, 0x8000);
    cram16(&mut v, 0, c15(31, 0, 0));
    let shown = |v: &Vdp2| px(&draw(v), 1, 1) == wide(31, 0, 0);
    assert!(shown(&v));
    // NBG0 reducible to 1/2 in 16 colors: nothing hidden (Table 5.2)
    v.write(reg::ZMCTL, 0x0001);
    assert!(shown(&v));
    // NBG0 reducible to 1/4: NBG2 goes; NBG3 still shows
    v.write(reg::ZMCTL, 0x0002);
    v.write(reg::BGON, 0x0404);
    assert!(!shown(&v));
    v.write(reg::BGON, 0x0808);
    assert!(shown(&v));
    // NBG1 reducible to 1/2 in 256 colors: NBG3 goes
    v.write(reg::ZMCTL, 0x0100);
    v.write(reg::CHCTLA, 0x1000);
    assert!(!shown(&v));
    v.write(reg::CHCTLA, 0x0000);
    assert!(shown(&v));
    v.write(reg::ZMCTL, 0x0300);
    assert!(!shown(&v));
}

#[test]
fn quarter_reduction_maps_nbg2s_planes_below_nbg0s() {
    let mut v = vdp();
    back(&mut v, 0);
    nbg0_cells(&mut v);
    // page 0 (VRAM 0): character 200h, all color 1 (red); page 1 (2000h): character 201h,
    // all color 2 (green); NBG0's planes on page 0, NBG2's on page 1
    for i in 0..64 * 64 {
        vram16(&mut v, 2 * i, 0x0200);
        vram16(&mut v, 0x2000 + 2 * i, 0x0201);
    }
    v.vram[0x4000..0x4020].fill(0x11);
    v.vram[0x4020..0x4040].fill(0x22);
    cram16(&mut v, 1, c15(31, 0, 0));
    cram16(&mut v, 2, c15(0, 31, 0));
    v.write(reg::MPABN0 + 8, 0x0101);
    v.write(reg::MPABN0 + 10, 0x0101);
    // 1024 lines down: the 2x2-plane map has wrapped to plane A
    v.write(reg::SCXIN0 + 4, 1024);
    assert_eq!(px(&draw(&v), 0, 0), wide(31, 0, 0));
    // with quarter-reduction the map is 2 x 4 planes: lines 1024-2047 are NBG2's planes
    v.write(reg::ZMCTL, 0x0002);
    assert_eq!(px(&draw(&v), 0, 0), wide(0, 31, 0));
    v.write(reg::SCXIN0 + 4, 1023);
    assert_eq!(px(&draw(&v), 0, 0), wide(31, 0, 0));
    // and the reduction itself: a horizontal increment of 4 (3.8 bits) reads every fourth dot
    v.write(reg::SCXIN0 + 8, 4);
    assert_eq!(px(&draw(&v), 300, 0), wide(31, 0, 0));
}

/// NBG0 as a 512x256 RGB bitmap of `enc` dots at 20000h (map offset 1), increments 1.
fn nbg0_coordinate_bitmap(v: &mut Vdp2) {
    back(v, c15(0, 0, 31));
    v.write(reg::BGON, 0x0001);
    v.write(reg::CHCTLA, 0x0032);
    v.write(reg::MPOFN, 0x0001);
    v.write(reg::PRINA, 0x0003);
    v.write(reg::SCXIN0 + 8, 1);
    v.write(reg::SCXIN0 + 12, 1);
    coordinate_bitmap(v);
}

#[test]
fn mosaic_shows_each_areas_top_left_dot() {
    let mut v = vdp();
    nbg0_coordinate_bitmap(&mut v);
    assert_eq!(px(&draw(&v), 7, 5), at(7, 5));
    // 4 dots across, 3 lines down (MZSZH 3, MZSZV 2), NBG0's enable
    v.write(reg::MZCTL, 0x2301);
    let p = draw(&v);
    for (x, y) in [(0, 0), (3, 2), (7, 5), (9, 13), (319, 223)] {
        assert_eq!(px(&p, x, y), at((x - x % 4) as i64, (y - y % 3) as i64), "({x}, {y})");
    }
    // another screen's enable leaves NBG0 alone
    v.write(reg::MZCTL, 0x2302);
    assert_eq!(px(&draw(&v), 7, 5), at(7, 5));
    // the vertical size counts the area's top line's scroll: with a vertical line scroll the
    // whole area shows the top line's row
    v.write(reg::MZCTL, 0xF001);
    v.write(reg::SCXIN0 + 4, 10);
    let p = draw(&v);
    assert_eq!((px(&p, 0, 15), px(&p, 0, 31)), (at(0, 10), at(0, 26)));
}

#[test]
fn rbg0_mosaic_is_horizontal_only() {
    let mut v = vdp();
    rbg0_bitmap(&mut v);
    v.write(reg::MZCTL, 0x3410);
    let p = draw(&v);
    for (x, y) in [(0, 0), (4, 3), (12, 7), (318, 200)] {
        assert_eq!(px(&p, x, y), at((x - x % 5) as i64, y as i64), "({x}, {y})");
    }
}

#[test]
fn rotated_sprite_framebuffer_read() {
    let mut v = vdp();
    back(&mut v, 0);
    v.write(reg::RPTAU, 0x0003);
    v.write(reg::RPTAL, 0x8000);
    // parameter A: the line's left end (10 + V, 20), a dot moves (0, 1): the framebuffer read
    // at (10 + V, 20 + H) (p.159). RGB sprite dots with SPCLMD, priority register 0 at 1
    put_param(&mut v, PARAM_A, Rp { xst: 10.0, yst: 20.0, dxst: 1.0, dyst: 0.0, dx: 0.0, dy: 1.0, ..IDENTITY });
    v.write(reg::SPCTL, 0x0020);
    v.write(reg::PRISA, 0x0001);
    let mut fb = vec![0u8; 512 * 256 * 2];
    let mut put = |x: usize, y: usize, c: u16| fb[(y * 512 + x) * 2..(y * 512 + x) * 2 + 2].copy_from_slice(&(0x8000 | c).to_be_bytes());
    put(15, 30, c15(31, 0, 0));
    put(15, 255, c15(0, 31, 0));
    put(30, 15, c15(0, 0, 31));
    let rotated = |v: &Vdp2, fb: &[u8], r: bool| render(v, &SpriteLayer { fb, width: 512, eight_bit: false, rotated: r });
    let p = rotated(&v, &fb, true);
    assert_eq!(px(&p, 10, 5), wide(31, 0, 0));
    assert_eq!(px(&p, 235, 5), wide(0, 31, 0), "the framebuffer's last line");
    assert_eq!(px(&p, 236, 5), [0, 0, 0], "past it: transparent");
    // unrotated, the same framebuffer reads straight
    let p = rotated(&v, &fb, false);
    assert_eq!((px(&p, 30, 15), px(&p, 15, 30)), (wide(0, 0, 31), wide(31, 0, 0)));
    // the 9-bit fractions: a half-dot increment holds each position for two dots
    put_param(&mut v, PARAM_A, Rp { xst: 10.0, yst: 20.0, dxst: 1.0, dyst: 0.0, dx: 0.0, dy: 0.5, ..IDENTITY });
    let p = rotated(&v, &fb, true);
    assert_eq!((px(&p, 20, 5), px(&p, 21, 5), px(&p, 22, 5)), (wide(31, 0, 0), wide(31, 0, 0), [0, 0, 0]));
    // the line's left end keeps 10 integer bits and the sign: 2058 wraps to 10
    put_param(&mut v, PARAM_A, Rp { xst: 2058.0, yst: 20.0, dxst: 1.0, dyst: 0.0, dx: 0.0, dy: 1.0, ..IDENTITY });
    assert_eq!(px(&rotated(&v, &fb, true), 10, 5), wide(31, 0, 0));
}

#[test]
fn fb_rotation_fields() {
    let mut v = vdp();
    v.write(reg::RPTAU, 0x0003);
    v.write(reg::RPTAL, 0x8000);
    put_param(&mut v, PARAM_A, Rp { xst: 1.5, yst: -2.25, dxst: 0.5, dyst: 0.25, dx: 3.0, dy: -1.0, ..IDENTITY });
    let r = FbRotation::read(&v, 4);
    // 9 fractional bits; the increments wrap in 12 bits (+3 is the most a 2-bit integer holds)
    // x = 1.5 + 4 * 0.5 = 3.5, y = -2.25 + 4 * 0.25 = -1.25
    assert_eq!(r, FbRotation { x: 1792, y: -640, dx: 1536, dy: -512 });
    // (3.5 + 2 * 3, -1.25 - 2) floored
    assert_eq!(r.at(2), (9, -4));
}

#[test]
fn double_density_interlace_counts_picture_and_field_lines() {
    let mut v = vdp();
    nbg0_coordinate_bitmap(&mut v);
    // double-density interlace, 320 x 224 a field: a 448-line picture (p.17), the 256-line
    // bitmap repeated down it (p.143)
    v.write(reg::TVMD, 0x80C0);
    let p = draw(&v);
    assert_eq!((p.width, p.height), (320, 448));
    for (x, y) in [(0, 0), (7, 1), (9, 255), (9, 256), (319, 447)] {
        assert_eq!(px(&p, x, y), at(x as i64, y as i64), "({x}, {y})");
    }
    // a screen in mosaic shows as in single-density interlace (p.117): its lines are the
    // field's, the same picture in both fields
    v.write(reg::MZCTL, 0x2301);
    let p = draw(&v);
    for (x, y) in [(0, 0), (5, 1), (7, 11), (9, 13), (319, 447)] {
        let f = y / 2;
        assert_eq!(px(&p, x, y), at((x - x % 4) as i64, (f - f % 3) as i64), "mosaic ({x}, {y})");
    }
    v.write(reg::MZCTL, 0);
    // W0's vertical coordinates are field lines in bits 8-1 (Table 8.2): field lines 10-20 are
    // picture lines 20-41; NBG0 transparent inside
    v.write(reg::WPSX0, 0);
    v.write(reg::WPSX0 + 2, 10 << 1 | 1);
    v.write(reg::WPSX0 + 4, 319 * 2);
    v.write(reg::WPSX0 + 6, 20 << 1);
    v.write(reg::WCTLA, 0x0002);
    let p = draw(&v);
    for y in [19, 20, 41, 42] {
        let inside = (20..=41).contains(&y);
        assert_eq!(px(&p, 50, y), if inside { wide(0, 0, 31) } else { at(50, y as i64) }, "window line {y}");
    }
}
