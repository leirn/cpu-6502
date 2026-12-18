//! Interrupt and reset sequences, which the per-instruction suites do not
//! cover: IRQ masking, CLI/SEI latency, NMI edge detection, BRK, NMI
//! hijacking BRK, RTI, the reset sequence and the branch IRQ delay.
//! See <https://www.nesdev.org/wiki/CPU_interrupts>.

use cpu_6502::cpu_bus::Bus8;
use cpu_6502::{Bus, Cpu, Registers, Variant, flags};

const CODE: u16 = 0x8000;
const NMI_HANDLER: u16 = 0x9000;
const IRQ_HANDLER: u16 = 0xa000;
const NOP: u8 = 0xea;

/// Flat RAM filled with NOPs, whose interrupt lines go active once a given
/// number of bus accesses has been done.
struct TestBus {
    ram: Vec<u8>,
    accesses: u64,
    writes: u64,
    irq_from: Option<u64>,
    nmi_from: Option<u64>,
}

impl Bus8 for TestBus {
    fn read(&mut self, addr: u16) -> u8 {
        self.accesses += 1;
        self.ram[addr as usize]
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.accesses += 1;
        self.writes += 1;
        self.ram[addr as usize] = value;
    }

    fn peek(&self, addr: u16) -> u8 {
        self.ram[addr as usize]
    }
}

impl Bus for TestBus {
    fn nmi_line(&self) -> bool {
        self.nmi_from.is_some_and(|from| self.accesses >= from)
    }

    fn irq_line(&self) -> bool {
        self.irq_from.is_some_and(|from| self.accesses >= from)
    }
}

impl TestBus {
    fn new(program: &[u8]) -> Self {
        let mut ram = vec![NOP; 0x10000];
        ram[CODE as usize..CODE as usize + program.len()].copy_from_slice(program);
        ram[0xfffa..0xfffc].copy_from_slice(&NMI_HANDLER.to_le_bytes());
        ram[0xfffc..0xfffe].copy_from_slice(&CODE.to_le_bytes());
        ram[0xfffe..].copy_from_slice(&IRQ_HANDLER.to_le_bytes());
        Self {
            ram,
            accesses: 0,
            writes: 0,
            irq_from: None,
            nmi_from: None,
        }
    }

    /// Return address pushed by the last interrupt (S was $FD before it).
    fn pushed_pc(&self) -> u16 {
        u16::from_le_bytes([self.ram[0x01fc], self.ram[0x01fd]])
    }

    /// P pushed by the last interrupt.
    fn pushed_p(&self) -> u8 {
        self.ram[0x01fb]
    }
}

fn cpu_with(p: u8) -> Cpu {
    let mut cpu = Cpu::new(Variant::Nmos);
    cpu.set_registers(Registers {
        s: 0xfd,
        p,
        pc: CODE,
        ..Registers::default()
    });
    cpu
}

#[test]
fn irq_is_masked_by_i_flag() {
    let mut bus = TestBus::new(&[NOP]);
    bus.irq_from = Some(0);
    let mut cpu = cpu_with(flags::U | flags::I);
    assert_eq!(cpu.step(&mut bus), 2);
    assert_eq!(cpu.registers().pc, CODE + 1);
}

#[test]
fn irq_is_taken_after_the_current_instruction() {
    let mut bus = TestBus::new(&[NOP]);
    bus.irq_from = Some(0);
    let mut cpu = cpu_with(flags::U);
    assert_eq!(cpu.step(&mut bus), 2 + 7);
    assert_eq!(cpu.registers().pc, IRQ_HANDLER);
    assert_eq!(bus.pushed_pc(), CODE + 1);
    assert_eq!(
        bus.pushed_p() & flags::B,
        0,
        "B is clear for a hardware IRQ"
    );
    assert_ne!(bus.pushed_p() & flags::U, 0);
    assert_ne!(cpu.registers().p & flags::I, 0, "I is set in the handler");
}

#[test]
fn cli_lets_one_more_instruction_run_before_the_irq() {
    let mut bus = TestBus::new(&[0x58, NOP]); // CLI; NOP
    bus.irq_from = Some(0);
    let mut cpu = cpu_with(flags::U | flags::I);
    cpu.step(&mut bus);
    assert_eq!(cpu.registers().pc, CODE + 1, "no IRQ right after CLI");
    cpu.step(&mut bus);
    assert_eq!(cpu.registers().pc, IRQ_HANDLER);
    assert_eq!(bus.pushed_pc(), CODE + 2);
}

#[test]
fn sei_still_lets_a_pending_irq_through() {
    let mut bus = TestBus::new(&[0x78]); // SEI
    bus.irq_from = Some(0);
    let mut cpu = cpu_with(flags::U);
    cpu.step(&mut bus);
    assert_eq!(cpu.registers().pc, IRQ_HANDLER);
    assert_eq!(bus.pushed_pc(), CODE + 1);
    assert_ne!(
        bus.pushed_p() & flags::I,
        0,
        "the pushed P already has I set"
    );
}

#[test]
fn nmi_is_edge_triggered() {
    let mut bus = TestBus::new(&[NOP]);
    bus.nmi_from = Some(0); // held active
    let mut cpu = cpu_with(flags::U | flags::I);
    assert_eq!(cpu.step(&mut bus), 2 + 7);
    assert_eq!(cpu.registers().pc, NMI_HANDLER, "NMI ignores the I flag");
    cpu.step(&mut bus);
    assert_eq!(
        cpu.registers().pc,
        NMI_HANDLER + 1,
        "no second NMI while held"
    );
}

#[test]
fn brk_pushes_b_and_skips_its_padding_byte() {
    let mut bus = TestBus::new(&[0x00, 0xff]); // BRK; padding
    let mut cpu = cpu_with(flags::U);
    assert_eq!(cpu.step(&mut bus), 7);
    assert_eq!(cpu.registers().pc, IRQ_HANDLER);
    assert_eq!(bus.pushed_pc(), CODE + 2);
    assert_ne!(bus.pushed_p() & flags::B, 0);
    assert_ne!(cpu.registers().p & flags::I, 0);
}

#[test]
fn nmi_during_brk_hijacks_its_vector() {
    let mut bus = TestBus::new(&[0x00, 0xff]);
    bus.nmi_from = Some(1); // goes active during BRK
    let mut cpu = cpu_with(flags::U);
    assert_eq!(cpu.step(&mut bus), 7, "a single 7-cycle sequence");
    assert_eq!(cpu.registers().pc, NMI_HANDLER);
    assert_ne!(bus.pushed_p() & flags::B, 0, "B stays set: it was a BRK");
}

#[test]
fn rti_restores_p_and_pc() {
    let mut bus = TestBus::new(&[0x40]); // RTI
    bus.ram[0x01fb] = 0xc3 | flags::B; // N V Z C, and B which is ignored
    bus.ram[0x01fc] = 0x34;
    bus.ram[0x01fd] = 0x12;
    let mut cpu = cpu_with(flags::U | flags::I);
    let mut registers = cpu.registers();
    registers.s = 0xfa;
    cpu.set_registers(registers);
    assert_eq!(cpu.step(&mut bus), 6);
    assert_eq!(cpu.registers().pc, 0x1234);
    assert_eq!(cpu.registers().p, 0xc3 | flags::U);
    assert_eq!(cpu.registers().s, 0xfd);
}

#[test]
fn reset_reads_the_vector_without_writing_the_stack() {
    let mut bus = TestBus::new(&[]);
    let mut cpu = Cpu::new(Variant::Nmos);
    cpu.power_on(&mut bus);
    assert_eq!(bus.accesses, 7);
    assert_eq!(bus.writes, 0, "the 3 stack accesses are reads");
    let registers = cpu.registers();
    assert_eq!(registers.pc, CODE);
    assert_eq!(registers.s, 0xfd);
    assert_ne!(registers.p & flags::I, 0);
}

#[test]
fn taken_branch_without_page_cross_delays_an_irq() {
    // BEQ +0 (taken, same page); NOP; NOP
    let mut bus = TestBus::new(&[0xf0, 0x00, NOP, NOP]);
    // IRQ goes active during the operand fetch, the 2nd of the 3 cycles
    bus.irq_from = Some(2);
    let mut cpu = cpu_with(flags::U | flags::Z);
    assert_eq!(cpu.step(&mut bus), 3);
    assert_eq!(
        cpu.registers().pc,
        CODE + 2,
        "IRQ not taken after the branch"
    );
    cpu.step(&mut bus);
    assert_eq!(cpu.registers().pc, IRQ_HANDLER);
    assert_eq!(
        bus.pushed_pc(),
        CODE + 3,
        "taken after the next instruction"
    );
}
