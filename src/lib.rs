//! Cycle-accurate MOS 6502 CPU core (NMOS and Ricoh 2A03 variants).
//!
//! The core knows nothing about memory maps, mappers or peripherals: the
//! host machine implements [`Bus`] (a [`cpu_bus::Bus8`] plus the interrupt
//! lines) and drives the CPU with [`Cpu::step`].
//!
//! All 256 opcodes are implemented, unofficial ones included.
#![no_std]
#![forbid(unsafe_code)]

mod bus;
mod cpu;

pub use bus::Bus;
pub use cpu::{Cpu, Registers, Variant, flags};
pub use cpu_bus;
