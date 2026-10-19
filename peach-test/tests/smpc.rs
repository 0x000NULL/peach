//! INTBACK's peripheral phase through our own program (tests/roms/smpctest): the pad held here
//! must come back in the SMPC's port 1 block (ST-169 p72, Table 3.18: buttons 0 when pressed).

use peach_core::smpc::pad;

#[test]
fn intback_reports_the_pad_held() {
    let disc = peach_test::own_roms().join("smpctest.cue");
    let mut s = peach_test::open(&disc).unwrap();
    s.bus.smpc.pads[0] = Some(pad::START | pad::A | pad::RIGHT | pad::L);
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    // port 1: connected directly, the standard pad's ID 02h, Right/Start/A then L pressed;
    // port 2 empty; SR: 1, PDL, no more data, 15-byte modes
    assert!(tty.text.contains("pad 000000F1 00000002 00000073 000000F7 000000F0 "), "{}", tty.text);
    assert!(tty.text.contains(" sr 000000C0"), "{}", tty.text);
}

/// The same with port 1 as an analog device (ST-169 Table 3.11): ID 15h, the buttons, then X,
/// Y, Z.
#[test]
fn intback_reports_an_analog_device() {
    let disc = peach_test::own_roms().join("smpctest.cue");
    let mut s = peach_test::open(&disc).unwrap();
    s.bus.smpc.pads[0] = Some(pad::B);
    s.bus.smpc.analog[0] = Some([0x80, 0x10, 0xFF]);
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    assert!(
        tty.text.contains("pad 000000F1 00000015 000000FE 000000FF 00000080 00000010 000000FF 000000F0 sr 000000C0"),
        "{}",
        tty.text
    );
}
