//! Scanning (btleplug on every system) and opening a link to a BMS: Linux's own ATT socket
//! (BlueZ's D-Bus GATT client shows no services of this BMS, spec 5), Windows' own GATT link over
//! WinRT (`win.rs`: btleplug keeps one FFE1 of two), btleplug on macOS.

use crate::gatt::{self, PickError, WriteKind};
use crate::link::Link;
use btleplug::api::bleuuid::uuid_from_u16;
use btleplug::api::{AddressType, Central, Manager as _, Peripheral as _, ScanFilter};
use btleplug::platform::{Adapter, Manager};
use std::cmp::Reverse;
use std::ffi::OsString;
use std::io;
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;
use uuid::Uuid;

const FFE0: Uuid = uuid_from_u16(0xFFE0);

/// A BMS seen in a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// The address on Linux and Windows, the CoreBluetooth UUID on macOS.
    pub id: String,
    pub rssi: Option<i16>,
    /// A random (not public) address.
    pub random: bool,
}

/// What a scan saw of one device: name, id, RSSI, random address, advertises FFE0.
type Seen = (String, String, Option<i16>, bool, bool);

/// The devices that advertise FFE0, strongest first (no RSSI last). `require_rssi`: drop those
/// with no RSSI too (on Linux they are devices BlueZ remembers but did not hear in this scan).
fn keep(v: Vec<Seen>, require_rssi: bool) -> Vec<Found> {
    let mut found: Vec<Found> = v
        .into_iter()
        .filter(|s| s.4 && (s.2.is_some() || !require_rssi))
        .map(|(name, id, rssi, random, _)| Found { name, id, rssi, random })
        .collect();
    found.sort_by_key(|f| Reverse(f.rssi));
    found
}

fn io_err(e: btleplug::Error) -> io::Error {
    io::Error::other(e)
}

/// A runtime for one blocking call or one link: btleplug's tasks run only inside its `block_on`.
fn runtime() -> io::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()
}

/// Set to anything, it keeps this program off the radio. A session that works on the code with
/// nobody beside it must not reach a live battery (`.claude/settings.json` sets it there).
const NO_BLUETOOTH: &str = "JKPULSE_NO_BLUETOOTH";

/// Asked before every use of the radio: here for a scan, in `att.rs` and `win.rs` for a connect.
pub(crate) fn radio_allowed() -> io::Result<()> {
    allowed(std::env::var_os(NO_BLUETOOTH))
}

fn allowed(off: Option<OsString>) -> io::Result<()> {
    match off {
        Some(v) if !v.is_empty() => {
            let why = format!("Bluetooth is switched off: {NO_BLUETOOTH} is set");
            Err(crate::link::unsupported(why))
        }
        _ => Ok(()),
    }
}

async fn adapter() -> io::Result<Adapter> {
    radio_allowed()?;
    let adapters = Manager::new().await.map_err(io_err)?.adapters().await.map_err(io_err)?;
    let none = || io::Error::new(io::ErrorKind::NotFound, "no Bluetooth adapter");
    adapters.into_iter().next().ok_or_else(none)
}

/// How often a scan looks at what it has heard.
const POLL: Duration = Duration::from_millis(500);

/// Scans for `secs` seconds; the devices that advertise FFE0, strongest first.
pub fn scan(secs: u64) -> io::Result<Vec<Found>> {
    scan_until(secs, |_| false)
}

/// Scans for at most `max_secs` seconds, looking at what it has heard every 500 ms; returns as
/// soon as `done` says so about it. The devices that advertise FFE0, strongest first. On Linux
/// btleplug also lists every device BlueZ remembers; those not heard in this scan have no RSSI
/// (seen on the bench, BlueZ 5.88) and are dropped, so `open` never waits on a battery that is
/// not there.
pub fn scan_until(max_secs: u64, done: impl Fn(&[Found]) -> bool) -> io::Result<Vec<Found>> {
    runtime()?.block_on(async {
        let a = adapter().await?;
        a.start_scan(ScanFilter { services: vec![FFE0] }).await.map_err(io_err)?;
        let found = listen(&a, Duration::from_secs(max_secs), done).await;
        // Never an error: what was heard is the result. Another client may hold BlueZ's
        // discovery or end it ("No discovery started"), and that says nothing about the scan.
        let _ = a.stop_scan().await;
        found
    })
}

/// Looks at the devices heard every `POLL` until `done` is satisfied or `max` has passed.
async fn listen(
    a: &Adapter,
    max: Duration,
    done: impl Fn(&[Found]) -> bool,
) -> io::Result<Vec<Found>> {
    let until = Instant::now() + max;
    loop {
        tokio::time::sleep(POLL).await;
        let found = heard(a).await?;
        if done(&found) || Instant::now() >= until {
            return Ok(found);
        }
    }
}

/// The devices heard so far that advertise FFE0, strongest first.
async fn heard(a: &Adapter) -> io::Result<Vec<Found>> {
    let mut seen = Vec::new();
    for p in a.peripherals().await.map_err(io_err)? {
        let Ok(Some(pr)) = p.properties().await else { continue };
        // macOS gives no address: its id is CoreBluetooth's UUID. Linux's id is BlueZ's path.
        let linux = cfg!(target_os = "linux");
        let id = if linux { pr.address.to_string() } else { p.id().to_string() };
        let name = pr.local_name.or(pr.advertisement_name).unwrap_or_default();
        let random = pr.address_type == Some(AddressType::Random);
        seen.push((name, id, pr.rssi, random, pr.services.contains(&FFE0)));
    }
    Ok(keep(seen, cfg!(target_os = "linux")))
}

/// The words of the lasting failure the window says in its own language (`gui::devices`): the
/// module has FFE1 characteristics, but not one to write and one to notify with, because the
/// Bluetooth library on macOS (btleplug) keeps one characteristic per UUID.
pub const SEPARATE_FFE1: &str = "this module has separate write and notify FFE1 characteristics, \
                                 which this Bluetooth library cannot use yet";

/// The error of a discovery (btleplug's on macOS; Windows' for no FFE1) that gave no FFE1 to write
/// and one to notify with: `services` seen, `ffe0_chars` characteristics in FFE0, `ffe1` of them
/// FFE1. Lasting (`link::lasting`) only when the module itself shows it: FFE1s that cannot be
/// used, or an FFE0 with characteristics and none of them FFE1. No FFE0, or one that came back
/// empty, is the OS's discovery failing (WinRT and CoreBluetooth can give it): passing, the next
/// try may find it all.
pub fn no_ffe1_pair(services: usize, ffe0_chars: usize, ffe1: usize) -> io::Error {
    if ffe1 > 0 {
        return crate::link::unsupported(SEPARATE_FFE1);
    }
    let s = if services == 1 { "" } else { "s" };
    let e = format!("no characteristic FFE1 in service FFE0 ({services} service{s} seen)");
    match ffe0_chars {
        0 => io::Error::new(io::ErrorKind::NotFound, e),
        _ => crate::link::unsupported(e),
    }
}

/// The FFE1 to write to and the one to notify with among the `ffe1` characteristics of FFE0 that
/// btleplug shows (the indices into `ffe1`, and how to write), by `gatt::pick_ffe1`. btleplug
/// keeps one characteristic per UUID, so when there is none the module may well have two FFE1
/// that it hides: any failure with FFE1s is `no_ffe1_pair`'s `SEPARATE_FFE1`, which says so. Only
/// for btleplug; a discovery that shows every FFE1 uses `pick_complete`.
pub fn pick_btleplug(
    services: usize,
    ffe0_chars: usize,
    ffe1: &[gatt::Char],
) -> io::Result<(usize, usize, WriteKind)> {
    gatt::pick_ffe1(ffe1).map_err(|_| no_ffe1_pair(services, ffe0_chars, ffe1.len()))
}

/// The same pick for a discovery that shows every characteristic (the Windows GATT link): what
/// is missing is the module's, so it is said as it is, never as a limit of the library. Like
/// Linux's `att::discover`, a module with no FFE1 characteristic beside others, one with none to
/// write to and one with none to notify with are lasting; an FFE0 that came back empty is the
/// OS's discovery failing and passing (`no_ffe1_pair`).
pub fn pick_complete(
    services: usize,
    ffe0_chars: usize,
    ffe1: &[gatt::Char],
) -> io::Result<(usize, usize, WriteKind)> {
    use crate::link::unsupported;
    gatt::pick_ffe1(ffe1).map_err(|e| match e {
        PickError::NoFfe1 => no_ffe1_pair(services, ffe0_chars, 0),
        PickError::NoWrite => unsupported("discovery: FFE1 has no write property"),
        PickError::NoNotify => unsupported("discovery: FFE1 has no notify property"),
    })
}

/// Connects to `f` with notifications on.
#[cfg(target_os = "linux")]
pub fn open(f: &Found) -> io::Result<Box<dyn Link>> {
    let addr: btleplug::api::BDAddr = f.id.parse().map_err(io::Error::other)?;
    Ok(Box::new(crate::att::AttLink::connect(addr.into_inner(), f.random)?))
}

/// Connects to `f` with notifications on.
#[cfg(windows)]
pub fn open(f: &Found) -> io::Result<Box<dyn Link>> {
    Ok(Box::new(crate::win::WinLink::open(f)?))
}

/// Connects to `f` with notifications on.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn open(f: &Found) -> io::Result<Box<dyn Link>> {
    Ok(Box::new(other::BtLink::open(f)?))
}

/// The link on macOS: btleplug's GATT client.
#[cfg(not(any(target_os = "linux", windows)))]
mod other {
    use super::{FFE0, Found, WriteKind, adapter, gatt, io_err, runtime};
    use crate::frame::Request;
    use crate::link::Link;
    use btleplug::api::bleuuid::uuid_from_u16;
    use btleplug::api::{
        Central, Characteristic, Peripheral as _, ScanFilter, ValueNotification, WriteType,
    };
    use btleplug::platform::{Adapter, Peripheral};
    use futures::{Stream, StreamExt};
    use std::io;
    use std::pin::Pin;
    use std::time::{Duration, Instant};
    use tokio::runtime::Runtime;
    use tokio::time::{sleep, timeout};
    use uuid::Uuid;

    const FFE1: Uuid = uuid_from_u16(0xFFE1);
    /// How long `open` scans for the device before it gives up.
    const FIND: Duration = Duration::from_secs(10);
    /// The longest wait for the connect, and for the discovery (connects took up to 10 s on a
    /// weak link, spec 5).
    const WAIT: Duration = Duration::from_secs(30);

    type Notifications = Pin<Box<dyn Stream<Item = ValueNotification> + Send>>;

    /// A connected BMS. Dropping it disconnects.
    pub struct BtLink {
        p: Peripheral,
        write: Characteristic,
        kind: WriteType,
        rx: Notifications,
        /// Keeps btleplug's manager (and its event tasks) alive while connected.
        _adapter: Adapter,
        /// Last: dropped after everything that may still need it.
        rt: Runtime,
    }

    impl BtLink {
        /// Finds `f` again by a short scan (a peripheral from another runtime must not be used),
        /// connects, discovers, picks FFE1 and enables its notifications. On an error after the
        /// device is found, it is disconnected.
        pub fn open(f: &Found) -> io::Result<BtLink> {
            let rt = runtime()?;
            let (a, p) = rt.block_on(async {
                let a = adapter().await?;
                a.start_scan(ScanFilter { services: vec![FFE0] }).await.map_err(io_err)?;
                let p = find(&a, &f.id).await;
                // Never an error: the device found is the result. Another client may hold
                // BlueZ's discovery or end it, and that says nothing about the scan.
                let _ = a.stop_scan().await;
                Ok::<_, io::Error>((a, p?))
            })?;
            match rt.block_on(setup(&p)) {
                Ok((write, kind, rx)) => Ok(BtLink { p, write, kind, rx, _adapter: a, rt }),
                Err(e) => {
                    let _ = rt.block_on(p.disconnect());
                    Err(e)
                }
            }
        }
    }

    /// Connect, discovery, FFE1 by properties, notifications on.
    async fn setup(p: &Peripheral) -> io::Result<(Characteristic, WriteType, Notifications)> {
        p.connect_with_timeout(WAIT).await.map_err(io_err)?;
        p.discover_services_with_timeout(WAIT).await.map_err(io_err)?;
        let chars = p.characteristics();
        let in_ffe0: Vec<_> = chars.iter().filter(|c| c.service_uuid == FFE0).collect();
        let ffe1: Vec<_> = in_ffe0.iter().copied().filter(|c| c.uuid == FFE1).collect();
        // btleplug shows no handle: the pick answers with indices into `ffe1`.
        let props: Vec<gatt::Char> =
            ffe1.iter().map(|c| gatt::Char { props: c.properties.bits() }).collect();
        // ponytail: btleplug 0.13 keeps one characteristic per UUID (spec 5), so a module with
        // one FFE1 to write and another to notify shows only one of them and fails here. Fix
        // upstream (key characteristics by handle), then this picks both as it stands.
        let services = p.services().len();
        let (write, notify, kind) = super::pick_btleplug(services, in_ffe0.len(), &props)?;
        let kind = match kind {
            WriteKind::WithoutResponse => WriteType::WithoutResponse,
            WriteKind::WithResponse => WriteType::WithResponse,
        };
        let (write, notify) = (ffe1[write], ffe1[notify]);
        // The stream first: nothing that comes after the subscribe is missed.
        let rx = p.notifications().await.map_err(io_err)?;
        p.subscribe(notify).await.map_err(io_err)?;
        Ok((write.clone(), kind, rx))
    }

    /// The peripheral whose id is `id`, once a scan running on `a` has seen it.
    async fn find(a: &Adapter, id: &str) -> io::Result<Peripheral> {
        let until = Instant::now() + FIND;
        while Instant::now() < until {
            let all = a.peripherals().await.map_err(io_err)?;
            if let Some(p) = all.into_iter().find(|p| p.id().to_string() == id) {
                return Ok(p);
            }
            sleep(Duration::from_millis(200)).await;
        }
        let e = format!("the device was not seen in {} s", FIND.as_secs());
        Err(io::Error::new(io::ErrorKind::NotFound, e))
    }

    impl Link for BtLink {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.rt.block_on(self.p.write(&self.write, req.bytes(), self.kind)).map_err(io_err)
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            let lost = || io::Error::new(io::ErrorKind::ConnectionAborted, "link lost");
            match self.rt.block_on(timeout(wait, self.rx.next())) {
                Ok(Some(n)) if n.uuid == FFE1 => Ok(Some(n.value)),
                Ok(Some(_)) => Ok(None),
                Ok(None) => Err(lost()),
                // The stream does not end on a disconnect: ask. No answer in 1 s counts as lost;
                // an error from the backend does not.
                Err(_) => {
                    let ask = timeout(Duration::from_secs(1), self.p.is_connected());
                    match self.rt.block_on(ask) {
                        Ok(Ok(false)) | Err(_) => Err(lost()),
                        Ok(_) => Ok(None),
                    }
                }
            }
        }
    }

    impl Drop for BtLink {
        fn drop(&mut self) {
            let _ = self.rt.block_on(self.p.disconnect());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, rssi: Option<i16>, ffe0: bool) -> Seen {
        (name.into(), format!("id-{name}"), rssi, false, ffe0)
    }

    #[test]
    fn the_radio_is_refused_only_while_the_variable_holds_something() {
        assert!(allowed(None).is_ok());
        assert!(allowed(Some("".into())).is_ok());
        let e = allowed(Some("1".into())).unwrap_err();
        assert!(crate::link::lasting(&e), "it must not be tried again");
        assert!(e.to_string().contains(NO_BLUETOOTH));
    }

    #[test]
    fn found_sorted_by_rssi_and_ffe0_only() {
        let v = vec![
            seen("weak", Some(-85), true),
            seen("other", Some(-40), false),
            seen("cached", None, true),
            seen("near", Some(-60), true),
        ];
        let names: Vec<String> = keep(v, false).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["near", "weak", "cached"]);
        let one = keep(vec![("JK".into(), "id-1".into(), Some(-70), true, true)], false);
        let want = Found { name: "JK".into(), id: "id-1".into(), rssi: Some(-70), random: true };
        assert_eq!(one, [want]);
    }

    /// What a discovery without an FFE1 pair says is lasting only when the module itself shows it:
    /// FFE1s that cannot be used, or an FFE0 with characteristics and no FFE1. No FFE0, or one that
    /// came back empty, is the OS's discovery failing (btleplug's Windows and CoreBluetooth
    /// backends do both): passing, the next try may find it all.
    #[test]
    fn a_missing_ffe1_is_lasting_only_when_the_module_shows_it() {
        use crate::link::lasting;
        for (services, ffe0_chars) in [(0, 0), (4, 0)] {
            let e = no_ffe1_pair(services, ffe0_chars, 0);
            assert!(!lasting(&e), "{services} services, none in FFE0: {e}");
            let want = format!("no characteristic FFE1 in service FFE0 ({services} services seen)");
            assert_eq!(e.to_string(), want);
        }
        let e = no_ffe1_pair(4, 2, 0);
        assert!(lasting(&e) && e.to_string().contains("no characteristic FFE1"), "{e}");
        // One service (Windows asks for FFE0 only): said in the singular.
        let e = no_ffe1_pair(1, 0, 0);
        assert_eq!(e.to_string(), "no characteristic FFE1 in service FFE0 (1 service seen)");
        // FFE1 is there but only one of write and notify is (btleplug keeps one per UUID).
        let e = no_ffe1_pair(4, 1, 1);
        assert!(lasting(&e) && e.to_string() == SEPARATE_FFE1, "{e}");
        assert!(!SEPARATE_FFE1.contains("btleplug"), "the user reads it");
    }

    /// btleplug's pick: its failures say what `no_ffe1_pair` says. The OS's discovery with no FFE0
    /// or an empty one is passing, a module that shows it cannot be used is lasting; a pair is a
    /// pair. With FFE1s but no pair the words are that btleplug cannot use separate ones.
    #[test]
    fn a_btleplug_pick_that_fails_is_lasting_only_when_the_module_shows_it() {
        use crate::gatt::{Char, WriteKind::WithoutResponse};
        use crate::link::lasting;
        let chars = |props: &[u8]| props.iter().map(|&props| Char { props }).collect::<Vec<_>>();
        // The new module (two FFE1) and the old / bench one (one): the same pair everywhere.
        assert_eq!(pick_btleplug(4, 2, &chars(&[0x0c, 0x12])).unwrap(), (0, 1, WithoutResponse));
        assert_eq!(pick_btleplug(4, 3, &chars(&[0x1c])).unwrap(), (0, 0, WithoutResponse));
        // No FFE1: passing when FFE0 shows nothing (the OS), lasting when it shows others.
        let e = pick_btleplug(4, 0, &[]).unwrap_err();
        assert!(!lasting(&e) && e.kind() == io::ErrorKind::NotFound, "{e}");
        let e = pick_btleplug(4, 3, &[]).unwrap_err();
        assert!(lasting(&e) && e.to_string().contains("no characteristic FFE1"), "{e}");
        // FFE1s with none to write or none to notify with: lasting, said as the library's limit.
        for props in [&[0x04][..], &[0x10], &[0x0c, 0x0c], &[0x02]] {
            let e = pick_btleplug(4, props.len() + 1, &chars(props)).unwrap_err();
            assert!(lasting(&e) && e.to_string() == SEPARATE_FFE1, "{props:02X?}: {e}");
        }
    }

    /// The pick for a discovery that shows every FFE1: the same pairs, and what is missing is said
    /// as the module's, never as the library's limit.
    #[test]
    fn a_complete_pick_says_what_the_module_lacks() {
        use crate::gatt::{Char, WriteKind::WithoutResponse};
        use crate::link::lasting;
        let chars = |props: &[u8]| props.iter().map(|&props| Char { props }).collect::<Vec<_>>();
        assert_eq!(pick_complete(4, 2, &chars(&[0x0c, 0x12])).unwrap(), (0, 1, WithoutResponse));
        assert_eq!(pick_complete(4, 3, &chars(&[0x14])).unwrap(), (0, 0, WithoutResponse));
        // Write-only (any write kind): nothing to notify with; read-only or notify-only: nothing
        // to write to (the write is checked first). Lasting, and not SEPARATE_FFE1.
        let cases = [
            (&[0x04][..], "FFE1 has no notify property"),
            (&[0x0c, 0x0c], "FFE1 has no notify property"),
            (&[0x10], "FFE1 has no write property"),
            (&[0x02], "FFE1 has no write property"),
        ];
        for (props, what) in cases {
            let e = pick_complete(4, props.len() + 1, &chars(props)).unwrap_err();
            assert!(lasting(&e) && e.to_string().contains(what), "{props:02X?}: {e}");
            assert!(e.to_string() != SEPARATE_FFE1 && !e.to_string().contains("library"), "{e}");
        }
        // No FFE1: as for btleplug, passing when FFE0 shows nothing, lasting beside others.
        let e = pick_complete(4, 0, &[]).unwrap_err();
        assert!(!lasting(&e) && e.kind() == io::ErrorKind::NotFound, "{e}");
        let e = pick_complete(4, 3, &[]).unwrap_err();
        assert!(lasting(&e) && e.to_string().contains("no characteristic FFE1"), "{e}");
    }

    #[test]
    fn no_rssi_dropped_when_required() {
        // BlueZ also lists the devices it remembers; those not heard in this scan have no RSSI.
        let v = vec![seen("cached", None, true), seen("near", Some(-60), true)];
        let names = |f: Vec<Found>| f.into_iter().map(|f| f.name).collect::<Vec<_>>();
        assert_eq!(names(keep(v.clone(), true)), ["near"]);
        assert_eq!(names(keep(v, false)), ["near", "cached"]);
    }
}
