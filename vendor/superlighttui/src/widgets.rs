use crate::clock::{SystemTime, UNIX_EPOCH};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use crate::Style;
use crate::context::Response;

#[doc = " Bare function-pointer validator, the shape taken by the positional"]
#[doc = " `FormState::validate` API (removed in 0.26)."]
pub type FormValidator = fn(&str) -> Result<(), String>;
type TextInputValidator = Box<dyn Fn(&str) -> Result<(), String>>;

pub mod validators;

mod collections;
mod commanding;
mod display;
mod feedback;
mod layout;
mod overlay;
mod rich;
mod runtime;
mod selection;
mod text_input;

pub use collections::*;
pub use commanding::*;
pub use display::*;
pub use feedback::*;
pub use layout::*;
pub use overlay::*;
pub use rich::*;
pub use runtime::*;
pub use selection::*;
pub use text_input::*;

#[cfg(test)]
mod tests;
