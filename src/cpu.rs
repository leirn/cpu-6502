use crate::Bus;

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

const NMI_VECTOR: u16 = 0xFFFA;
const RESET_VECTOR: u16 = 0xFFFC;
const IRQ_VECTOR: u16 = 0xFFFE;

/// Programmer-visible registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registers {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
}

impl Default for Registers {
    fn default() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            s: 0xFD,
            p: flags::U | flags::I,
            pc: 0,
        }
    }
}

/// 6502 core.
#[derive(Debug, Clone)]
pub struct Cpu {
    pub regs: Registers,
    variant: Variant,
    cycles: u64,
    nmi_pending: bool,
    irq_line: bool,
}

impl Cpu {
    pub fn new(variant: Variant) -> Self {
        Self {
            regs: Registers::default(),
            variant,
            cycles: 0,
            nmi_pending: false,
            irq_line: false,
        }
    }

    pub fn variant(&self) -> Variant {
        self.variant
    }

    /// Total cycles executed since creation.
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    /// True when ADC/SBC must use BCD arithmetic.
    pub fn decimal_mode_active(&self) -> bool {
        self.variant == Variant::Nmos && self.regs.p & flags::D != 0
    }

    /// Runs the 7-cycle reset sequence and loads PC from $FFFC.
    pub fn reset(&mut self, bus: &mut impl Bus) {
        let pc = self.regs.pc;
        self.read(bus, pc);
        self.read(bus, pc);
        for _ in 0..3 {
            self.read(bus, 0x0100 | u16::from(self.regs.s));
            self.regs.s = self.regs.s.wrapping_sub(1);
        }
        self.regs.p |= flags::I;
        self.regs.pc = self.read_vector(bus, RESET_VECTOR);
    }

    /// Level-triggered IRQ line.
    pub fn set_irq(&mut self, asserted: bool) {
        self.irq_line = asserted;
    }

    /// Edge-triggered NMI.
    pub fn trigger_nmi(&mut self) {
        self.nmi_pending = true;
    }

    /// Executes one instruction (or one interrupt sequence) and returns the
    /// number of cycles consumed.
    pub fn step(&mut self, bus: &mut impl Bus) -> u32 {
        let start = self.cycles;
        // TODO: the real CPU polls interrupts during the last cycle of the
        // previous instruction (matters for CLI/SEI/PLP and branches).
        if self.nmi_pending {
            self.nmi_pending = false;
            self.interrupt(bus, NMI_VECTOR);
        } else if self.irq_line && self.regs.p & flags::I == 0 {
            self.interrupt(bus, IRQ_VECTOR);
        } else {
            let opcode = self.fetch(bus);
            self.execute(bus, opcode);
        }
        (self.cycles - start) as u32
    }

    fn execute(&mut self, bus: &mut impl Bus, opcode: u8) {
        match opcode {
            // NOP
            0xEA => {
                let pc = self.regs.pc;
                self.read(bus, pc);
            }
            // LDA #imm
            0xA9 => {
                let value = self.fetch(bus);
                self.regs.a = value;
                self.set_nz(value);
            }
            _ => unimplemented!(
                "6502 opcode {opcode:#04x} at {:#06x}",
                self.regs.pc.wrapping_sub(1)
            ),
        }
    }

    /// 7-cycle hardware interrupt sequence (NMI or IRQ).
    fn interrupt(&mut self, bus: &mut impl Bus, vector: u16) {
        let pc = self.regs.pc;
        self.read(bus, pc);
        self.read(bus, pc);
        self.push(bus, (pc >> 8) as u8);
        self.push(bus, pc as u8);
        let p = (self.regs.p & !flags::B) | flags::U;
        self.push(bus, p);
        self.regs.p |= flags::I;
        self.regs.pc = self.read_vector(bus, vector);
    }

    fn read(&mut self, bus: &mut impl Bus, addr: u16) -> u8 {
        self.cycles += 1;
        bus.read(addr)
    }

    fn write(&mut self, bus: &mut impl Bus, addr: u16, value: u8) {
        self.cycles += 1;
        bus.write(addr, value);
    }

    fn fetch(&mut self, bus: &mut impl Bus) -> u8 {
        let value = self.read(bus, self.regs.pc);
        self.regs.pc = self.regs.pc.wrapping_add(1);
        value
    }

    fn push(&mut self, bus: &mut impl Bus, value: u8) {
        self.write(bus, 0x0100 | u16::from(self.regs.s), value);
        self.regs.s = self.regs.s.wrapping_sub(1);
    }

    fn read_vector(&mut self, bus: &mut impl Bus, vector: u16) -> u16 {
        let lo = self.read(bus, vector);
        let hi = self.read(bus, vector.wrapping_add(1));
        u16::from_le_bytes([lo, hi])
    }

    fn set_nz(&mut self, value: u8) {
        self.regs.p &= !(flags::N | flags::Z);
        if value == 0 {
            self.regs.p |= flags::Z;
        }
        self.regs.p |= value & flags::N;
    }
}
