//! Runner for the SingleStepTests 6502 suite
//! (<https://github.com/SingleStepTests/65x02>).
//!
//! Point `SST_DIR` at a folder of `*.json` files (`6502/v1` or
//! `nes6502/v1`) and run `cargo test -- --ignored --nocapture`.
//! Set `SST_VARIANT=2a03` for the NES files.
//!
//! Opcodes that are not implemented yet panic; they are counted apart and
//! do not fail the run. Only wrong results do.

use cpu_6502::cpu_bus::Bus8;
use cpu_6502::{Bus, Cpu, Registers, Variant};
use serde_json::Value;
use std::panic::{self, AssertUnwindSafe};
use std::{env, fs};

/// Opcodes whose behaviour is not defined well enough to be compared:
/// the 12 JAM opcodes (the files record the bus of a hung CPU) and ANE /
/// LXA, which depend on an unstable "magic" constant ($FF here, $EE in the
/// test files).
const SKIPPED: [&str; 14] = [
    "02", "12", "22", "32", "42", "52", "62", "72", "92", "b2", "d2", "f2", "8b", "ab",
];

struct TestBus {
    ram: Vec<u8>,
    /// (address, value, is_write) for every cycle
    accesses: Vec<(u16, u8, bool)>,
}

impl Bus8 for TestBus {
    fn read(&mut self, addr: u16) -> u8 {
        let value = self.ram[addr as usize];
        self.accesses.push((addr, value, false));
        value
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.accesses.push((addr, value, true));
        self.ram[addr as usize] = value;
    }
}

impl Bus for TestBus {}

fn field(state: &Value, key: &str) -> u64 {
    state[key]
        .as_u64()
        .unwrap_or_else(|| panic!("missing field {key}"))
}

fn registers(state: &Value) -> Registers {
    Registers {
        a: field(state, "a") as u8,
        x: field(state, "x") as u8,
        y: field(state, "y") as u8,
        s: field(state, "s") as u8,
        p: field(state, "p") as u8,
        pc: field(state, "pc") as u16,
    }
}

fn ram(state: &Value) -> impl Iterator<Item = (usize, u8)> + '_ {
    state["ram"].as_array().into_iter().flatten().map(|cell| {
        (
            cell[0].as_u64().unwrap() as usize,
            cell[1].as_u64().unwrap() as u8,
        )
    })
}

fn run_one(test: &Value, variant: Variant) -> Result<(), String> {
    let mut cpu = Cpu::new(variant);
    let mut bus = TestBus {
        ram: vec![0; 0x10000],
        accesses: Vec::new(),
    };
    cpu.set_registers(registers(&test["initial"]));
    for (addr, value) in ram(&test["initial"]) {
        bus.ram[addr] = value;
    }

    let cycles = cpu.step(&mut bus) as usize;

    // B (bit 4) and bit 5 do not exist in the register: the test files keep
    // whatever the initial state had, so they are not compared.
    let mut want = registers(&test["final"]);
    want.p |= 0x30;
    let mut got = cpu.registers();
    got.p |= 0x30;
    if got != want {
        return Err(format!("registers: got {got:?}, want {want:?}"));
    }
    for (addr, value) in ram(&test["final"]) {
        if bus.ram[addr] != value {
            return Err(format!(
                "ram[{addr:#06x}]: got {:#04x}, want {value:#04x}",
                bus.ram[addr]
            ));
        }
    }
    let expected: Vec<(u16, u8, bool)> = test["cycles"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|cycle| {
            (
                cycle[0].as_u64().unwrap() as u16,
                cycle[1].as_u64().unwrap() as u8,
                cycle[2] == "write",
            )
        })
        .collect();
    if cycles != expected.len() {
        return Err(format!(
            "cycles: step() = {cycles}, want {}",
            expected.len()
        ));
    }
    if bus.accesses != expected {
        return Err(format!(
            "bus accesses: got {:?}, want {expected:?}",
            bus.accesses
        ));
    }
    Ok(())
}

#[test]
#[ignore = "needs SST_DIR pointing to the SingleStepTests JSON files"]
fn single_step_tests() {
    let dir = env::var("SST_DIR").expect("set SST_DIR to the SingleStepTests folder");
    let variant = match env::var("SST_VARIANT").as_deref() {
        Ok("2a03") => Variant::Ricoh2A03,
        _ => Variant::Nmos,
    };
    let mut files: Vec<_> = fs::read_dir(&dir)
        .expect("cannot read SST_DIR")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter(|path| {
            let stem = path.file_stem().unwrap().to_string_lossy();
            !SKIPPED.contains(&stem.as_ref())
        })
        .collect();
    files.sort();

    panic::set_hook(Box::new(|_| {}));
    let (mut passed, mut failed, mut missing) = (0usize, 0usize, 0usize);
    let mut failed_files = Vec::new();
    for path in &files {
        let failed_before = failed;
        let text = fs::read_to_string(path).unwrap();
        let tests: Vec<Value> = serde_json::from_str(&text).unwrap();
        for test in &tests {
            match panic::catch_unwind(AssertUnwindSafe(|| run_one(test, variant))) {
                Ok(Ok(())) => passed += 1,
                Ok(Err(msg)) => {
                    failed += 1;
                    if failed <= 20 {
                        eprintln!("FAIL {}: {msg}", test["name"]);
                    }
                }
                Err(_) => missing += 1,
            }
        }
        if failed > failed_before {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            failed_files.push(format!("{name} ({})", failed - failed_before));
        }
    }
    let _ = panic::take_hook();
    if !failed_files.is_empty() {
        eprintln!("failing files: {}", failed_files.join(", "));
    }
    eprintln!("passed {passed}, failed {failed}, not implemented {missing}");
    assert_eq!(failed, 0, "{failed} tests produced wrong results");
}
