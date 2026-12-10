// Copyright 2024 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

mod crosvm;
mod qemu;

use arm_gic::gicv3::GicV3;
use core::{ops::Range, ptr::NonNull};
#[cfg(platform = "crosvm")]
pub use crosvm::Crosvm as PlatformImpl;
use dtoolkit::fdt::Fdt;
use embedded_io::{Read, ReadReady, Write, WriteReady};
#[cfg(platform = "qemu")]
pub use qemu::Qemu as PlatformImpl;
use safe_mmio::{PhysicalInstance, Pointee, UniqueMmioPointer};

pub type ConsoleImpl = <PlatformImpl as Platform>::Console;

/// Platform-specific code.
pub trait Platform {
    type Console: Read + ReadReady + Send + Write + WriteReady;

    const EARLY_DEVICE_RANGES: &[Range<usize>];

    /// Creates an instance of the platform.
    ///
    /// # Safety
    ///
    /// This method must only be called once. Calling it multiple times would result in unsound
    /// mutable aliasing.
    unsafe fn create(fdt: &Fdt) -> Self;

    /// Returns the drivers provided by the platform.
    ///
    /// This should return `Some` the first time it is called, but may return `None` on subsequent
    /// calls.
    fn parts(&mut self) -> Option<PlatformParts<Self::Console>>;

    fn setup_gic(&self, _gic: &mut GicV3) {}
}

/// The drivers provided by each platform.
pub struct PlatformParts<Console> {
    /// The primary console.
    pub console: Console,
}

/// Takes ownership of a device which is mapped in a platform's initial idmap.
fn take_early_mapped_device<P: Platform, T: Pointee + ?Sized>(
    physical_instance: PhysicalInstance<T>,
) -> Option<UniqueMmioPointer<'static, T>> {
    if !P::EARLY_DEVICE_RANGES.iter().any(|range| {
        physical_instance.pa() >= range.start
            && physical_instance.pa() + physical_instance.size_of_val() <= range.end
    }) {
        return None;
    }

    let pointer = NonNull::new(T::from_raw_parts_mut(
        physical_instance.pa() as *mut (),
        physical_instance.metadata(),
    ))
    .unwrap();
    // SAFETY: The `PhysicalInstance` gives us unique ownership of the device, and we just checked
    // that it is mapped.
    Some(unsafe { UniqueMmioPointer::new(pointer) })
}
