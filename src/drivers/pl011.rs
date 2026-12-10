// Copyright 2025 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use super::{InterruptDriven, parse_interrupt};
use arm_gic::{IntId, InterruptGroup, Trigger, gicv3::GicCpuInterface};
use arm_pl011_uart::{Interrupts, PL011Registers, Uart};
use dtoolkit::{Node, Property, fdt::Fdt, standard::NodeStandard};
use safe_mmio::PhysicalInstance;

impl InterruptDriven for Uart<'_> {
    fn handle_irq(&mut self, intid: IntId) {
        self.clear_interrupts(Interrupts::RXI);
        GicCpuInterface::end_interrupt(intid, InterruptGroup::Group1);
    }
}

/// Finds the address of the first PL011 in the given device tree and takes ownership of it.
///
/// # Safety
///
/// This must only be called once. The given FDT must accurately reflect the platform, and the PL011
/// device must not be used anywhere else.
pub unsafe fn take_physical_instance(
    fdt: &Fdt,
) -> Option<(PhysicalInstance<PL011Registers>, IntId, Trigger)> {
    let node = fdt.root().find_compatible("arm,pl011").next()?;
    let region = node
        .reg()
        .unwrap()
        .unwrap()
        .next()
        .expect("PL011 region missing");
    assert!(region.size::<u64>().unwrap() as usize >= size_of::<PL011Registers>());
    let (intid, trigger) = node
        .property("interrupts")
        .expect("Pl011 missing interrupts property")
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
