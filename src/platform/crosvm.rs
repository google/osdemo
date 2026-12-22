// Copyright 2024 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use super::{Platform, PlatformParts};
use crate::{
    console::Console,
    drivers::uart16550::{self, Uart16550Registers},
    interrupts::set_shared_irq_handler,
    pagetable::{EL1_DEVICE_ATTRIBUTES, EL1_MEMORY_ATTRIBUTES},
    platform::take_early_mapped_device,
};
use aarch64_rt::InitialPagetable;
use arm_gic::{IntId, Trigger, gicv3::GicV3};
use core::ops::Range;
use dtoolkit::fdt::Fdt;
use safe_mmio::PhysicalInstance;
use uart_16550::{Config, Uart16550, backend::MmioBackend, spec::registers::IER};

pub struct Crosvm {
    uart_physical: Option<PhysicalInstance<Uart16550Registers>>,
    uart_intid: IntId,
    uart_trigger: Trigger,
}

impl Crosvm {
    /// Returns the initial hard-coded page table to use before the Rust code starts.
    pub const fn initial_idmap() -> InitialPagetable {
        let mut idmap = [0; 512];
        // 1 GiB of device mappings.
        idmap[0] = EL1_DEVICE_ATTRIBUTES.bits();
        // Another 1 GiB of device mappings.
        idmap[1] = EL1_DEVICE_ATTRIBUTES.bits() | 0x40000000;
        // 1 GiB of DRAM.
        idmap[2] = EL1_MEMORY_ATTRIBUTES.bits() | 0x80000000;
        InitialPagetable(idmap)
    }
}

impl Platform for Crosvm {
    type Console = Uart16550<MmioBackend>;

    const EARLY_DEVICE_RANGES: &[Range<usize>] = &[0..0x80000000];

    unsafe fn create(fdt: &Fdt) -> Self {
        // SAFETY: create is only called once with an accurate FDT.
        let (uart_physical, uart_intid, uart_trigger) =
            unsafe { uart16550::take_physical_instance(fdt) }.expect("No 16550");

        Self {
            uart_physical: Some(uart_physical),
            uart_intid,
            uart_trigger,
        }
    }

    fn parts(&mut self) -> Option<PlatformParts<Uart16550<MmioBackend>>> {
        let uart_physical = self.uart_physical.take()?;
        let mut uart =
            uart16550::create(take_early_mapped_device::<Self, _>(uart_physical).unwrap());
        // Enables the RBR data available interrupt.
        uart.init(Config {
            interrupts: IER::DATA_READY,
            ..Default::default()
        })
        .unwrap();

        Some(PlatformParts { console: uart })
    }

    fn setup_gic(&self, gic: &mut GicV3) {
        gic.set_interrupt_priority(self.uart_intid, None, 0x10)
            .unwrap();
        gic.set_trigger(self.uart_intid, None, self.uart_trigger)
            .unwrap();
        gic.enable_interrupt(self.uart_intid, None, true).unwrap();
        set_shared_irq_handler(
            self.uart_intid,
            &Console::<Uart16550<MmioBackend>>::handle_irq,
        );
    }
}
