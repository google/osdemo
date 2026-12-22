// Copyright 2024 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

pub mod pl011;
pub mod pl031;
pub mod uart16550;

use crate::{
    cpus::current_cpu_index,
    interrupts::{GIC, IrqHandler, set_private_irq_handler, set_shared_irq_handler},
};
use arm_gic::{IntId, Trigger, wfi};
use dtoolkit::{Cells, Node, Property, fdt::FdtNode, standard::NodeStandard};
use safe_mmio::PhysicalInstance;

/// Trait for device drivers which can handle interrupts.
pub trait InterruptDriven {
    /// Waits for an IRQ. May return early.
    fn wait_for_irq() {
        wfi();
    }

    /// Handles the given interrupt for the device.
    ///
    /// Note that this may be called with the console locked, so must not try to log anything.
    fn handle_irq(&mut self, intid: IntId);
}

/// Converts an interrupt property from the FDT to an `IntId`.
fn parse_interrupt([interrupt_type, id, trigger]: [Cells; 3]) -> (IntId, Trigger) {
    let interrupt_type = interrupt_type.to_int::<u32>().unwrap();
    let id = id.to_int::<u32>().unwrap();
    let trigger = trigger.to_int::<u32>().unwrap();

    let intid = match interrupt_type {
        0 => IntId::spi(id),
        1 => IntId::ppi(id),
        _ => panic!("Unexpected interrupt type {interrupt_type} in FDT"),
    };
    let trigger = match trigger {
        1 => Trigger::Edge,
        4 => Trigger::Level,
        _ => panic!("Unexpected interrupt trigger {trigger} in FDT"),
    };

    (intid, trigger)
}

/// A driver with an associated interrupt.
pub struct DriverWithInterrupt<T> {
    pub driver: T,
    pub intid: IntId,
    pub trigger: Trigger,
}

impl<T> DriverWithInterrupt<T> {
    /// Enables the interrupt, sets up the trigger and priority, and sets the given handler.
    ///
    /// If it is a private interrupt then it is only configured for the current core.
    pub fn irq_setup(&self, priority: u8, handler: IrqHandler) {
        let mut gic = GIC.get().unwrap().lock();

        if self.intid.is_private() {
            set_private_irq_handler(self.intid, handler);
            let cpu = Some(current_cpu_index());
            gic.set_interrupt_priority(self.intid, cpu, priority)
                .unwrap();
            gic.set_trigger(self.intid, cpu, self.trigger).unwrap();
            gic.enable_interrupt(self.intid, cpu, true).unwrap();
        } else {
            set_shared_irq_handler(self.intid, handler);
            gic.set_interrupt_priority(self.intid, None, priority)
                .unwrap();
            gic.set_trigger(self.intid, None, self.trigger).unwrap();
            gic.enable_interrupt(self.intid, None, true).unwrap();
        }
    }
}

/// Finds the address and IRQ of the given device from the device tree and takes ownership of it.
///
/// # Safety
///
/// This must only be called once for a given device. The given FDT must accurately reflect the
/// platform, and the device must must not be owned anywhere else.
unsafe fn take_physical_instance<T>(
    node: FdtNode,
) -> Option<(PhysicalInstance<T>, IntId, Trigger)> {
    let region = node.reg().unwrap().unwrap().next().expect("Region missing");
    assert!(region.size::<u64>().unwrap() as usize >= size_of::<T>());
    let (intid, trigger) = node
        .property("interrupts")
        .expect("Interrupts property missing")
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
