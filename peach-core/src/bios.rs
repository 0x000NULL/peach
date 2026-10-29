//! Peach's own BIOS: no Sega boot ROM is ever used. The ROM window holds Peach's vectors and
//! trampolines (`F0nn` traps into Rust), and the boot is done in Rust from the documented end
//! state (`docs/HLE-BIOS.md`). Sources: the Boot ROM User's Manual ST-079B (flow and checks), the
//! Disc Format Standards ST-040 (IP.BIN), the Dual CPU Guide ST-202 (the slave's start); notes
//! `saturn-system.md` §5-6. What no permitted document gives (the service table's addresses) is
//! learned by observing titles and recorded in CLEAN-ROOM.

use crate::bus::{BIOS_SIZE, Bus};

/// Trap numbers (the `nn` of `F0nn`).
pub mod trap {
    /// The power-on vector's target: the master's or the slave's boot.
    pub const BOOT: u8 = 0x01;
    /// The default target of every exception vector: logged, the CPU parks.
    pub const UNHANDLED: u8 = 0x02;
    /// A BIOS service, called through a slot of the service page; which one is in the PC.
    pub const SERVICE: u8 = 0x03;
    /// An interrupt whose handler was set with SYS_SETSINT: Peach's dispatcher calls it.
    pub const DISPATCH: u8 = 0x04;
    /// The handler returned: the dispatcher restores the registers and returns from the
    /// interrupt.
    pub const DISPATCH_RETURN: u8 = 0x05;
    /// A call through a pointer in the BIOS ROM itself (a ROM entry); which one is in the PC.
    pub const ROM_ENTRY: u8 = 0x06;
    /// An entry of the backup library's function table (`bup`); which one is in the PC.
    pub const BUP: u8 = 0x07;
    /// The default target of an interrupt vector (40h on): logged once, then RTE.
    pub const IGNORED: u8 = 0x08;
    /// The callable stub of an interrupt with no function ([`super::INTERRUPT_STUB_ROM`]):
    /// logged once, then a return to PR.
    pub const INTERRUPT_STUB: u8 = 0x09;
}

/// ROM addresses of Peach's code.
pub const BOOT_ENTRY: u32 = 0x0000_0400;
/// The unhandled trap for an entry that names no CPU vector (a service-page slot past the
/// table, e.g. 94h): logged and halted, with no vector number.
pub const UNHANDLED_ENTRY: u32 = 0x0000_0500;
/// `UNHANDLED` traps, one per CPU vector below [`FIRST_INTERRUPT_VECTOR`]
/// (`UNHANDLED_ROM + 2 * v`), so the log names the exception (SH7604 §4's vector numbers: 4 an
/// illegal instruction, 6 a slot-illegal one, 9 a CPU address error, 0Ah a DMA address error,
/// 20h-3Fh TRAPA).
pub const UNHANDLED_ROM: u32 = 0x0000_3B00;
/// The first interrupt vector: below it are the CPU's exceptions and TRAPA's vectors, which park
/// on the unhandled trap; from it on, interrupts nobody set a handler for are ignored. A choice
/// (the allowed documents are silent), determined by runtime trace,
/// 2026-10-20: a title unmasks SCU sources through 06000344h (AND FFFF8080h) with no handler set for
/// H-blank-in, and is interrupted at level 13 on the next instruction.
pub const FIRST_INTERRUPT_VECTOR: u32 = 0x40;
/// `IGNORED` traps, one per interrupt vector (`IGNORED_ROM + 2 * (v - 40h)`).
pub const IGNORED_ROM: u32 = 0x0000_3A00;
/// `INTERRUPT_STUB` traps, one per interrupt vector (`INTERRUPT_STUB_ROM + 2 * (v - 40h)`):
/// what [`service::SINT_REFERENCE`] answers for an interrupt that has no function, so the answer
/// is callable as a function. An observed contract (the ruling 2026-10-28; no
/// allowed document gives the BIOS's own answer): observed at run time from a
/// title that reads 06000304h(4Bh), sets the answer back with SYS_SETSINT and is then called
/// through the dispatcher; ten discs in the census re-install that answer the same way.
pub const INTERRUPT_STUB_ROM: u32 = 0x0000_3C00;
/// The service trampolines: slot `n` of the service page points at `SERVICE_ROM + 2n`.
pub const SERVICE_ROM: u32 = 0x0000_1000;
/// The dispatcher's entries, one per interrupt number SYS_SETSINT takes (the master's 0-7Fh,
/// the slave's 100h-17Fh as 80h-FFh here): a vector set with SYS_SETSINT points at
/// `DISPATCH_ROM + 2 * index`.
pub const DISPATCH_ROM: u32 = 0x0000_2000;
pub const DISPATCH_RETURN_ENTRY: u32 = 0x0000_2400;
/// Where a slave with no entry waits: `SLEEP; BRA .-2; NOP` with interrupts open, so a later
/// SYS_SETSINT(164h) and the master's MINIT reach it through the dispatcher. A model: what the
/// boot ROM does when the master starts the slave before setting its entry is not documented
/// (HLE-BIOS.md); observed need: titles start the slave with none.
pub const SLAVE_IDLE: u32 = 0x0000_2500;
/// The ROM entries: pointers in the ROM that a disc's IP code calls through (observed), each
/// pointing at its own `F006` trap at `ROM_ENTRY_TRAPS + 2 * n`.
pub const ROM_ENTRY_TRAPS: u32 = 0x0000_3000;
/// The ROM's pointer page: every long in 580h-7FCh points at its own trap, so a call through
/// any of them is logged and returns 0 (the security code's licence-screen routines; no
/// permitted document describes them). Observed at run time: a title's
/// IP code calls through 000005E4h (R4 = 25E06000h, R5 = 1000h), then 000005E8h (two
/// addresses in the IP).
pub const ROM_ENTRY_FIRST: u32 = 0x0000_0580;
pub const ROM_ENTRY_END: u32 = 0x0000_0800;
/// SYS_SETSINT's handlers are plain functions (they return to PR; observed at run time
/// from the trace: the PC after each handler is the PR it was called with, CLEAN-ROOM),
/// so the vector reaches them through Peach's
/// dispatcher, which saves what a called function may change (R0-R7, PR, MACH, MACL), calls,
/// restores, and returns from the interrupt.
pub const DISPATCH_SAVED: usize = 11;

/// The dispatcher index of SYS_SETSINT's interrupt number.
pub fn dispatch_index(number: u32) -> usize {
    ((number >> 8 & 1) * 0x80 + (number & 0x7F)) as usize
}

/// The service page: titles call BIOS services through the addresses held in work RAM between
/// the master's vector table (128 vectors) and the slave's (observed: a title's IP reads
/// 06000260h and calls through 06000300h). Every slot holds a trampoline, so a service Peach does
/// not know yet is logged with its arguments instead of jumping to 0.
pub const SERVICE_PAGE: u32 = 0x0600_0200;
pub const SERVICE_SLOTS: u32 = 128;

/// The service slots known so far, each observed from a title at run time (CLEAN-ROOM "Observed
/// from titles"; HLE-BIOS.md "BIOS services").
pub mod service {
    /// SYS_SETSINT(number, function): sets the handler of an interrupt (ST-202 §4.3 names it and
    /// its arguments: 100h selects the slave; 0 restores the default). Observed at run
    /// time: a title's IP calls through 06000300h with R4 = 40h, R5 = an address in the IP.
    pub const SYS_SETSINT: u32 = 0x0600_0300;
    /// Sets the SCU interrupt mask: IMS = R4. Observed at run time: a first-read
    /// program calls through 06000340h with R4 = BFFFh (IMS's every-source-masked value), R5 = 0.
    pub const SCU_MASK_SET: u32 = 0x0600_0340;
    /// Changes the SCU interrupt mask (ST-079B p8 lists the service, not its form): taken as
    /// IMS = (IMS & R4) | R5. Observed at run time: called through 06000344h with
    /// R4 = FFFFFFFEh, R5 = 0, right after setting vector 40h's handler (unmasking V-blank-in).
    /// One call can't tell this from "set IMS to R4", though the separate set service beside it
    /// (06000340h) favours AND/OR; the next title that passes R5 != 0 settles it (HLE-BIOS.md).
    pub const SCU_MASK_CHANGE: u32 = 0x0600_0344;
    /// Sets the handler of one of the CPU's own vectors (R4 = vector number, 100h = the slave;
    /// R5 = the handler), the SH-2 side of SYS_SETSINT. Observed at run time
    /// (titles): one function for vectors 4, 6, 9, 0Ah and 0Ch (SH7604 §4: the
    /// illegal-instruction, slot-illegal and address-error vectors, a crash handler); other
    /// titles: 20h, 30h and 94h (TRAPA vectors). Written straight into
    /// the vector table: whether such a handler returns to PR as a function (and so needs the
    /// dispatcher) is not observed yet. R5 = 0 restores the vector's default; for an SCU vector
    /// (40h-7Fh) whose interrupt has a SYS_SETSINT function, that is the BIOS's dispatcher, so the
    /// function still runs. Observed (2026-10-28; an observed hypothesis, the
    /// ruling): two titles call SYS_SETSINT(4Bh, f) and then this with
    /// (4Bh, 0), and wait on a flag that f clears; with the trap written there, f never ran.
    pub const CPU_VECTOR_SET: u32 = 0x0600_0310;
    /// Acquires semaphore R4 (one of ST-079B p8's "Simple semaphoring" services, by observation;
    /// no allowed document gives the slot or its form). Observed (2026-10-28, value variation at
    /// the service boundary, PROGRESS "06000330h"): three titles
    /// poll it until it answers non-zero, then call [`SEM_RELEASE`] with the same R4; with a
    /// table the three take exactly one call per release when a clear semaphore answers 1 (the
    /// "C1" reading, as ruled). Peach's model, a choice where nothing is
    /// observed: one bit per number (R4's low byte) shared by both CPUs, all clear at power-on;
    /// a clear bit is set and answers 1, a set one answers 0. Another title's slave waits on
    /// something other than this (COMPAT).
    pub const SEM_ACQUIRE: u32 = 0x0600_0330;
    /// Releases semaphore R4: clears its bit (see [`SEM_ACQUIRE`]); answers 0.
    pub const SEM_RELEASE: u32 = 0x0600_0334;
    /// References interrupt R4's routine (by observation one of ST-079B p8's "Setting up and
    /// referencing the interrupt processing routine"; no allowed document gives the slot or its
    /// form): answers the function [`SYS_SETSINT`] set for R4, or else the vector table's entry
    /// for it (VBR by R4's 100h bit, as SYS_SETSINT). Observed (2026-10-28, value variation at the
    /// service boundary, PROGRESS "06000304h"): a title calls it once (R4 = 41h) and later
    /// calls the answer: 0 makes it jump to 0, 1 faults at 3, the function it had set runs on into
    /// its intro. The neighbouring 06000314h (by the same reading, a CPU vector's handler) is not
    /// separated by any title yet and still answers 0 (HLE-BIOS.md).
    pub const SINT_REFERENCE: u32 = 0x0600_0304;
    /// By ST-079B p8's list, read as the "SCU interrupt routine priority change" (an observed
    /// hypothesis; no allowed document gives the slot or its form). It answers 0 and its result
    /// is unused (PROGRESS, 0600026Ch closed). Its return state, an observed hypothesis with the
    /// mechanism unknown (the ruling 2026-10-28, `_reports/peach-026c-return-model.md`):
    /// the caller's IMS as it was just before the caller's most recent [`SCU_MASK_SET`], and the
    /// caller's SR interrupt mask as it was at its most recent service call made below mask Fh,
    /// each only if Peach saw one. Two titles mask everything
    /// (IMS BFFFh) before calling it and resume only when both come back.
    pub const PRIORITY_CHANGE: u32 = 0x0600_026C;
}

/// Where the slave's boot finds its entry. Observed at run time,
/// not from disassembly: every time a title starts the slave it calls CPU_VECTOR_SET with R4 = 94h and
/// its slave code (0600A594h) between SSHOFF and SSHON, so the long lands at 06000000h + 94h x 4
/// (the master's vector table runs to 060003FFh; the service page is its upper half). Starting
/// the slave there runs that code; without it the slave idles and faults on the master's first
/// MINIT. The other exit titles start the slave with no entry here (HLE-BIOS.md).
pub const SLAVE_ENTRY_SLOT: u32 = 0x0600_0250;

/// The master's vector table after boot (inferred: the slave's is at 06000400h, ST-202 p8, and
/// the master's sits below it; CLEAN-ROOM "Choices on ambiguities").
pub const MASTER_VBR: u32 = 0x0600_0000;
/// The slave's VBR and stack after boot (ST-202 p8).
pub const SLAVE_VBR: u32 = 0x0600_0400;
pub const SLAVE_SP: u32 = 0x0600_1000;
/// The default stacks when the IP header's STACK-M / STACK-S are 0 (ST-040 p33): the tops of
/// 06001000h-06001FFFh and 06000D00h-06000FFFh.
pub const MASTER_SP_DEFAULT: u32 = 0x0600_2000;
pub const SLAVE_SP_DEFAULT: u32 = 0x0600_1000;
/// Where the IP is loaded (ST-040 p33, as read in the notes) and where execution enters it: the
/// code after the 256-byte system ID (the security code on a licensed disc, our own IP code on
/// ours).
pub const IP_ADDR: u32 = 0x0600_2000;
pub const IP_ENTRY: u32 = IP_ADDR + 0x100;
/// The FRT input-capture vector both CPUs' boots enable (ST-202 p8-10).
pub const FRT_IC_VECTOR: u32 = 0x64;
/// The FRT output-compare vector the boot leaves in VCRC's low half, on both CPUs. Observed from
/// titles (the ruling, 2026-10-28; runtime trace, their vector use): five titles (one on its
/// slave) install
/// their compare-match handler at 65h and enable it without writing VCRC.
pub const FRT_OC_VECTOR: u32 = 0x65;
/// The WDT interval-timer vector the boot leaves in VCRWDT's WITV, on both CPUs. Observed from
/// titles on the master (two titles install their handler at 68h and never
/// write VCRWDT); the slave's is a choice (unobserved, 2026-10-28). BCMV stays 0.
pub const WDT_IT_VECTOR: u32 = 0x68;

/// The on-chip vector registers as the boot leaves them on both CPUs (VCRD, VCRDIV and VCRDMA
/// keep the manual's reset value 0: no title has shown one).
pub fn boot_vectors(o: &mut crate::sh2::onchip::OnChip) {
    o.vcrc = (FRT_IC_VECTOR << 8 | FRT_OC_VECTOR) as u16;
    o.vcrwdt = (WDT_IT_VECTOR << 8) as u16;
}

/// Titles whose boot enters the first-read program directly instead of the IP (the first-read
/// fallback; CONTRIBUTING.md, COMPAT "First-read fallback"). Empty: since the BIOS ROM's pointer page
/// answers the security code's calls ([`ROM_ENTRY_FIRST`]), every exit title runs its own IP.
pub const FIRST_READ_ENTRY: &[&str] = &[];

/// Builds the ROM image: the reset vectors, the trampolines, all exception vectors at reset
/// (VBR = 0) pointing at the unhandled trap.
pub fn image() -> Box<[u8]> {
    let mut rom = vec![0u8; BIOS_SIZE].into_boxed_slice();
    let put32 = |rom: &mut [u8], a: u32, v: u32| rom[a as usize..a as usize + 4].copy_from_slice(&v.to_be_bytes());
    let put16 = |rom: &mut [u8], a: u32, v: u16| rom[a as usize..a as usize + 2].copy_from_slice(&v.to_be_bytes());
    for v in 0..FIRST_INTERRUPT_VECTOR {
        put32(&mut rom, v * 4, default_vector(v));
        put16(&mut rom, default_vector(v), 0xF000 | trap::UNHANDLED as u16);
    }
    put32(&mut rom, 0, BOOT_ENTRY);
    put32(&mut rom, 4, MASTER_SP_DEFAULT);
    put32(&mut rom, 8, BOOT_ENTRY);
    put32(&mut rom, 12, MASTER_SP_DEFAULT);
    put16(&mut rom, BOOT_ENTRY, 0xF000 | trap::BOOT as u16);
    put16(&mut rom, UNHANDLED_ENTRY, 0xF000 | trap::UNHANDLED as u16);
    for n in 0..SERVICE_SLOTS {
        put16(&mut rom, SERVICE_ROM + 2 * n, 0xF000 | trap::SERVICE as u16);
    }
    for i in 0..0x100 {
        put16(&mut rom, DISPATCH_ROM + 2 * i, 0xF000 | trap::DISPATCH as u16);
    }
    put16(&mut rom, DISPATCH_RETURN_ENTRY, 0xF000 | trap::DISPATCH_RETURN as u16);
    for (i, op) in [0x001B, 0xAFFD, 0x0009].into_iter().enumerate() {
        put16(&mut rom, SLAVE_IDLE + 2 * i as u32, op);
    }
    for slot in (ROM_ENTRY_FIRST..ROM_ENTRY_END).step_by(4) {
        let trap = rom_entry_trap(slot);
        put32(&mut rom, slot, trap);
        put16(&mut rom, trap, 0xF000 | trap::ROM_ENTRY as u16);
    }
    for n in 0..crate::bup::ENTRIES {
        put32(&mut rom, crate::bup::TABLE_ROM + 4 * n, crate::bup::TRAPS + 2 * n);
        put16(&mut rom, crate::bup::TRAPS + 2 * n, 0xF000 | trap::BUP as u16);
    }
    for v in FIRST_INTERRUPT_VECTOR..128 {
        put32(&mut rom, v * 4, default_vector(v));
        put16(&mut rom, default_vector(v), 0xF000 | trap::IGNORED as u16);
    }
    for v in FIRST_INTERRUPT_VECTOR..128 {
        put16(&mut rom, interrupt_stub(v), 0xF000 | trap::INTERRUPT_STUB as u16);
    }
    // the "Sega Saturn" string a ROM identifies itself with is not reproduced; ours says PEACH
    rom[0x800..0x810].copy_from_slice(b"PEACH HLE BIOS  ");
    rom
}

/// What vector `v` holds when nobody set it: the vector's own unhandled trap for an exception,
/// the ignored interrupt's trap for an interrupt ([`FIRST_INTERRUPT_VECTOR`]).
pub fn default_vector(v: u32) -> u32 {
    match v {
        0..FIRST_INTERRUPT_VECTOR => UNHANDLED_ROM + 2 * v,
        FIRST_INTERRUPT_VECTOR..128 => IGNORED_ROM + 2 * (v - FIRST_INTERRUPT_VECTOR),
        // past the 128-entry table (the service page's slots, e.g. 94h): no vector to name
        _ => UNHANDLED_ENTRY,
    }
}

/// Whether a vector's entry is one of Peach's defaults (nobody set it).
pub fn is_default_vector(entry: u32) -> bool {
    entry == UNHANDLED_ENTRY
        || (UNHANDLED_ROM..UNHANDLED_ROM + 2 * FIRST_INTERRUPT_VECTOR).contains(&entry)
        || (IGNORED_ROM..IGNORED_ROM + 2 * (128 - FIRST_INTERRUPT_VECTOR)).contains(&entry)
}

/// The CPU vector an `UNHANDLED` trap at `pc` stands for (none for [`UNHANDLED_ENTRY`]).
pub fn unhandled_vector(pc: u32) -> Option<u32> {
    (UNHANDLED_ROM..UNHANDLED_ROM + 2 * FIRST_INTERRUPT_VECTOR).contains(&pc).then(|| (pc - UNHANDLED_ROM) / 2)
}

/// The callable stub of interrupt vector `v` (40h-7Fh), and back.
pub fn interrupt_stub(v: u32) -> u32 {
    INTERRUPT_STUB_ROM + 2 * (v - FIRST_INTERRUPT_VECTOR)
}

pub fn stub_vector(pc: u32) -> u32 {
    FIRST_INTERRUPT_VECTOR + (pc - INTERRUPT_STUB_ROM) / 2
}

/// The interrupt vector an `IGNORED` trap at `pc` stands for.
pub fn ignored_vector(pc: u32) -> u32 {
    FIRST_INTERRUPT_VECTOR + (pc - IGNORED_ROM) / 2
}

/// Fills a CPU's vector table in work RAM with the defaults (so an exception nobody set up is
/// logged instead of jumping to 0, and an interrupt nobody set up is ignored).
pub fn fill_vectors(bus: &mut Bus, vbr: u32) {
    for v in 0..128u32 {
        let a = (vbr + v * 4) as usize & 0xF_FFFF;
        bus.wram_h[a..a + 4].copy_from_slice(&default_vector(v).to_be_bytes());
    }
}

/// Fills the service page with the trampolines (see [`SERVICE_PAGE`]).
pub fn fill_services(bus: &mut Bus) {
    for n in 0..SERVICE_SLOTS {
        let a = (SERVICE_PAGE + 4 * n) as usize & 0xF_FFFF;
        bus.wram_h[a..a + 4].copy_from_slice(&(SERVICE_ROM + 2 * n).to_be_bytes());
    }
    // the backup library's slot holds its table, not a trampoline (`bup::TABLE_SLOT`)
    let a = crate::bup::TABLE_SLOT as usize & 0xF_FFFF;
    bus.wram_h[a..a + 4].copy_from_slice(&crate::bup::TABLE_ROM.to_be_bytes());
    // EXPERIMENT (diagnostics only, off by default): PEACH_BIOS_SLOT_<addr> = a value for one
    // slot, to observe what a title does with a slot that holds data rather than a service
    for n in 0..SERVICE_SLOTS {
        let slot = SERVICE_PAGE + 4 * n;
        if let Some(v) = std::env::var(format!("PEACH_BIOS_SLOT_{slot:08X}")).ok().and_then(|v| u32::from_str_radix(&v, 16).ok()) {
            let a = slot as usize & 0xF_FFFF;
            bus.wram_h[a..a + 4].copy_from_slice(&v.to_be_bytes());
        }
    }
}

/// The trampoline `fill_services` puts in a service-page slot.
pub fn service_trampoline(slot: u32) -> u32 {
    SERVICE_ROM + (slot - SERVICE_PAGE) / 2
}

/// The service-page slot whose trampoline is at `pc`.
pub fn service_slot(pc: u32) -> u32 {
    SERVICE_PAGE + 2 * (pc - SERVICE_ROM)
}

/// The trap of the ROM pointer at `slot`, and back.
pub fn rom_entry_trap(slot: u32) -> u32 {
    ROM_ENTRY_TRAPS + (slot - ROM_ENTRY_FIRST) / 2
}

pub fn rom_entry_slot(trap: u32) -> u32 {
    ROM_ENTRY_FIRST + (trap - ROM_ENTRY_TRAPS) * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exceptions_park_and_interrupts_are_ignored_by_default() {
        let rom = image();
        let long = |a: u32| u32::from_be_bytes(rom[a as usize..a as usize + 4].try_into().unwrap());
        let op = |a: u32| u16::from_be_bytes([rom[a as usize], rom[a as usize + 1]]);
        // an address error (vector 9) and a TRAPA vector park on their own traps; an SCU
        // interrupt (42h) returns
        for v in [4, 9, 0x20, 0x3F] {
            assert_eq!(op(long(v * 4)), 0xF000 | trap::UNHANDLED as u16);
            assert_eq!(unhandled_vector(long(v * 4)), Some(v));
        }
        assert_eq!(unhandled_vector(UNHANDLED_ENTRY), None);
        assert_eq!(long(0), BOOT_ENTRY);
        assert_eq!(op(long(0x42 * 4)), 0xF000 | trap::IGNORED as u16);
        assert_eq!(ignored_vector(default_vector(0x42)), 0x42);
        assert!(is_default_vector(default_vector(0x7F)) && is_default_vector(UNHANDLED_ENTRY));
        assert_eq!(default_vector(0x94), UNHANDLED_ENTRY, "past the table: a service-page slot");
        // the traps stay clear of the backup library's area
        assert!(IGNORED_ROM >= crate::bup::TRAPS + 2 * crate::bup::ENTRIES);
        assert!(UNHANDLED_ROM >= IGNORED_ROM + 2 * (128 - FIRST_INTERRUPT_VECTOR));
        assert!(INTERRUPT_STUB_ROM >= UNHANDLED_ROM + 2 * FIRST_INTERRUPT_VECTOR);
        assert!(interrupt_stub(128) <= BIOS_SIZE as u32);
        assert_eq!(op(interrupt_stub(0x4B)), 0xF000 | trap::INTERRUPT_STUB as u16);
        assert_eq!(stub_vector(interrupt_stub(0x4B)), 0x4B);
        assert!(UNHANDLED_ROM + 2 * FIRST_INTERRUPT_VECTOR <= BIOS_SIZE as u32);
    }
}
