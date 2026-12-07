//! A small player on the desktop, behind all windows, docked to ROCI's overlay if that's there.
//!
//! Only Windows has it so far: `win32` runs it, and `paint` draws it. The corner it goes in is
//! here for every system, as it's saved with the other settings.

#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod win32;

use serde::{Deserialize, Serialize};

#[cfg(windows)]
pub use win32::{Action, Content, HOTKEY, Mark, Now, Panel};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}
