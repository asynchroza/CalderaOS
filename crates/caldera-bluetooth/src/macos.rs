use crate::Found;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2_foundation::{NSArray, NSString};
use objc2_io_bluetooth::{IOBluetoothDevice, IOBluetoothDeviceInquiry};
use std::cell::RefCell;

/// Seconds the radio searches.
const SCAN_S: u8 = 12;

thread_local! {
    // The inquiry keeps only a weak link to its delegate, so both are held here.
    static SCAN: RefCell<Option<(Retained<IOBluetoothDeviceInquiry>, Retained<NSObject>)>> = const { RefCell::new(None) };
}

/// The first Bluetooth use in a process blocks until the user has allowed it.
pub fn prepare() {
    // SAFETY: a nil delegate is allowed, and the object is dropped without being started.
    drop(unsafe { IOBluetoothDeviceInquiry::inquiryWithDelegate(None) });
}

pub fn start() -> Result<(), String> {
    stop();
    let delegate = NSObject::new();
    // SAFETY: every delegate method is optional, so a plain object is a valid delegate.
    let inquiry = unsafe { IOBluetoothDeviceInquiry::inquiryWithDelegate(Some(&delegate)) }
        .ok_or("Bluetooth is not available")?;
    // SAFETY: plain calls on an object we own, on the main thread.
    let status = unsafe {
        inquiry.setUpdateNewDeviceNames(true);
        inquiry.setInquiryLength(SCAN_S);
        inquiry.start()
    };
    if status != 0 {
        return Err("Could not search. Check that Bluetooth is on and CalderaOS is allowed to use it.".into());
    }
    SCAN.with(|s| *s.borrow_mut() = Some((inquiry, delegate)));
    Ok(())
}

pub fn stop() {
    SCAN.with(|s| {
        if let Some((inquiry, _)) = s.borrow().as_ref() {
            // SAFETY: stopping an inquiry that has already finished is harmless.
            unsafe { inquiry.stop() };
        }
    });
}

pub fn devices() -> Vec<Found> {
    // SAFETY: both calls return arrays of IOBluetoothDevice.
    let paired = unsafe { IOBluetoothDevice::pairedDevices() };
    let scanned = SCAN.with(|s| s.borrow().as_ref().and_then(|(inquiry, _)| unsafe { inquiry.foundDevices() }));
    [paired, scanned].into_iter().flatten().flat_map(|list| read(&list)).collect()
}

fn read(list: &NSArray) -> Vec<Found> {
    list.iter()
        .filter_map(|object: Retained<AnyObject>| object.downcast::<IOBluetoothDevice>().ok())
        .filter_map(|d| {
            // SAFETY: both properties are NSString and may be nil until the system learns them.
            let name: Option<Retained<NSString>> = unsafe { msg_send![&*d, name] };
            let address: Option<Retained<NSString>> = unsafe { msg_send![&*d, addressString] };
            let address = address?.to_string();
            Some(Found {
                name: name.map_or_else(|| address.clone(), |n| n.to_string()),
                paired: unsafe { d.isPaired() },
                address,
            })
        })
        .collect()
}
