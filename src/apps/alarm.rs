// Copyright 2024 Google LLC.
// This project is dual-licensed under Apache 2.0 and MIT terms.
// See LICENSE-APACHE and LICENSE-MIT for details.

use crate::drivers::DriverWithInterrupt;
use arm_gic::{IntId, InterruptGroup, gicv3::GicCpuInterface};
use arm_pl031::Rtc;
use chrono::Duration;
use core::sync::atomic::{AtomicBool, Ordering};
use embedded_io::Write;
use log::info;

/// The RTC alarm IRQ has fired, and we have not yet cleared the interrupt.
static ALARM_FIRED: AtomicBool = AtomicBool::new(false);

/// Configures the RTC IRQ.
pub fn irq_setup(rtc: &DriverWithInterrupt<Rtc>) {
    rtc.irq_setup(0x80, &irq_handle);
}

/// Handles an RTC IRQ.
fn irq_handle(_intid: IntId) {
    info!("RTC alarm");
    ALARM_FIRED.store(true, Ordering::SeqCst);
}

/// Finishes handling the alarm IRQ, ready to set another alarm in future.
fn irq_finish(rtc: &mut Rtc, rtc_irq: IntId) {
    if ALARM_FIRED.swap(false, Ordering::SeqCst) {
        rtc.clear_interrupt();
        GicCpuInterface::end_interrupt(rtc_irq, InterruptGroup::Group1);
        info!("Alarm fired, clearing");
    }
}

/// Sets an alarm for 5 seconds in the future.
pub fn alarm<'a>(
    console: &mut impl Write,
    mut args: impl Iterator<Item = &'a str>,
    rtc: &mut Option<DriverWithInterrupt<Rtc>>,
) {
    if let Some(rtc) = rtc {
        irq_finish(&mut rtc.driver, rtc.intid);

        let Some(delay) = args.next() else {
            writeln!(console, "Usage:").unwrap();
            writeln!(console, "  alarm <delay>").unwrap();
            return;
        };
        let Ok(delay) = delay.parse() else {
            writeln!(console, "Invalid delay time").unwrap();
            return;
        };

        let timestamp = rtc.driver.get_time();
        let alarm_time = timestamp + Duration::seconds(delay);
        rtc.driver.set_match(alarm_time).unwrap();
        rtc.driver.enable_interrupt(true);
        writeln!(console, "Set alarm for {alarm_time}").unwrap();
    } else {
        writeln!(console, "No RTC found").unwrap();
    }
}
