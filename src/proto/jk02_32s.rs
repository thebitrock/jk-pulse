//! JK02_32S: the BMSes with 32 cells, firmware 11 and newer. Its map is the program's own, so a
//! frame passes byte for byte as it is.
//!
//! Which fields are reported is not written yet: none.

use crate::fields::Field;
use crate::frame::Frame;

/// See `Protocol::translate`.
pub fn translate(raw: Frame) -> Option<Frame> {
    Some(raw)
}

/// See `Protocol::reports`. `firmware` is the major number of the version: what this protocol
/// sends grew with it.
pub fn reports(_f: &Field, _frame: &[u8; 300], _firmware: u32) -> bool {
    false
}
