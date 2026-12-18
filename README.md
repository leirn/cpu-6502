# cpu-6502

Bus-agnostic MOS 6502 CPU core in Rust (`no_std`), with two variants:

- `Variant::Nmos`: original 6502, with decimal mode
- `Variant::Ricoh2A03`: NES CPU, where ADC/SBC ignore the D flag

## Usage

The host machine implements `Bus`. Each `read`/`write` call is exactly one
CPU cycle, so peripherals can be advanced inside those methods for
cycle-accurate timing.

```rust
use cpu_6502::{Bus, Cpu, Variant};

struct Machine { ram: [u8; 0x10000] }

impl Bus for Machine {
    fn read(&mut self, addr: u16) -> u8 { self.ram[addr as usize] }
    fn write(&mut self, addr: u16, value: u8) { self.ram[addr as usize] = value; }
}

let mut machine = Machine { ram: [0; 0x10000] };
let mut cpu = Cpu::new(Variant::Ricoh2A03);
cpu.reset(&mut machine);
let cycles = cpu.step(&mut machine);
```

## Tests

Per-instruction tests come from
[SingleStepTests/65x02](https://github.com/SingleStepTests/65x02):

```sh
SST_DIR=path/to/65x02/6502/v1 cargo test -- --ignored --nocapture
SST_DIR=path/to/65x02/nes6502/v1 SST_VARIANT=2a03 cargo test -- --ignored --nocapture
```

## Status

Skeleton: reset, IRQ/NMI sequences, `NOP` and `LDA #imm`. The other opcodes
are still to be implemented.
