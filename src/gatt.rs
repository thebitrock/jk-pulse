//! The FFE1 pick every transport shares, as a pure function: Linux's own ATT client (`att.rs`),
//! btleplug (`bt.rs`) and the Windows GATT link. The module has one FFE1 that does both (the old
//! module, props 0x1c; the bench module, 0x14) or two, one to write and one to notify with (the
//! new module: 0x0c at handle 0x03, 0x12 at 0x05). The caller lists the FFE1 characteristics of
//! service FFE0 in the order it found them, with their properties as ATT's bits, and gets indices
//! back, so a handle plays no part (btleplug has none to show).

/// ATT / GATT property bits (write without response, write, notify). Read (0x02) and indicate
/// (0x20) are never used: the link writes the CCCD with 0x0001 and takes notifications only.
pub const WRITE_NO_RSP: u8 = 0x04;
pub const WRITE: u8 = 0x08;
pub const NOTIFY: u8 = 0x10;

/// One FFE1 characteristic, as far as the pick cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Char {
    /// ATT property bits.
    pub props: u8,
}

/// How to write a request: a command needs no answer, a request waits for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteKind {
    WithoutResponse,
    WithResponse,
}

/// Why no pair was found. The order is the order of the checks: no FFE1 at all, then none to
/// write to, then none to notify with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickError {
    NoFfe1,
    NoWrite,
    NoNotify,
}

/// The FFE1 to write to and the one to notify with: their indices in `chars` and how to write.
/// The writer is the first that writes without response, else the first that writes with it
/// (a command needs no answer); the notifier is the first that notifies. The same characteristic
/// may be both.
pub fn pick_ffe1(chars: &[Char]) -> Result<(usize, usize, WriteKind), PickError> {
    let first = |bit: u8| chars.iter().position(|c| c.props & bit != 0);
    if chars.is_empty() {
        return Err(PickError::NoFfe1);
    }
    let (write, kind) = match (first(WRITE_NO_RSP), first(WRITE)) {
        (Some(i), _) => (i, WriteKind::WithoutResponse),
        (None, Some(i)) => (i, WriteKind::WithResponse),
        (None, None) => return Err(PickError::NoWrite),
    };
    let notify = first(NOTIFY).ok_or(PickError::NoNotify)?;
    Ok((write, notify, kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use WriteKind::{WithResponse, WithoutResponse};

    fn chars(props: &[u8]) -> Vec<Char> {
        props.iter().map(|&props| Char { props }).collect()
    }

    fn pick(props: &[u8]) -> Result<(usize, usize, WriteKind), PickError> {
        pick_ffe1(&chars(props))
    }

    #[test]
    fn the_old_module_has_one_ffe1_that_does_both() {
        // FFE1 at handle 0x12: write without response + write + notify.
        assert_eq!(pick(&[0x1c]), Ok((0, 0, WithoutResponse)));
    }

    #[test]
    fn the_new_module_writes_to_one_and_notifies_on_the_other() {
        // FFE1 at 0x03: write without response + write; FFE1 at 0x05: read + notify.
        assert_eq!(pick(&[0x0c, 0x12]), Ok((0, 1, WithoutResponse)));
        // The order they were found in does not matter.
        assert_eq!(pick(&[0x12, 0x0c]), Ok((1, 0, WithoutResponse)));
    }

    #[test]
    fn the_bench_module_has_one_ffe1_that_does_both() {
        // Write without response + notify (FFE2 and FFE3 are not FFE1: not listed).
        assert_eq!(pick(&[0x14]), Ok((0, 0, WithoutResponse)));
    }

    #[test]
    fn a_write_command_is_preferred_to_a_write_request() {
        assert_eq!(pick(&[0x18]), Ok((0, 0, WithResponse)));
        // Notifier first with a write request, a command-only characteristic after it.
        assert_eq!(pick(&[0x18, 0x04]), Ok((1, 0, WithoutResponse)));
        // Both writes on one characteristic: the command.
        assert_eq!(pick(&[0x1c, 0x0c]), Ok((0, 0, WithoutResponse)));
    }

    #[test]
    fn what_cannot_be_used_is_said() {
        assert_eq!(pick(&[]), Err(PickError::NoFfe1));
        // Write only (both write kinds), notify only: one direction of the two missing.
        assert_eq!(pick(&[0x04]), Err(PickError::NoNotify));
        assert_eq!(pick(&[0x08]), Err(PickError::NoNotify));
        assert_eq!(pick(&[0x0c, 0x0c]), Err(PickError::NoNotify));
        assert_eq!(pick(&[0x10]), Err(PickError::NoWrite));
        assert_eq!(pick(&[0x12, 0x10]), Err(PickError::NoWrite));
        // Neither: the write is what is said first.
        assert_eq!(pick(&[0x02]), Err(PickError::NoWrite));
    }

    #[test]
    fn read_and_indicate_are_not_notify() {
        assert_eq!(pick(&[0x0c, 0x22]), Err(PickError::NoNotify));
        assert_eq!(pick(&[0x22]), Err(PickError::NoWrite));
        // Other bits beside the three used are ignored.
        assert_eq!(pick(&[0xff]), Ok((0, 0, WithoutResponse)));
    }
}
