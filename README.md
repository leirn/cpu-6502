# cpu-6502

Cycle-accurate MOS 6502 CPU core in Rust (`no_std`), built on
[cpu-bus](https://github.com/leirn/cpu-bus). Two variants:

- `Variant::Nmos`: original 6502, with decimal mode (ADC, SBC and the
  unofficial ARR, RRA, ISC)
- `Variant::Ricoh2A03`: NES CPU, where the D flag is ignored

All 256 opcodes are implemented, unofficial ones included. The core comes
from [nes_emu_rust](https://github.com/leirn/nes_emu_rust), where it passes
nestest and blargg's CPU, timing and interrupt test ROMs.

## Usage

The machine implements `cpu_bus::Bus8` (memory) and `cpu_6502::Bus` (the
/NMI and /IRQ lines). Every cycle is exactly one `read` or `write` call,
dummy accesses included, so the PPU, APU or DMA can be advanced there. The
interrupt lines are sampled at the end of every cycle, which gives the real
interrupt latency (CLI/SEI/PLP delay, branch delays, NMI hijacking BRK and
IRQ).

```rust
use cpu_6502::cpu_bus::Bus8;
use cpu_6502::{Bus, Cpu, Variant};

struct Machine { ram: [u8; 0x10000] }

impl Bus8 for Machine {
    fn read(&mut self, addr: u16) -> u8 { self.ram[addr as usize] }
    fn write(&mut self, addr: u16, value: u8) { self.ram[addr as usize] = value; }
    fn peek(&self, addr: u16) -> u8 { self.ram[addr as usize] }
}

impl Bus for Machine {
    fn nmi_line(&self) -> bool { false }
    fn irq_line(&self) -> bool { false }
}

let mut machine = Machine { ram: [0; 0x10000] };
let mut cpu = Cpu::new(Variant::Ricoh2A03);
cpu.power_on(&mut machine);
let cycles = cpu.step(&mut machine);

let mut line = String::new();
cpu.disassemble(&machine, &mut line).unwrap(); // nestest log style
```

## Tests

`cargo test` runs the unit tests and the interrupt tests (IRQ masking,
CLI/SEI latency, NMI edge detection, BRK and its NMI hijacking, RTI, reset,
branch IRQ delay).

The conformance suites are not stored in this repository (they are large,
and Klaus Dormann's tests are GPL-3.0). `scripts/fetch-test-data.sh` downloads
them into `test-data/`, pinned to fixed commits:

- [Klaus Dormann's](https://github.com/Klaus2m5/6502_65C02_functional_tests)
  functional test, and his decimal test (assembled with cc65, so it needs
  `ca65` and `ld65`):

  ```sh
  cargo test --release --test klaus -- --ignored
  ```

- [SingleStepTests/65x02](https://github.com/SingleStepTests/65x02), which
  compare registers, memory and every bus access, cycle by cycle. A subset
  of 18 opcodes by default, all of them with `SST_ALL=1`:

  ```sh
  SST_DIR=test-data/sst/6502 cargo test --release --test single_step -- --ignored --nocapture
  SST_DIR=test-data/sst/nes6502 SST_VARIANT=2a03 cargo test --release --test single_step -- --ignored --nocapture
  ```

CI runs all of the above, with the SingleStepTests subset.

Both full SingleStepTests suites pass (2,420,000 tests each), except 14
opcodes that are skipped on purpose: the 12 JAM opcodes, and ANE / LXA, whose
result depends on an unstable "magic" constant ($FF here, $EE in the test
files).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
