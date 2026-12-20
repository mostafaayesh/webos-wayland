//! Native LG webOS Wayland client library.
//!
//! Connect to the compositor, create a `wl_webos_shell_surface` window, and
//! render into it with EGL/GLES (or any other Wayland-capable renderer).
//!
//! ```
//! use webos_wayland::WindowOptions;
//!
//! let options = WindowOptions::new("com.example.app").title("Example");
//! assert_eq!(options.app_id(), "com.example.app");
//! ```
//!
//! On a TV, read the app id from `APPID`:
//!
//! ```
//! use webos_wayland::WindowOptions;
//!
//! let options = WindowOptions::new("com.example.app").fullscreen(true);
//! assert!(options.app_id().starts_with("com.example."));
//! ```

#![warn(missing_docs)]
#![forbid(unsafe_op_in_unsafe_fn)]

mod connection;
mod error;
mod exported_window;
mod input;
mod output;
mod pointer;
pub mod protocols;
mod text_input;
mod window;

#[cfg(feature = "gl")]
pub mod gl;

pub use connection::Connection;
pub use error::Error;
pub use exported_window::{ExportedType, ExportedWindow};
#[cfg(feature = "gl")]
pub use gl::GlContext;
pub use input::{KeyEvent, KeyState, RemoteKey};
pub use output::{OutputInfo, OutputMode};
pub use pointer::{PointerAxis, PointerButtonState, PointerEvent};
pub use text_input::{InputPanelState, TextEvent, TextInput};
pub use window::{
    Rect, Window, WindowEvent, WindowOptions, WindowState, STATE_FULLSCREEN, STATE_MAXIMIZED,
    STATE_MINIMIZED,
};
