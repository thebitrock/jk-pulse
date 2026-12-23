//! JK04: the active balancers (JK-B2A16S, JK-B5A24S), whose values are floats.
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
