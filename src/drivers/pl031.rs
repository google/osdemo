// Copyright 2026 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

//! Wrapper around the `arm_pl031` crate.

use crate::{
    drivers::{DriverWithInterrupt, parse_interrupt},
    pagetable::IdMap,
};
use arm_gic::{IntId, Trigger};
use arm_pl031::Rtc;
use dtoolkit::{Node, Property, fdt::Fdt, standard::NodeStandard};
use log::info;
use safe_mmio::{PhysicalInstance, UniqueMmioPointer};

/// Registers for a PL031 RTC device.
#[repr(C)]
pub struct Pl031Registers([u8; 256]);

/// Creates an instance of the RTC driver given a unique pointer to its registers.
fn create(mut registers: UniqueMmioPointer<'static, Pl031Registers>) -> Rtc {
    // SAFETY: The UniqueMmioPointer guarantees that the MMIO region is valid, mapped and has no
    // aliases.
    unsafe { Rtc::new(registers.ptr_mut().cast()) }
}

/// Finds the address of the first PL031 in the given device tree and takes ownership of it.
///
/// # Safety
///
/// This must only be called once. The given FDT must accurately reflect the platform, and the PL031
/// device must not be used anywhere else.
unsafe fn take_physical_instance(
    fdt: &Fdt,
) -> Option<(PhysicalInstance<Pl031Registers>, IntId, Trigger)> {
    let node = fdt
        .root()
        .find_compatible("arm,pl031")
        .chain(fdt.root().children().filter(|child| {
            child
                .property("arm,primecell-periphid")
                .is_some_and(|periphid| periphid.value_as::<u32>() == Ok(0x41030))
        }))
        .next()?;
    info!("Found PL031 node {}", node.name());
    // SAFETY: This is the only place that calls this with this node, and our caller must only call
    // us once.
    unsafe { super::take_physical_instance(node) }
}

/// Finds the first PL031 in the given device tree, takes ownership of it and contructs a driver for
/// it. Returns `None` if there is no PL031 in the device tree.
///
/// # Safety
///
/// This must only be called once. The given FDT must accurately reflect the platform, and the PL031
/// device must not be used anywhere else.
pub unsafe fn make_pl031(fdt: &Fdt, idmap: &'static IdMap) -> Option<DriverWithInterrupt<Rtc>> {
    // SAFETY: The caller promises only to call us once, and that the FDT is correct.
    let (physical_instance, intid, trigger) = unsafe { take_physical_instance(&fdt) }?;
    let registers = idmap
        .take_mapped_device(physical_instance)
        .expect("PL031 not mapped");
    Some(DriverWithInterrupt {
        driver: create(registers),
        intid,
        trigger,
    })
}
