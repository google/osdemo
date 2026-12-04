// Copyright 2025 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use crate::{
    cpus::{PerCoreState, current_cpu_index, new_per_core_state_with_default},
    exceptions::init_irq_routing,
    pagetable::IdMap,
    platform::{Platform, PlatformImpl},
};
use alloc::collections::btree_map::BTreeMap;
use arm_gic::{
    IntId, InterruptGroup,
    gicv3::{
        GicCpuInterface, GicV3,
        registers::{Gicd, GicrSgi},
    },
};
use dtoolkit::{Node, fdt::Fdt, standard::NodeStandard};
use log::{debug, info, trace};
use percore::{ExceptionLock, exception_free};
use safe_mmio::PhysicalInstance;
use spin::{Once, mutex::SpinMutex};

type IrqHandler = &'static (dyn Fn(IntId) + Sync);

static SHARED_IRQ_HANDLERS: ExceptionLock<SpinMutex<BTreeMap<IntId, IrqHandler>>> =
    ExceptionLock::new(SpinMutex::new(BTreeMap::new()));
static PRIVATE_IRQ_HANDLERS: PerCoreState<BTreeMap<IntId, IrqHandler>> =
    new_per_core_state_with_default();

pub static GIC: Once<SpinMutex<GicV3>> = Once::new();

/// Sets the IRQ handler for the given interrupt ID to the given function, on all cores.
///
/// Returns the handler that was previously set, if any.
pub fn set_shared_irq_handler(intid: IntId, handler: IrqHandler) -> Option<IrqHandler> {
    trace!("Setting shared IRQ handler for {intid:?}");
    exception_free(|token| {
        assert!(
            !PRIVATE_IRQ_HANDLERS
                .get()
                .borrow(token)
                .borrow()
                .contains_key(&intid),
            "Private IRQ handler already exists for {intid:?}",
        );
        SHARED_IRQ_HANDLERS
            .borrow(token)
            .lock()
            .insert(intid, handler)
    })
}

/// Removes the shared IRQ handler for the given interrupt ID.
///
/// Returns the handler that was previously set, if any.
pub fn remove_shared_irq_handler(intid: IntId) -> Option<IrqHandler> {
    trace!("Removing shared IRQ handler for {intid:?}");
    exception_free(|token| SHARED_IRQ_HANDLERS.borrow(token).lock().remove(&intid))
}

/// Sets the IRQ handler for the given interrupt ID to the given function, on the current core only.
///
/// Returns the handler that was previously set, if any.
pub fn set_private_irq_handler(intid: IntId, handler: IrqHandler) -> Option<IrqHandler> {
    trace!("Setting private IRQ handler for {intid:?}");
    exception_free(|token| {
        assert!(
            !SHARED_IRQ_HANDLERS
                .borrow(token)
                .lock()
                .contains_key(&intid),
            "Private IRQ handler already exists for {intid:?}",
        );
        PRIVATE_IRQ_HANDLERS
            .get()
            .borrow_mut(token)
            .insert(intid, handler)
    })
}

/// Removes the private IRQ handler for the given interrupt ID.
///
/// Returns the handler that was previously set, if any.
pub fn remove_private_irq_handler(intid: IntId) -> Option<IrqHandler> {
    trace!("Removing private IRQ handler for {intid:?}");
    exception_free(|token| PRIVATE_IRQ_HANDLERS.get().borrow_mut(token).remove(&intid))
}

/// Asks the GIC what interrupt is pending and then calls the appropriate handler.
///
/// This should be called when there is an irq_current exception.
///
/// Panics if there is no no pending interrupt, or no registered handler for the pending interrupt.
pub fn handle_irq() {
    let intid = GicCpuInterface::get_and_acknowledge_interrupt(InterruptGroup::Group1)
        .expect("No pending interrupt");
    trace!("IRQ: {intid:?}");
    exception_free(|token| {
        if let Some(handler) = PRIVATE_IRQ_HANDLERS
            .get()
            .borrow(token)
            .borrow()
            .get(&intid)
        {
            handler(intid);
        } else if let Some(handler) = SHARED_IRQ_HANDLERS.borrow(token).lock().get(&intid) {
            handler(intid);
        } else {
            panic!("Unexpected IRQ {:?} with no handler", intid);
        }
    });
}

/// Finds a GICv3 in the given device tree and constructs a driver for it.
///
/// # Safety
///
/// This must only be called once, to avoid creating multiple drivers with aliases to the same GIC.
/// The given FDT must accurately reflect the platform, and the GIC device must not be used anywhere
/// else.
unsafe fn make_gic<'a>(fdt: &Fdt, idmap: &'a IdMap) -> Option<GicV3<'a>> {
    let cpu_count = fdt.cpus().unwrap().cpus().count();

    let node = fdt.root().find_compatible("arm,gic-v3").next()?;
    info!("Found GIC FDT node {}", node.name());
    let mut reg = node.reg().unwrap().unwrap();
    let gicd_region = reg.next().expect("GICD region missing");
    let gicr_region = reg.next().expect("GICR region missing");
    info!("  GICD: {gicd_region:?}");
    info!("  GICR: {gicr_region:?}");
    let gicr_region_size = gicr_region.size::<u64>().unwrap() as usize;
    let gicd_region_size = gicd_region.size::<u64>().unwrap() as usize;
    info!(
        "  GICR space for {} CPUs",
        gicr_region_size / size_of::<GicrSgi>()
    );
    assert_eq!(gicd_region_size, size_of::<Gicd>());
    assert!(gicr_region_size >= size_of::<GicrSgi>() * cpu_count);
    // SAFETY: Our caller promised that the device tree is accurate and we are only called once.
    let gicd_physical =
        unsafe { PhysicalInstance::new(gicd_region.address::<u64>().unwrap() as _) };
    // TODO: Use a new PhysicalInstance type that keeps track of size, as there will likely be more
    // than one redistributor frame. Currently the type only represents the first frame, although
    // GicV3::new takes ownership of all of them.
    // SAFETY: Our caller promised that the device tree is accurate and we are only called once.
    let gicr_physical =
        unsafe { PhysicalInstance::new(gicr_region.address::<u64>().unwrap() as _) };
    let gicd = idmap
        .take_mapped_device(gicd_physical)
        .expect("GICD not mapped");
    let mut gicr = idmap
        .take_mapped_device(gicr_physical)
        .expect("GICR not mapped");
    debug!("GICD: {gicd:?} GICR: {gicr:?} cpu_count {cpu_count}");
    let gic = unsafe { GicV3::new(gicd, gicr.ptr_nonnull(), cpu_count) }
        .expect("Error creating GICv3 driver");

    Some(gic)
}

/// Finds a GICv3 in the device tree, creates a driver for it, initialises it ready to start
/// handling interrupts, and stores it for later access.
///
/// # Safety
///
/// The given FDT must accurately reflect the platform, and the GIC device must already be mapped
/// in the pagetable and not used anywhere else.
pub unsafe fn init_gic(fdt: &Fdt, idmap: &'static IdMap) {
    init_irq_routing();

    GIC.call_once(|| {
        // SAFETY: Our caller promised that the FDT is accurate, and the call_once ensures that this
        // isn't called more than once.
        let mut gic = unsafe { make_gic(fdt, idmap) }.expect("No GIC found in FDT");

        debug!("gic.setup...");
        gic.setup(0);
        debug!("Platform GIC setup");
        PlatformImpl::setup_gic(&mut gic);

        SpinMutex::new(gic)
    });
}

/// Initialises the GIC on a secondary CPU core which has just come online.
///
/// This will panic if `init_gic` has not already been called on the primary CPU core.
pub fn secondary_init_gic() {
    init_irq_routing();

    let cpu = current_cpu_index();
    {
        let mut gic = GIC.get().unwrap().lock();
        gic.init_cpu(cpu);
    }
    GicCpuInterface::enable_group1(true);
    GicCpuInterface::set_priority_mask(0xff);
}
