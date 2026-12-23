//! JK02_24S: the BMSes with 24 cells, firmware 7 to 10.
//!
//! Not written yet: no frame can be read, no field is reported.

use crate::fields::Field;
use crate::frame::Frame;

/// See `Protocol::translate`.
pub fn translate(_raw: Frame) -> Option<Frame> {
    None
}

/// See `Protocol::reports`.
pub fn reports(_f: &Field, _frame: &[u8; 300]) -> bool {
    false
}
