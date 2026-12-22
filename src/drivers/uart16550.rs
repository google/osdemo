// Copyright 2026 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use super::InterruptDriven;
use arm_gic::{IntId, InterruptGroup, Trigger, UniqueMmioPointer, gicv3::GicCpuInterface};
use dtoolkit::{Tree, fdt::Fdt, standard::NodeStandard};
use safe_mmio::PhysicalInstance;
use uart_16550::{
    Uart16550,
    backend::{Backend, MmioBackend},
};

impl<B: Backend> InterruptDriven for Uart16550<B> {
    fn handle_irq(&mut self, intid: IntId) {
        GicCpuInterface::end_interrupt(intid, InterruptGroup::Group1);
    }
}

/// Registers for a 16550 UART device.
#[repr(C)]
pub struct Uart16550Registers([u8; 8]);

/// Finds the address of the first 16550 UART in the given device tree and takes ownership of it.
///
/// # Safety
///
/// This must only be called once. The given FDT must accurately reflect the platform, and the UART
/// must not be used anywhere else.
pub unsafe fn take_physical_instance(
    fdt: &Fdt,
) -> Option<(PhysicalInstance<Uart16550Registers>, IntId, Trigger)> {
    let node = fdt.root().find_compatible("ns16550a").next()?;
    // SAFETY: This is the only place that calls this with this node, and our caller must only call
    // us once.
    unsafe { super::take_physical_instance(node) }
}

/// Creates a new instance of the 16550 UART driver with the given registers.
pub fn create(
    mut registers: UniqueMmioPointer<'static, Uart16550Registers>,
) -> Uart16550<MmioBackend> {
    // SAFETY: The UniqueMmioPointer guarantees that the MMIO region is valid, mapped and has no
    // aliases.
    unsafe { Uart16550::new_mmio(registers.ptr_nonnull().cast(), 1) }.unwrap()
}
