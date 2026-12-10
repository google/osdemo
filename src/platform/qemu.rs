// Copyright 2024 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use super::{Platform, PlatformParts};
use crate::{
    console::Console,
    drivers::pl011::take_physical_instance,
    interrupts::set_shared_irq_handler,
    pagetable::{EL1_DEVICE_ATTRIBUTES, EL1_MEMORY_ATTRIBUTES},
    platform::take_early_mapped_device,
};
use aarch64_rt::InitialPagetable;
use arm_gic::{IntId, Trigger, gicv3::GicV3};
use arm_pl011_uart::{Interrupts, PL011Registers, Uart};
use core::ops::Range;
use dtoolkit::fdt::Fdt;
use safe_mmio::PhysicalInstance;

/// The QEMU aarch64 virt platform.
pub struct Qemu {
    pl011_physical: Option<PhysicalInstance<PL011Registers>>,
    pl011_intid: IntId,
    pl011_trigger: Trigger,
}

impl Qemu {
    /// Returns the initial hard-coded page table to use before the Rust code starts.
    pub const fn initial_idmap() -> InitialPagetable {
        let mut idmap = [0; 512];
        idmap[0] = EL1_DEVICE_ATTRIBUTES.bits();
        idmap[1] = EL1_MEMORY_ATTRIBUTES.bits() | 0x40000000;
        idmap[256] = EL1_DEVICE_ATTRIBUTES.bits() | 0x4000000000;
        InitialPagetable(idmap)
    }
}

impl Platform for Qemu {
    type Console = Uart<'static>;

    const EARLY_DEVICE_RANGES: &[Range<usize>] = &[0..0x40000000, 0x4000000000..0x4040000000];

    unsafe fn create(fdt: &Fdt) -> Self {
        // SAFETY: create is only called once with an accurate FDT.
        let (pl011_physical, pl011_intid, pl011_trigger) =
            unsafe { take_physical_instance(fdt) }.expect("No PL011");
        Self {
            pl011_physical: Some(pl011_physical),
            pl011_intid,
            pl011_trigger,
        }
    }

    fn parts(&mut self) -> Option<PlatformParts<Uart<'static>>> {
        let pl011_physical = self.pl011_physical.take()?;
        let mut uart = Uart::new(take_early_mapped_device::<Self, _>(pl011_physical).unwrap());
        uart.set_interrupt_masks(Interrupts::RXI);

        Some(PlatformParts { console: uart })
    }

    fn setup_gic(&self, gic: &mut GicV3) {
        gic.set_interrupt_priority(self.pl011_intid, None, 0x10)
            .unwrap();
        gic.set_trigger(self.pl011_intid, None, self.pl011_trigger)
            .unwrap();
        gic.enable_interrupt(self.pl011_intid, None, true).unwrap();
        set_shared_irq_handler(self.pl011_intid, &Console::<Uart>::handle_irq);
    }
}
