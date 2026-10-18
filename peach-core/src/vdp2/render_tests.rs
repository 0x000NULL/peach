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
    render(v, &SpriteLayer { fb: &fb, width: 512, eight_bit: false })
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
    SpriteLayer { fb, width: 512, eight_bit: false }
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
    let p = render(&v, &SpriteLayer { fb: &fb, width: 1024, eight_bit: true });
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
