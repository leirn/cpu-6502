/// Bus as seen by the 6502: the common [`cpu_bus::Bus8`] memory bus, plus
/// the two interrupt lines.
///
/// Every 6502 cycle is a bus access (dummy reads included), so the CPU calls
/// `read` or `write` exactly once per cycle and never calls `tick`. A
/// machine that needs cycle accuracy advances its other components (PPU,
/// APU, DMA) inside `read` and `write`.
///
/// The lines are sampled at the end of every cycle, which gives the real
/// interrupt latency (including the CLI/SEI/PLP delay, branch delays and
/// NMI hijacking of BRK and IRQ).
pub trait Bus: cpu_bus::Bus8 {
    /// /NMI line, active when true. Edge-triggered. Default: inactive.
    fn nmi_line(&self) -> bool {
        false
    }

    /// /IRQ line, active when true. Level-triggered. Default: inactive.
    fn irq_line(&self) -> bool {
        false
    }
}
