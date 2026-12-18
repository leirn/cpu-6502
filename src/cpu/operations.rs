//! What each instruction does once its operand is fetched.
//!
//! Signatures depend on the instruction kind (see `opcodes::Operation`): the
//! sequencing of bus accesses is done by the CPU, these functions only compute.
use super::Cpu;

// ---------------------------------------------------------------- Helpers

impl Cpu {
    fn add_with_carry(&mut self, value: u8) {
        let sum = self.accumulator as u16 + value as u16 + self.carry as u16;
        let result = sum as u8;
        self.carry = sum > 0xff;
        self.overflow = (self.accumulator ^ result) & (value ^ result) & 0x80 != 0;
        self.accumulator = result;
        self.set_flags_nz(result);
    }

    /// NMOS decimal ADC. Z comes from the binary sum, N and V from the
    /// intermediate result after the low-nibble adjustment, C from the
    /// decimal result.
    fn add_decimal(&mut self, value: u8) {
        let a = self.accumulator;
        let carry = self.carry as u16;
        self.zero = a.wrapping_add(value).wrapping_add(self.carry as u8) == 0;
        let mut low = (a & 0x0f) as u16 + (value & 0x0f) as u16 + carry;
        let mut high = (a >> 4) as u16 + (value >> 4) as u16;
        if low > 0x09 {
            low += 0x06;
        }
        if low > 0x0f {
            high += 1;
        }
        let intermediate = (high << 4) as u8;
        self.negative = intermediate & 0x80 != 0;
        self.overflow = (a ^ intermediate) & !(a ^ value) & 0x80 != 0;
        if high > 0x09 {
            high += 0x06;
        }
        self.carry = high > 0x0f;
        self.accumulator = ((high << 4) | (low & 0x0f)) as u8;
    }

    /// NMOS decimal SBC. All flags come from the binary subtraction, only
    /// the result is adjusted.
    fn subtract_decimal(&mut self, value: u8) {
        let a = self.accumulator;
        let borrow = !self.carry as i16;
        self.add_with_carry(!value);
        let mut low = (a & 0x0f) as i16 - (value & 0x0f) as i16 - borrow;
        let mut high = (a >> 4) as i16 - (value >> 4) as i16;
        if low < 0 {
            low -= 0x06;
            high -= 1;
        }
        if high < 0 {
            high -= 0x06;
        }
        self.accumulator = ((high << 4) | (low & 0x0f)) as u8;
    }

    fn compare(&mut self, register: u8, value: u8) {
        self.carry = register >= value;
        self.set_flags_nz(register.wrapping_sub(value));
    }
}

// ---------------------------------------------------------------- Read

pub fn lda(cpu: &mut Cpu, value: u8) {
    cpu.accumulator = value;
    cpu.set_flags_nz(value);
}
pub fn ldx(cpu: &mut Cpu, value: u8) {
    cpu.x_register = value;
    cpu.set_flags_nz(value);
}
pub fn ldy(cpu: &mut Cpu, value: u8) {
    cpu.y_register = value;
    cpu.set_flags_nz(value);
}
pub fn adc(cpu: &mut Cpu, value: u8) {
    if cpu.decimal_mode_active() {
        cpu.add_decimal(value);
    } else {
        cpu.add_with_carry(value);
    }
}
pub fn sbc(cpu: &mut Cpu, value: u8) {
    if cpu.decimal_mode_active() {
        cpu.subtract_decimal(value);
    } else {
        cpu.add_with_carry(!value);
    }
}
pub fn and(cpu: &mut Cpu, value: u8) {
    cpu.accumulator &= value;
    cpu.set_flags_nz(cpu.accumulator);
}
pub fn ora(cpu: &mut Cpu, value: u8) {
    cpu.accumulator |= value;
    cpu.set_flags_nz(cpu.accumulator);
}
pub fn eor(cpu: &mut Cpu, value: u8) {
    cpu.accumulator ^= value;
    cpu.set_flags_nz(cpu.accumulator);
}
pub fn cmp(cpu: &mut Cpu, value: u8) {
    cpu.compare(cpu.accumulator, value);
}
pub fn cpx(cpu: &mut Cpu, value: u8) {
    cpu.compare(cpu.x_register, value);
}
pub fn cpy(cpu: &mut Cpu, value: u8) {
    cpu.compare(cpu.y_register, value);
}
pub fn bit(cpu: &mut Cpu, value: u8) {
    cpu.zero = cpu.accumulator & value == 0;
    cpu.overflow = value & 0x40 != 0;
    cpu.negative = value & 0x80 != 0;
}
/// NOP with an operand: the read still happens
pub fn nop_read(_cpu: &mut Cpu, _value: u8) {}

// Unofficial
pub fn lax(cpu: &mut Cpu, value: u8) {
    cpu.accumulator = value;
    cpu.x_register = value;
    cpu.set_flags_nz(value);
}
pub fn las(cpu: &mut Cpu, value: u8) {
    let result = value & cpu.stack_pointer;
    cpu.accumulator = result;
    cpu.x_register = result;
    cpu.stack_pointer = result;
    cpu.set_flags_nz(result);
}
pub fn anc(cpu: &mut Cpu, value: u8) {
    and(cpu, value);
    cpu.carry = cpu.negative;
}
pub fn alr(cpu: &mut Cpu, value: u8) {
    cpu.accumulator &= value;
    cpu.accumulator = lsr(cpu, cpu.accumulator);
}
pub fn arr(cpu: &mut Cpu, value: u8) {
    if cpu.decimal_mode_active() {
        arr_decimal(cpu, value);
        return;
    }
    let result = ((cpu.accumulator & value) >> 1) | ((cpu.carry as u8) << 7);
    cpu.accumulator = result;
    cpu.set_flags_nz(result);
    cpu.carry = result & 0x40 != 0;
    cpu.overflow = ((result >> 6) ^ (result >> 5)) & 1 != 0;
}
/// NMOS ARR with the D flag set: the rotation is followed by a BCD fix-up
/// of each nibble, and N/V/C have their own rules.
fn arr_decimal(cpu: &mut Cpu, value: u8) {
    let and = cpu.accumulator & value;
    let mut result = (and >> 1) | ((cpu.carry as u8) << 7);
    cpu.negative = cpu.carry;
    cpu.zero = result == 0;
    cpu.overflow = (and ^ result) & 0x40 != 0;
    if (and & 0x0f) + (and & 0x01) > 0x05 {
        result = (result & 0xf0) | (result.wrapping_add(0x06) & 0x0f);
    }
    cpu.carry = (and & 0xf0) as u16 + (and & 0x10) as u16 > 0x50;
    if cpu.carry {
        result = result.wrapping_add(0x60);
    }
    cpu.accumulator = result;
}
/// ANE / XAA: unstable, uses the most common "magic" constant ($FF)
pub fn ane(cpu: &mut Cpu, value: u8) {
    cpu.accumulator = cpu.x_register & value;
    cpu.set_flags_nz(cpu.accumulator);
}
/// LXA / ATX: unstable, uses the most common "magic" constant ($FF)
pub fn lxa(cpu: &mut Cpu, value: u8) {
    lax(cpu, value);
}
/// AXS / SBX: X = (A AND X) - value, without borrow
pub fn axs(cpu: &mut Cpu, value: u8) {
    let operand = cpu.accumulator & cpu.x_register;
    cpu.carry = operand >= value;
    cpu.x_register = operand.wrapping_sub(value);
    cpu.set_flags_nz(cpu.x_register);
}

// ---------------------------------------------------------------- Write

pub fn sta(cpu: &mut Cpu) -> u8 {
    cpu.accumulator
}
pub fn stx(cpu: &mut Cpu) -> u8 {
    cpu.x_register
}
pub fn sty(cpu: &mut Cpu) -> u8 {
    cpu.y_register
}
pub fn sax(cpu: &mut Cpu) -> u8 {
    cpu.accumulator & cpu.x_register
}

// Unofficial, unstable stores (the CPU ANDs the result with the address high byte + 1)
pub fn sha(cpu: &mut Cpu) -> u8 {
    cpu.accumulator & cpu.x_register
}
pub fn shx(cpu: &mut Cpu) -> u8 {
    cpu.x_register
}
pub fn shy(cpu: &mut Cpu) -> u8 {
    cpu.y_register
}
pub fn tas(cpu: &mut Cpu) -> u8 {
    cpu.stack_pointer = cpu.accumulator & cpu.x_register;
    cpu.stack_pointer
}

// ---------------------------------------------------------------- Read-modify-write

pub fn asl(cpu: &mut Cpu, value: u8) -> u8 {
    cpu.carry = value & 0x80 != 0;
    let result = value << 1;
    cpu.set_flags_nz(result);
    result
}
pub fn lsr(cpu: &mut Cpu, value: u8) -> u8 {
    cpu.carry = value & 0x01 != 0;
    let result = value >> 1;
    cpu.set_flags_nz(result);
    result
}
pub fn rol(cpu: &mut Cpu, value: u8) -> u8 {
    let result = (value << 1) | cpu.carry as u8;
    cpu.carry = value & 0x80 != 0;
    cpu.set_flags_nz(result);
    result
}
pub fn ror(cpu: &mut Cpu, value: u8) -> u8 {
    let result = (value >> 1) | ((cpu.carry as u8) << 7);
    cpu.carry = value & 0x01 != 0;
    cpu.set_flags_nz(result);
    result
}
pub fn inc(cpu: &mut Cpu, value: u8) -> u8 {
    let result = value.wrapping_add(1);
    cpu.set_flags_nz(result);
    result
}
pub fn dec(cpu: &mut Cpu, value: u8) -> u8 {
    let result = value.wrapping_sub(1);
    cpu.set_flags_nz(result);
    result
}

// Unofficial: a read-modify-write followed by a read operation on the result
pub fn slo(cpu: &mut Cpu, value: u8) -> u8 {
    let result = asl(cpu, value);
    ora(cpu, result);
    result
}
pub fn rla(cpu: &mut Cpu, value: u8) -> u8 {
    let result = rol(cpu, value);
    and(cpu, result);
    result
}
pub fn sre(cpu: &mut Cpu, value: u8) -> u8 {
    let result = lsr(cpu, value);
    eor(cpu, result);
    result
}
pub fn rra(cpu: &mut Cpu, value: u8) -> u8 {
    let result = ror(cpu, value);
    adc(cpu, result);
    result
}
pub fn dcp(cpu: &mut Cpu, value: u8) -> u8 {
    let result = value.wrapping_sub(1);
    cmp(cpu, result);
    result
}
pub fn isc(cpu: &mut Cpu, value: u8) -> u8 {
    let result = value.wrapping_add(1);
    sbc(cpu, result);
    result
}

// ---------------------------------------------------------------- Implied

pub fn clc(cpu: &mut Cpu) {
    cpu.carry = false;
}
pub fn sec(cpu: &mut Cpu) {
    cpu.carry = true;
}
pub fn cli(cpu: &mut Cpu) {
    cpu.interrupt = false;
}
pub fn sei(cpu: &mut Cpu) {
    cpu.interrupt = true;
}
pub fn clv(cpu: &mut Cpu) {
    cpu.overflow = false;
}
pub fn cld(cpu: &mut Cpu) {
    cpu.decimal = false;
}
pub fn sed(cpu: &mut Cpu) {
    cpu.decimal = true;
}
pub fn tax(cpu: &mut Cpu) {
    ldx(cpu, cpu.accumulator);
}
pub fn tay(cpu: &mut Cpu) {
    ldy(cpu, cpu.accumulator);
}
pub fn txa(cpu: &mut Cpu) {
    lda(cpu, cpu.x_register);
}
pub fn tya(cpu: &mut Cpu) {
    lda(cpu, cpu.y_register);
}
pub fn tsx(cpu: &mut Cpu) {
    ldx(cpu, cpu.stack_pointer);
}
/// TXS does not change the flags
pub fn txs(cpu: &mut Cpu) {
    cpu.stack_pointer = cpu.x_register;
}
pub fn inx(cpu: &mut Cpu) {
    cpu.x_register = inc(cpu, cpu.x_register);
}
pub fn iny(cpu: &mut Cpu) {
    cpu.y_register = inc(cpu, cpu.y_register);
}
pub fn dex(cpu: &mut Cpu) {
    cpu.x_register = dec(cpu, cpu.x_register);
}
pub fn dey(cpu: &mut Cpu) {
    cpu.y_register = dec(cpu, cpu.y_register);
}
pub fn nop(_cpu: &mut Cpu) {}

// ---------------------------------------------------------------- Branches

pub fn bpl(cpu: &Cpu) -> bool {
    !cpu.negative
}
pub fn bmi(cpu: &Cpu) -> bool {
    cpu.negative
}
pub fn bvc(cpu: &Cpu) -> bool {
    !cpu.overflow
}
pub fn bvs(cpu: &Cpu) -> bool {
    cpu.overflow
}
pub fn bcc(cpu: &Cpu) -> bool {
    !cpu.carry
}
pub fn bcs(cpu: &Cpu) -> bool {
    cpu.carry
}
pub fn bne(cpu: &Cpu) -> bool {
    !cpu.zero
}
pub fn beq(cpu: &Cpu) -> bool {
    cpu.zero
}

// ---------------------------------------------------------------- Stack

pub fn pha(cpu: &mut Cpu) -> u8 {
    cpu.accumulator
}
/// PHP pushes the B flag set (bits 4 and 5)
pub fn php(cpu: &mut Cpu) -> u8 {
    cpu.get_status_register() | 0x30
}
pub fn pla(cpu: &mut Cpu, value: u8) {
    lda(cpu, value);
}
pub fn plp(cpu: &mut Cpu, value: u8) {
    cpu.set_status_register(value);
}
