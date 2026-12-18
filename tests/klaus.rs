//! Klaus Dormann's 6502 functional and decimal tests
//! (<https://github.com/Klaus2m5/6502_65C02_functional_tests>).
//!
//! They are GPL-3.0, so the binaries are not stored here: run
//! `scripts/fetch-test-data.sh` first (the decimal test needs cc65 to be
//! assembled), then `cargo test --release --test klaus -- --ignored`.
//! `KLAUS_DIR` overrides the folder of the binaries.
//!
//! Both tests end in a `JMP *` loop: the address of that loop tells
//! whether the functional test passed, the ERROR byte the decimal one.

use cpu_6502::cpu_bus::Bus8;
use cpu_6502::{Bus, Cpu, Variant};
use std::path::PathBuf;
use std::{env, fs};

/// Address of the success trap in the prebuilt functional test.
const FUNCTIONAL_SUCCESS: u16 = 0x3469;
/// Zero-page address of ERROR in the decimal test: 0 when it passed.
const DECIMAL_ERROR: usize = 0x000b;
/// Both tests start at $0400.
const START: u16 = 0x0400;

struct Ram(Vec<u8>);

impl Bus8 for Ram {
    fn read(&mut self, addr: u16) -> u8 {
        self.0[addr as usize]
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.0[addr as usize] = value;
    }

    fn peek(&self, addr: u16) -> u8 {
        self.0[addr as usize]
    }
}

impl Bus for Ram {}

fn load(name: &str) -> Ram {
    let dir = env::var_os("KLAUS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/test-data/klaus")));
    let path = dir.join(name);
    let image = fs::read(&path)
        .unwrap_or_else(|err| panic!("{}: {err} (run scripts/fetch-test-data.sh)", path.display()));
    let mut ram = vec![0; 0x10000];
    ram[..image.len()].copy_from_slice(&image);
    Ram(ram)
}

/// Runs from `START` until the CPU loops on itself, and returns that address.
fn run_until_trap(bus: &mut Ram, max_cycles: u64) -> u16 {
    let mut cpu = Cpu::new(Variant::Nmos);
    cpu.set_program_counter(START);
    loop {
        let pc = cpu.registers().pc;
        cpu.step(bus);
        if cpu.registers().pc == pc {
            return pc;
        }
        assert!(
            cpu.cycles() < max_cycles,
            "no trap after {max_cycles} cycles (PC {pc:#06x})"
        );
    }
}

#[test]
#[ignore = "needs test-data/klaus/6502_functional_test.bin"]
fn functional_test() {
    let mut bus = load("6502_functional_test.bin");
    let trap = run_until_trap(&mut bus, 200_000_000);
    assert_eq!(
        trap, FUNCTIONAL_SUCCESS,
        "trapped at {trap:#06x}: see bin_files/6502_functional_test.lst for the failing test"
    );
}

#[test]
#[ignore = "needs test-data/klaus/6502_decimal_test.bin (assembled with cc65)"]
fn decimal_test() {
    let mut bus = load("6502_decimal_test.bin");
    run_until_trap(&mut bus, 200_000_000);
    assert_eq!(
        bus.0[DECIMAL_ERROR], 0,
        "decimal mode results differ from an NMOS 6502"
    );
}
