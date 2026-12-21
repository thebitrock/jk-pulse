//! The link on Windows: an own GATT client over WinRT (the `windows` crate). btleplug keeps one
//! characteristic per UUID, so it cannot reach a module with two FFE1 (one to write to, one to
//! notify with); WinRT lists every one. Scanning stays on btleplug (`bt.rs`). Every decision is
//! a pure function here, tested on Linux; the WinRT glue (`winrt`, Windows only) calls them.

use crate::gatt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

#[cfg(windows)]
pub use winrt::WinLink;

/// The address of a found device as WinRT takes it. btleplug's Windows id is the address as
/// text (`AA:BB:CC:DD:EE:FF`); WinRT wants a number with the first byte of the text highest
/// (btleplug's own `From<BDAddr> for u64`). Anything else is no address (passing).
pub fn address(id: &str) -> io::Result<u64> {
    let a: btleplug::api::BDAddr = id.parse().map_err(|e| {
        io::Error::new(io::ErrorKind::InvalidInput, format!("not an address: {id:?} ({e})"))
    })?;
    Ok(a.into())
}

/// An FFE1 characteristic for the pick: WinRT's `GattCharacteristicProperties` keep ATT's
/// property bits in their low byte (broadcast 0x01 … extended properties 0x80); the higher flags
/// (reliable writes 0x100, writable auxiliaries 0x200) are dropped.
pub fn char_of(props: u32) -> gatt::Char {
    gatt::Char { props: props as u8 }
}

/// A step's `GattCommunicationStatus` (its number) as a result. None is lasting: an unreachable
/// device, a refused access and an ATT error from the module may all pass (Linux's ATT error is
/// passing too), so the hub tries again.
pub fn status(code: i32, what: &str) -> io::Result<()> {
    use io::ErrorKind::{NotConnected, Other, PermissionDenied};
    let (kind, said) = match code {
        0 => return Ok(()),
        1 => (NotConnected, "unreachable"),
        2 => (Other, "protocol error"),
        3 => (PermissionDenied, "access denied"),
        n => return Err(io::Error::other(format!("{what}: status {n}"))),
    };
    Err(io::Error::new(kind, format!("{what}: {said}")))
}

/// What `Link::recv` gives: a notification that came (one already there first, also after the
/// link dropped: it did come); else lost, at once, when `lost` is set or the handler is gone;
/// else one that comes within `wait`, or `None`.
pub fn next(
    rx: &Receiver<Vec<u8>>,
    lost: &AtomicBool,
    wait: Duration,
) -> io::Result<Option<Vec<u8>>> {
    let gone = || io::Error::new(io::ErrorKind::ConnectionAborted, "link lost");
    if let Ok(v) = rx.try_recv() {
        return Ok(Some(v));
    }
    if lost.load(Relaxed) {
        return Err(gone());
    }
    match rx.recv_timeout(wait) {
        Ok(v) => Ok(Some(v)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => Err(gone()),
    }
}

/// The WinRT glue: the calls and nothing that decides.
#[cfg(windows)]
mod winrt {
    use super::{address, char_of, next, status};
    use crate::bt::{Found, pick_complete, scan_until};
    use crate::frame::Request;
    use crate::gatt::WriteKind;
    use crate::link::Link;
    use std::io;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::sync::mpsc::{self, Receiver};
    use std::time::Duration;
    use windows::Devices::Bluetooth::GenericAttributeProfile::{
        GattCharacteristic, GattCharacteristicsResult,
        GattClientCharacteristicConfigurationDescriptorValue as Cccd, GattDeviceService,
        GattSession, GattSharingMode, GattValueChangedEventArgs, GattWriteOption,
    };
    use windows::Devices::Bluetooth::{
        BluetoothAddressType, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice,
    };
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};
    use windows::core::{GUID, IInspectable, Ref, RuntimeType};
    use windows_future::IAsyncOperation;

    const FFE0: GUID = GUID::from_u128(0x0000ffe0_0000_1000_8000_00805f9b34fb);
    const FFE1: GUID = GUID::from_u128(0x0000ffe1_0000_1000_8000_00805f9b34fb);
    /// Uncached: Windows asks the module (and connects for it), not what it remembers.
    const UNCACHED: BluetoothCacheMode = BluetoothCacheMode::Uncached;
    /// The longest wait for a step of the open (connects took up to 10 s on a weak link,
    /// spec 5) and for a write. WinRT's own wait (`join`) has no end, and some drivers never
    /// answer an uncached query (btleplug's issue 325): past it the step is cancelled.
    const OPEN: Duration = Duration::from_secs(30);
    const WRITE: Duration = Duration::from_secs(5);
    /// How long `open` scans for a device Windows does not know (btleplug's link: 10 s too).
    const FIND_SECS: u64 = 10;

    /// A WinRT error of step `what` in words. A null result (a device Windows does not know)
    /// comes as an error with no failure code: not found, passing.
    fn win(what: &str) -> impl Fn(windows::core::Error) -> io::Error + '_ {
        move |e| match e.code().is_ok() {
            true => io::Error::new(io::ErrorKind::NotFound, format!("{what}: nothing found")),
            false => io::Error::other(format!("{what}: {e}")),
        }
    }

    /// Waits on this thread (the link's own, never the window's) up to `limit` for `op`, which
    /// WinRT completes on a thread of its own; past it `op` is cancelled and the step timed out.
    fn finish<T: RuntimeType + Send + 'static>(
        op: windows::core::Result<IAsyncOperation<T>>,
        limit: Duration,
        what: &str,
    ) -> io::Result<T> {
        let op = op.map_err(win(what))?;
        let (tx, rx) = mpsc::channel();
        op.when(move |r| {
            let _ = tx.send(r);
        })
        .map_err(win(what))?;
        match rx.recv_timeout(limit) {
            Ok(r) => r.map_err(win(what)),
            Err(_) => {
                let _ = op.Cancel();
                let e = format!("{what}: no answer in {} s", limit.as_secs());
                Err(io::Error::new(io::ErrorKind::TimedOut, e))
            }
        }
    }

    /// The characteristics a discovery gave, once its status says Success.
    fn chars(
        op: windows::core::Result<IAsyncOperation<GattCharacteristicsResult>>,
        what: &str,
    ) -> io::Result<Vec<GattCharacteristic>> {
        let r = finish(op, OPEN, what)?;
        status(r.Status().map_err(win(what))?.0, what)?;
        Ok(r.Characteristics().map_err(win(what))?.into_iter().collect())
    }

    /// A notification's bytes.
    fn bytes(buf: &IBuffer) -> windows::core::Result<Vec<u8>> {
        let r = DataReader::FromBuffer(buf)?;
        let mut v = vec![0; r.UnconsumedBufferLength()? as usize];
        r.ReadBytes(&mut v)?;
        Ok(v)
    }

    /// The device, its GATT session and the flag its connection-status handler sets when the
    /// link drops. Dropping it removes the handler and closes both: with every handle to the
    /// device closed, Windows lets the link go.
    struct Device {
        device: BluetoothLEDevice,
        session: GattSession,
        token: i64,
        lost: Arc<AtomicBool>,
    }

    impl Device {
        fn open(f: &Found) -> io::Result<Device> {
            let addr = address(&f.id)?;
            let what = "finding the device";
            let find = || match f.random {
                true => BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(
                    addr,
                    BluetoothAddressType::Random,
                ),
                false => BluetoothLEDevice::FromBluetoothAddressAsync(addr),
            };
            let device = match finish(find(), OPEN, what) {
                // Windows may know an unpaired address only once it has heard it lately (a
                // reconnect minutes after the search): hear it by a short scan, as the btleplug
                // link did before every open, then ask once more.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    let _ = scan_until(FIND_SECS, |v| v.iter().any(|d| d.id == f.id));
                    finish(find(), OPEN, what)?
                }
                r => r?,
            };
            let what = "opening a GATT session";
            let id = device.BluetoothDeviceId().map_err(win(what))?;
            let session = finish(GattSession::FromDeviceIdAsync(&id), OPEN, what)?;
            // Keeps the link up between requests. Not every adapter can (CanMaintainConnection);
            // without it the link may drop sooner, which the hub recovers from.
            let _ = session.SetMaintainConnection(true);
            // Set once and never cleared: Windows may bring the link back by itself
            // (MaintainConnection), but the BMS's session on it starts over.
            let lost = Arc::new(AtomicBool::new(false));
            let flag = lost.clone();
            let on_status = TypedEventHandler::new(
                move |d: Ref<BluetoothLEDevice>, _: Ref<IInspectable>| {
                    let now = d.as_ref().and_then(|d| d.ConnectionStatus().ok());
                    if now != Some(BluetoothConnectionStatus::Connected) {
                        flag.store(true, Relaxed);
                    }
                    Ok(())
                },
            );
            let what = "watching the link";
            let token = device.ConnectionStatusChanged(&on_status).map_err(win(what))?;
            Ok(Device { device, session, token, lost })
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            let _ = self.device.RemoveConnectionStatusChanged(self.token);
            let _ = self.session.Close();
            let _ = self.device.Close();
        }
    }

    /// A connected BMS: FFE0, the FFE1 to write to and the one to notify with (one
    /// characteristic may be both), the notifications as they came. Dropping it removes the
    /// handlers and closes the service, the session and the device.
    pub struct WinLink {
        write: GattCharacteristic,
        option: GattWriteOption,
        notify: GattCharacteristic,
        token: i64,
        rx: Receiver<Vec<u8>>,
        service: GattDeviceService,
        /// Last: dropped after the service is closed.
        dev: Device,
    }

    impl WinLink {
        /// Finds `f`, connects, discovers FFE0 and every FFE1 in it, picks the one to write to
        /// and the one to notify with (`bt::pick_complete`) and turns notifications on.
        /// Whatever was opened is closed again on an error.
        pub fn open(f: &Found) -> io::Result<WinLink> {
            let dev = Device::open(f)?;
            let what = "discovery: services";
            let op = dev.device.GetGattServicesForUuidWithCacheModeAsync(FFE0, UNCACHED);
            let found = finish(op, OPEN, what)?;
            status(found.Status().map_err(win(what))?.0, what)?;
            let service = found.Services().map_err(win(what))?.into_iter().next();
            // The scan saw FFE0 advertised: none here is Windows' discovery failing (passing).
            let none = "discovery: Windows shows no service FFE0";
            let service = service.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, none))?;
            // Some services refuse discovery (AccessDenied) until opened (btleplug found);
            // shared, so another app keeps its use. Its outcome is the discovery's to tell.
            let _ = finish(service.OpenAsync(GattSharingMode::SharedReadAndWrite), OPEN, "FFE0");
            let what = "discovery: FFE1";
            let op = service.GetCharacteristicsForUuidWithCacheModeAsync(FFE1, UNCACHED);
            let ffe1 = chars(op, what)?;
            let props = ffe1.iter().map(|c| c.CharacteristicProperties().map(|p| char_of(p.0)));
            let props = props.collect::<Result<Vec<_>, _>>().map_err(win(what))?;
            // No FFE1 is lasting only beside other characteristics (an empty FFE0 is Windows'
            // discovery failing): the FFE1 query cannot tell them apart, so count them then.
            let in_ffe0 = match ffe1.len() {
                0 => {
                    let op = service.GetCharacteristicsWithCacheModeAsync(UNCACHED);
                    chars(op, "discovery: FFE0")?.len()
                }
                n => n,
            };
            // One service seen: only FFE0 was asked for.
            let (w, n, kind) = pick_complete(1, in_ffe0, &props)?;
            let option = match kind {
                WriteKind::WithoutResponse => GattWriteOption::WriteWithoutResponse,
                WriteKind::WithResponse => GattWriteOption::WriteWithResponse,
            };
            let (write, notify) = (ffe1[w].clone(), ffe1[n].clone());
            // Called on a WinRT thread: each value goes to the link's thread by the channel.
            let (tx, rx) = mpsc::channel();
            let on_value = TypedEventHandler::new(
                move |_: Ref<GattCharacteristic>, args: Ref<GattValueChangedEventArgs>| {
                    if let Some(args) = args.as_ref() {
                        let _ = tx.send(bytes(&args.CharacteristicValue()?)?);
                    }
                    Ok(())
                },
            );
            // The handler first: nothing that comes after the CCCD write is missed.
            let token = notify.ValueChanged(&on_value).map_err(win("notifications"))?;
            let link = WinLink { write, option, notify, token, rx, service, dev };
            // From here a failure drops `link`: its handlers go and all of it is closed.
            let what = "enabling notifications";
            let cccd = Cccd::Notify;
            let op = link.notify.WriteClientCharacteristicConfigurationDescriptorAsync(cccd);
            status(finish(op, OPEN, what)?.0, what)?;
            Ok(link)
        }
    }

    impl Link for WinLink {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            let what = "writing";
            let w = DataWriter::new().map_err(win(what))?;
            w.WriteBytes(req.bytes()).map_err(win(what))?;
            let buf = w.DetachBuffer().map_err(win(what))?;
            let op = self.write.WriteValueWithOptionAsync(&buf, self.option);
            status(finish(op, WRITE, what)?.0, what)
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            next(&self.rx, &self.dev.lost, wait)
        }
    }

    impl Drop for WinLink {
        fn drop(&mut self) {
            let _ = self.notify.RemoveValueChanged(self.token);
            let _ = self.service.Close();
            // `dev` drops next: its handler, the session, the device.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gatt::{WriteKind::WithoutResponse, pick_ffe1};
    use crate::link::lasting;
    use io::ErrorKind::{ConnectionAborted, InvalidInput, NotConnected, Other, PermissionDenied};
    use std::sync::mpsc::channel;
    use std::time::Instant;

    /// btleplug's Windows id is the address as text; WinRT takes it as a number, the first byte
    /// of the text the highest.
    #[test]
    fn the_id_is_the_address_winrt_takes() {
        assert_eq!(address("AA:BB:CC:DD:EE:FF").unwrap(), 0xAABB_CCDD_EEFF);
        assert_eq!(address("20:21:11:00:00:01").unwrap(), 0x2021_1100_0001);
        // Anything else (a CoreBluetooth UUID, a BlueZ path) is no address: said, and passing.
        for id in ["1C3A7F2E-0000-4000-8000-00805F9B34FB", "/org/bluez/hci0", ""] {
            let e = address(id).unwrap_err();
            assert!(e.kind() == InvalidInput && !lasting(&e), "{id}: {e}");
        }
    }

    /// WinRT's property flags keep ATT's bits in their low byte, so the new module (write-only
    /// FFE1, then read + notify FFE1), the old one and the bench one pick as on Linux; the
    /// extended flags (reliable writes 0x100, writable auxiliaries 0x200) play no part.
    #[test]
    fn winrt_properties_pick_as_att_bits() {
        let chars = |p: &[u32]| p.iter().map(|&p| char_of(p)).collect::<Vec<_>>();
        assert_eq!(pick_ffe1(&chars(&[0x0c, 0x12])), Ok((0, 1, WithoutResponse)));
        assert_eq!(pick_ffe1(&chars(&[0x1c])), Ok((0, 0, WithoutResponse)));
        assert_eq!(pick_ffe1(&chars(&[0x14])), Ok((0, 0, WithoutResponse)));
        assert_eq!(pick_ffe1(&chars(&[0x10c, 0x212])), Ok((0, 1, WithoutResponse)));
        assert_eq!(char_of(0x312).props, 0x12);
    }

    /// A GATT status other than Success fails its step in words, never as lasting: an
    /// unreachable device, a refused access and an ATT error may all pass (Linux takes an ATT
    /// error the same way).
    #[test]
    fn a_gatt_status_fails_the_step_but_never_for_good() {
        assert!(status(0, "writing").is_ok());
        let cases = [
            (1, NotConnected, "unreachable"),
            (2, Other, "protocol error"),
            (3, PermissionDenied, "access denied"),
            (9, Other, "status 9"),
        ];
        for (code, kind, said) in cases {
            let e = status(code, "writing").unwrap_err();
            assert!(e.kind() == kind && !lasting(&e), "{code}: {e}");
            let text = e.to_string();
            assert!(text.starts_with("writing: ") && text.contains(said), "{text}");
        }
    }

    /// `recv` over the handler's channel and the lost flag: what came is given first (also after
    /// a drop: it did come), then lost at once; nothing within the wait is `None`; a handler gone
    /// is lost too.
    #[test]
    fn recv_gives_what_came_then_lost() {
        let (tx, rx) = channel();
        let lost = AtomicBool::new(false);
        let short = Duration::from_millis(20);
        let t0 = Instant::now();
        assert_eq!(next(&rx, &lost, short).unwrap(), None);
        assert!(t0.elapsed() >= short, "{:?}", t0.elapsed());
        tx.send(vec![1]).unwrap();
        tx.send(vec![2]).unwrap();
        lost.store(true, Relaxed);
        assert_eq!(next(&rx, &lost, short).unwrap(), Some(vec![1]));
        assert_eq!(next(&rx, &lost, short).unwrap(), Some(vec![2]));
        let t0 = Instant::now();
        let e = next(&rx, &lost, Duration::from_secs(5)).unwrap_err();
        assert!(e.kind() == ConnectionAborted && t0.elapsed() < Duration::from_secs(1), "{e}");
        // The handler gone (its sender dropped), no flag: lost as well, without the wait.
        let (tx, rx) = channel::<Vec<u8>>();
        drop(tx);
        let t0 = Instant::now();
        let e = next(&rx, &AtomicBool::new(false), Duration::from_secs(5)).unwrap_err();
        assert!(e.kind() == ConnectionAborted && t0.elapsed() < Duration::from_secs(1), "{e}");
        // One that comes while it waits.
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            tx.send(vec![3]).unwrap();
        });
        let got = next(&rx, &AtomicBool::new(false), Duration::from_secs(5)).unwrap();
        assert_eq!(got, Some(vec![3]));
    }
}
