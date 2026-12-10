// Copyright 2026 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use super::{InterruptDriven, parse_interrupt};
use arm_gic::{IntId, InterruptGroup, Trigger, UniqueMmioPointer, gicv3::GicCpuInterface};
use dtoolkit::{Node, Property, fdt::Fdt, standard::NodeStandard};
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
    let region = node
        .reg()
        .unwrap()
        .unwrap()
        .next()
        .expect("16550 region missing");
    assert!(region.size::<u64>().unwrap() as usize >= size_of::<Uart16550Registers>());
    let (intid, trigger) = node
        .property("interrupts")
        .expect("16550 missing interrupts property")
        .as_prop_encoded_array([1, 1, 1])
        .expect("Invalid interrupts property")
        .map(parse_interrupt)
        .next()
        .expect("Empty interrupts property");

    Some((
        // SAFETY: Our caller promised that the device tree is accurate and we are only called once.
        unsafe { PhysicalInstance::new(region.address::<u64>().unwrap() as _) },
        intid,
        trigger,
    ))
}

/// Creates a new instance of the 16550 UART driver with the given registers.
pub fn create(
    mut registers: UniqueMmioPointer<'static, Uart16550Registers>,
) -> Uart16550<MmioBackend> {
    // SAFETY: The UniqueMmioPointer guarantees that the MMIO region is valid, mapped and has no
    // aliases.
    unsafe { Uart16550::new_mmio(registers.ptr_nonnull().cast(), 1) }.unwrap()
}
