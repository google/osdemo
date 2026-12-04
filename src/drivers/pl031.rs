// Copyright 2026 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

//! Wrapper around the `arm_pl031` crate.

use crate::pagetable::IdMap;
use arm_gic::UniqueMmioPointer;
use arm_pl031::Rtc;
use dtoolkit::{Node, Property, fdt::Fdt, standard::NodeStandard};
use log::info;
use safe_mmio::PhysicalInstance;

/// Registers for a PL031 RTC device.
pub struct Pl031Registers(#[expect(unused)] [u8; 256]);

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
unsafe fn take_physical_instance(fdt: &Fdt) -> Option<PhysicalInstance<Pl031Registers>> {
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
    let region = node
        .reg()
        .unwrap()
        .unwrap()
        .next()
        .expect("PL031 region missing");
    info!("  PL031: {region:?}");
    assert!(region.size::<u64>().unwrap() as usize >= size_of::<Pl031Registers>());

    // SAFETY: Our caller promised that the device tree is accurate and we are only called once.
    Some(unsafe { PhysicalInstance::new(region.address::<u64>().unwrap() as _) })
}

/// Finds the first PL031 in the given device tree, takes ownership of it and contructs a driver for
/// it. Returns `None` if there is no PL031 in the device tree.
///
/// # Safety
///
/// This must only be called once. The given FDT must accurately reflect the platform, and the PL031
/// device must not be used anywhere else.
pub unsafe fn make_pl031(fdt: &Fdt, idmap: &'static IdMap) -> Option<Rtc> {
    // SAFETY: The caller promises only to call us once, and that the FDT is correct.
    let physical_instance = unsafe { take_physical_instance(&fdt) }?;
    let registers = idmap
        .take_mapped_device(physical_instance)
        .expect("PL031 not mapped");
    Some(create(registers))
}
