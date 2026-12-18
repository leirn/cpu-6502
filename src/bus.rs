/// Memory bus as seen by the 6502.
///
/// Every 6502 cycle is a bus access (dummy reads included), so the CPU calls
/// [`Bus::read`] or [`Bus::write`] exactly once per cycle. A machine that
/// needs cycle accuracy advances its other components (PPU, APU, timers)
/// inside these two methods.
pub trait Bus {
    /// Reads one byte. Consumes one CPU cycle.
    fn read(&mut self, addr: u16) -> u8;

    /// Writes one byte. Consumes one CPU cycle.
    fn write(&mut self, addr: u16, value: u8);
}
