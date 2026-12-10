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
use dtoolkit::Cells;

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
