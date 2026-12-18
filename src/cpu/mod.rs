//! Cycle-accurate 6502 core.
//!
//! Every memory access takes exactly one CPU cycle. Instructions are written
//! as the sequence of bus accesses the real CPU performs (including dummy
//! reads and writes), so that cycle counts, timing of register accesses and
//! interrupt latency come out naturally.
//! See <https://www.nesdev.org/wiki/CPU> and <https://www.nesdev.org/6502_cpu.txt>
//!
//! Ported from nes_emu_rust, where it passes nestest and blargg's CPU tests.

use crate::Bus;
use core::fmt;

mod addressing;
mod opcodes;
mod operations;

use addressing::Mode;
use opcodes::{OPCODES, Operation};

/// Processor variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    /// Original NMOS 6502, with decimal mode.
    #[default]
    Nmos,
    /// Ricoh 2A03 / 2A07 (NES): the D flag exists but ADC/SBC ignore it.
    Ricoh2A03,
}

/// Status register (P) bits.
pub mod flags {
    pub const C: u8 = 1 << 0;
    pub const Z: u8 = 1 << 1;
    pub const I: u8 = 1 << 2;
    pub const D: u8 = 1 << 3;
    pub const B: u8 = 1 << 4;
    pub const U: u8 = 1 << 5;
    pub const V: u8 = 1 << 6;
    pub const N: u8 = 1 << 7;
}

const NMI_VECTOR: u16 = 0xfffa;
const RESET_VECTOR: u16 = 0xfffc;
const IRQ_VECTOR: u16 = 0xfffe;

/// Programmer-visible registers, for debuggers, logs and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registers {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    /// Bit 5 always reads 1, the B flag only exists on the stack.
    pub p: u8,
    pub pc: u16,
}

impl Default for Registers {
    fn default() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            s: 0xfd,
            p: flags::U | flags::I,
            pc: 0,
        }
    }
}

/// 6502 core.
#[derive(Debug, Clone)]
pub struct Cpu {
    variant: Variant,
    cycles: u64,

    // Registers
    accumulator: u8,
    x_register: u8,
    y_register: u8,
    program_counter: u16,
    stack_pointer: u8,

    // Flags
    negative: bool,
    overflow: bool,
    decimal: bool,
    interrupt: bool,
    zero: bool,
    carry: bool,

    // Interrupt polling, updated at the end of every cycle.
    // The decision to take an interrupt is made on the second to last cycle of an
    // instruction, hence the `previous_*` values.
    previous_nmi_line: bool,
    need_nmi: bool,
    previous_need_nmi: bool,
    run_irq: bool,
    previous_run_irq: bool,

    /// Set by the JAM opcodes, which freeze the CPU until reset
    is_jammed: bool,
}

impl Cpu {
    pub fn new(variant: Variant) -> Self {
        Self {
            variant,
            cycles: 0,
            accumulator: 0,
            x_register: 0,
            y_register: 0,
            program_counter: 0,
            stack_pointer: 0,
            negative: false,
            overflow: false,
            decimal: false,
            interrupt: true,
            zero: false,
            carry: false,
            previous_nmi_line: false,
            need_nmi: false,
            previous_need_nmi: false,
            run_irq: false,
            previous_run_irq: false,
            is_jammed: false,
        }
    }

    pub fn variant(&self) -> Variant {
        self.variant
    }

    /// Total cycles executed since creation.
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// True after a JAM opcode, until the next reset.
    pub fn is_jammed(&self) -> bool {
        self.is_jammed
    }

    /// True when ADC/SBC use BCD arithmetic.
    pub fn decimal_mode_active(&self) -> bool {
        self.variant == Variant::Nmos && self.decimal
    }

    pub fn registers(&self) -> Registers {
        Registers {
            a: self.accumulator,
            x: self.x_register,
            y: self.y_register,
            s: self.stack_pointer,
            p: self.get_status_register(),
            pc: self.program_counter,
        }
    }

    pub fn set_registers(&mut self, registers: Registers) {
        self.accumulator = registers.a;
        self.x_register = registers.x;
        self.y_register = registers.y;
        self.stack_pointer = registers.s;
        self.set_status_register(registers.p);
        self.program_counter = registers.pc;
    }

    /// Overrides PC, e.g. to start a test ROM at a fixed entry point.
    pub fn set_program_counter(&mut self, address: u16) {
        self.program_counter = address;
    }

    /// Power on: runs the 7-cycle reset sequence with SP starting at 0.
    pub fn power_on(&mut self, bus: &mut impl Bus) {
        self.stack_pointer = 0;
        self.reset_sequence(bus);
    }

    /// Reset button: same sequence as power on, registers other than SP and I are kept
    pub fn reset(&mut self, bus: &mut impl Bus) {
        self.is_jammed = false;
        self.reset_sequence(bus);
    }

    /// Like an interrupt, but the 3 stack writes are turned into reads
    fn reset_sequence(&mut self, bus: &mut impl Bus) {
        self.dummy_read(bus, self.program_counter);
        self.dummy_read(bus, self.program_counter);
        for _ in 0..3 {
            self.dummy_read(bus, 0x0100 | self.stack_pointer as u16);
            self.stack_pointer = self.stack_pointer.wrapping_sub(1);
        }
        self.interrupt = true;
        self.program_counter = self.read_16(bus, RESET_VECTOR);
    }

    /// Executes one instruction, then the pending interrupt if any, and
    /// returns the number of cycles consumed.
    pub fn step(&mut self, bus: &mut impl Bus) -> u32 {
        let start = self.cycles;
        if self.is_jammed {
            // The CPU is stuck, but the rest of the machine keeps running
            self.dummy_read(bus, self.program_counter);
        } else {
            let opcode = self.fetch(bus);
            self.execute(bus, opcode);

            if self.previous_run_irq || self.previous_need_nmi {
                self.interrupt_sequence(bus);
            }
        }
        (self.cycles - start) as u32
    }

    fn execute(&mut self, bus: &mut impl Bus, opcode: u8) {
        let instruction = &OPCODES[opcode as usize];
        let mode = instruction.mode;
        match instruction.operation {
            Operation::Read(operation) => {
                let value = if mode == Mode::Immediate {
                    self.fetch(bus)
                } else {
                    let address = self.operand_address(bus, mode, false);
                    self.read(bus, address)
                };
                operation(self, value);
            }
            Operation::Write(operation) => {
                let address = self.operand_address(bus, mode, true);
                let value = operation(self);
                self.write(bus, address, value);
            }
            Operation::ReadModifyWrite(operation) => {
                if mode == Mode::Accumulator {
                    self.dummy_read(bus, self.program_counter);
                    self.accumulator = operation(self, self.accumulator);
                } else {
                    let address = self.operand_address(bus, mode, true);
                    let value = self.read(bus, address);
                    // The original value is written back while the result is computed
                    self.write(bus, address, value);
                    let result = operation(self, value);
                    self.write(bus, address, result);
                }
            }
            Operation::Implied(operation) => {
                self.dummy_read(bus, self.program_counter);
                operation(self);
            }
            Operation::Branch(condition) => {
                let is_taken = condition(self);
                self.branch(bus, is_taken);
            }
            Operation::UnstableStore(operation) => self.unstable_store(bus, mode, operation),
            Operation::Jmp => {
                let address = self.fetch_16(bus);
                self.program_counter = if mode == Mode::Indirect {
                    self.read_16_in_page(bus, address)
                } else {
                    address
                };
            }
            Operation::Jsr => {
                let low = self.fetch(bus);
                self.dummy_read(bus, 0x0100 | self.stack_pointer as u16);
                self.push(bus, (self.program_counter >> 8) as u8);
                self.push(bus, self.program_counter as u8);
                let high = self.read(bus, self.program_counter);
                self.program_counter = u16::from_le_bytes([low, high]);
            }
            Operation::Rts => {
                self.dummy_read(bus, self.program_counter);
                self.dummy_read(bus, 0x0100 | self.stack_pointer as u16);
                let low = self.pull(bus);
                let high = self.pull(bus);
                self.program_counter = u16::from_le_bytes([low, high]);
                self.dummy_read(bus, self.program_counter);
                self.program_counter = self.program_counter.wrapping_add(1);
            }
            Operation::Rti => {
                self.dummy_read(bus, self.program_counter);
                self.dummy_read(bus, 0x0100 | self.stack_pointer as u16);
                let status = self.pull(bus);
                self.set_status_register(status);
                let low = self.pull(bus);
                let high = self.pull(bus);
                self.program_counter = u16::from_le_bytes([low, high]);
            }
            Operation::Brk => {
                self.fetch(bus); // Padding byte
                self.push(bus, (self.program_counter >> 8) as u8);
                self.push(bus, self.program_counter as u8);
                // An NMI occurring now hijacks the BRK: its vector is used instead
                let vector = if self.need_nmi {
                    self.need_nmi = false;
                    NMI_VECTOR
                } else {
                    IRQ_VECTOR
                };
                self.push(bus, self.get_status_register() | flags::B);
                self.interrupt = true;
                self.program_counter = self.read_16(bus, vector);
                // The first instruction of the handler always runs before another interrupt
                self.previous_need_nmi = false;
            }
            Operation::Push(operation) => {
                self.dummy_read(bus, self.program_counter);
                let value = operation(self);
                self.push(bus, value);
            }
            Operation::Pull(operation) => {
                self.dummy_read(bus, self.program_counter);
                self.dummy_read(bus, 0x0100 | self.stack_pointer as u16);
                let value = self.pull(bus);
                operation(self, value);
            }
            Operation::Jam => self.is_jammed = true,
        }
    }

    /// Relative branch: 2 cycles, +1 if taken, +1 more if the target is on another page
    fn branch(&mut self, bus: &mut impl Bus, is_taken: bool) {
        let offset = self.fetch(bus) as i8;
        if !is_taken {
            return;
        }
        // A taken branch that does not cross a page delays an IRQ by one instruction
        if self.run_irq && !self.previous_run_irq {
            self.run_irq = false;
        }
        self.dummy_read(bus, self.program_counter);
        let target = self.program_counter.wrapping_add(offset as u16);
        if target & 0xff00 != self.program_counter & 0xff00 {
            self.dummy_read(bus, (self.program_counter & 0xff00) | (target & 0x00ff));
        }
        self.program_counter = target;
    }

    /// SHA, SHX, SHY, TAS: store a register ANDed with the high byte of the address + 1.
    /// When the indexing crosses a page, the stored value also replaces the high byte
    /// of the address (unstable on hardware, this is the commonly observed behaviour).
    fn unstable_store(&mut self, bus: &mut impl Bus, mode: Mode, operation: fn(&mut Cpu) -> u8) {
        let (base, index) = match mode {
            Mode::AbsoluteX => (self.fetch_16(bus), self.x_register),
            Mode::AbsoluteY => (self.fetch_16(bus), self.y_register),
            _ => {
                // (Indirect),Y
                let pointer = self.fetch(bus);
                (self.read_16_zero_page(bus, pointer), self.y_register)
            }
        };
        let address = base.wrapping_add(index as u16);
        self.dummy_read(bus, (base & 0xff00) | (address & 0x00ff));
        let value = operation(self) & ((base >> 8) as u8).wrapping_add(1);
        let address = if address & 0xff00 != base & 0xff00 {
            ((value as u16) << 8) | (address & 0x00ff)
        } else {
            address
        };
        self.write(bus, address, value);
    }

    /// IRQ and NMI sequence, 7 cycles
    fn interrupt_sequence(&mut self, bus: &mut impl Bus) {
        self.dummy_read(bus, self.program_counter);
        self.dummy_read(bus, self.program_counter);
        self.push(bus, (self.program_counter >> 8) as u8);
        self.push(bus, self.program_counter as u8);
        // The vector is chosen after pushing PC: an NMI can still hijack an IRQ
        let vector = if self.need_nmi {
            self.need_nmi = false;
            NMI_VECTOR
        } else {
            IRQ_VECTOR
        };
        self.push(bus, self.get_status_register()); // B flag clear
        self.interrupt = true;
        self.program_counter = self.read_16(bus, vector);
    }

    /// End of every CPU cycle: sample the interrupt lines
    fn poll_interrupts(&mut self, bus: &impl Bus) {
        self.previous_need_nmi = self.need_nmi;
        // NMI is edge triggered
        let nmi_line = bus.nmi_line();
        if nmi_line && !self.previous_nmi_line {
            self.need_nmi = true;
        }
        self.previous_nmi_line = nmi_line;

        // IRQ is level triggered and masked by the I flag
        self.previous_run_irq = self.run_irq;
        self.run_irq = bus.irq_line() && !self.interrupt;
    }

    // ---------------------------------------------------------------- Bus accesses
    // Each one is a CPU cycle.

    fn read(&mut self, bus: &mut impl Bus, address: u16) -> u8 {
        let value = bus.read(address);
        self.cycles += 1;
        self.poll_interrupts(bus);
        value
    }

    /// Read whose value is ignored, but which still happens on the bus (with side effects)
    fn dummy_read(&mut self, bus: &mut impl Bus, address: u16) {
        self.read(bus, address);
    }

    fn write(&mut self, bus: &mut impl Bus, address: u16, value: u8) {
        bus.write(address, value);
        self.cycles += 1;
        self.poll_interrupts(bus);
    }

    /// Read the byte at PC and move PC forward
    fn fetch(&mut self, bus: &mut impl Bus) -> u8 {
        let value = self.read(bus, self.program_counter);
        self.program_counter = self.program_counter.wrapping_add(1);
        value
    }

    fn fetch_16(&mut self, bus: &mut impl Bus) -> u16 {
        let low = self.fetch(bus);
        let high = self.fetch(bus);
        u16::from_le_bytes([low, high])
    }

    fn read_16(&mut self, bus: &mut impl Bus, address: u16) -> u16 {
        let low = self.read(bus, address);
        let high = self.read(bus, address.wrapping_add(1));
        u16::from_le_bytes([low, high])
    }

    /// 16-bit read where the high byte does not cross the page ($xxFF -> $xx00)
    fn read_16_in_page(&mut self, bus: &mut impl Bus, address: u16) -> u16 {
        let low = self.read(bus, address);
        let high = self.read(bus, (address & 0xff00) | (address.wrapping_add(1) & 0x00ff));
        u16::from_le_bytes([low, high])
    }

    fn read_16_zero_page(&mut self, bus: &mut impl Bus, pointer: u8) -> u16 {
        self.read_16_in_page(bus, pointer as u16)
    }

    fn push(&mut self, bus: &mut impl Bus, value: u8) {
        self.write(bus, 0x0100 | self.stack_pointer as u16, value);
        self.stack_pointer = self.stack_pointer.wrapping_sub(1);
    }

    fn pull(&mut self, bus: &mut impl Bus) -> u8 {
        self.stack_pointer = self.stack_pointer.wrapping_add(1);
        self.read(bus, 0x0100 | self.stack_pointer as u16)
    }

    // ---------------------------------------------------------------- Flags

    /// P register. Bit 5 is always set, the B flag only exists on the stack
    fn get_status_register(&self) -> u8 {
        ((self.negative as u8) << 7)
            | ((self.overflow as u8) << 6)
            | flags::U
            | ((self.decimal as u8) << 3)
            | ((self.interrupt as u8) << 2)
            | ((self.zero as u8) << 1)
            | (self.carry as u8)
    }

    fn set_status_register(&mut self, value: u8) {
        self.carry = value & flags::C != 0;
        self.zero = value & flags::Z != 0;
        self.interrupt = value & flags::I != 0;
        self.decimal = value & flags::D != 0;
        self.overflow = value & flags::V != 0;
        self.negative = value & flags::N != 0;
    }

    fn set_flags_nz(&mut self, value: u8) {
        self.zero = value == 0;
        self.negative = value & 0x80 != 0;
    }

    // ---------------------------------------------------------------- Debug

    /// Disassembly of the instruction at PC, nestest log style. Uses
    /// [`cpu_bus::Bus8::peek`], so it never changes the machine state.
    pub fn disassemble(&self, bus: &impl Bus, out: &mut impl fmt::Write) -> fmt::Result {
        addressing::disassemble(self, bus, out)
    }

    /// Length in bytes of the instruction at PC.
    pub fn instruction_length(&self, bus: &impl Bus) -> u16 {
        OPCODES[bus.peek(self.program_counter) as usize]
            .mode
            .length()
    }
}

impl<B: Bus> cpu_bus::Cpu<B> for Cpu {
    fn reset(&mut self, bus: &mut B) {
        Cpu::reset(self, bus);
    }

    fn step(&mut self, bus: &mut B) -> u32 {
        Cpu::step(self, bus)
    }

    fn cycles(&self) -> u64 {
        self.cycles
    }
}
