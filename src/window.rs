//! webOS shell window and options.

use std::cell::Cell;
use std::fmt;

use wayland_client::protocol::wl_shell_surface::{FullscreenMethod, WlShellSurface};
use wayland_client::protocol::wl_surface::WlSurface;
#[cfg(feature = "gl")]
use wayland_client::Proxy;

use crate::error::Error;
use crate::protocols::webos_shell::wl_webos_shell_surface::WlWebosShellSurface;

/// Raw state values used by `wl_webos_shell_surface`.
const STATE_DEFAULT: u32 = 0;
/// The surface is minimized.
pub const STATE_MINIMIZED: u32 = 1;
/// The surface is maximized.
pub const STATE_MAXIMIZED: u32 = 2;
/// The surface is fullscreen.
pub const STATE_FULLSCREEN: u32 = 3;

const WINDOW_TYPE_PREFIX: &str = "_WEBOS_WINDOW_TYPE_";

/// A parsed `wl_webos_shell_surface` state value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    /// Windowed / default state.
    Default,
    /// Minimized (backgrounded).
    Minimized,
    /// Maximized.
    Maximized,
    /// Fullscreen (foreground).
    Fullscreen,
    /// A state value not defined by the protocol version we target.
    Unknown(u32),
}

impl WindowState {
    /// Parse a raw protocol state value.
    pub const fn from_raw(value: u32) -> Self {
        match value {
            0 => Self::Default,
            1 => Self::Minimized,
            2 => Self::Maximized,
            3 => Self::Fullscreen,
            other => Self::Unknown(other),
        }
    }

    /// The raw protocol value.
    pub const fn as_raw(self) -> u32 {
        match self {
            Self::Default => 0,
            Self::Minimized => 1,
            Self::Maximized => 2,
            Self::Fullscreen => 3,
            Self::Unknown(value) => value,
        }
    }

    /// Whether the surface is currently visible/fullscreen.
    pub const fn is_fullscreen(self) -> bool {
        matches!(self, Self::Fullscreen)
    }

    /// Whether the surface has been backgrounded.
    pub const fn is_minimized(self) -> bool {
        matches!(self, Self::Minimized)
    }
}

impl fmt::Display for WindowState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::Minimized => f.write_str("minimized"),
            Self::Maximized => f.write_str("maximized"),
            Self::Fullscreen => f.write_str("fullscreen"),
            Self::Unknown(v) => write!(f, "unknown({v})"),
        }
    }
}

/// A rectangle in surface coordinates (from `wl_webos_shell_surface::exposed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// X coordinate.
    pub x: i32,
    /// Y coordinate.
    pub y: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

/// A `wl_webos_shell_surface` event surfaced to the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowEvent {
    /// The compositor changed the surface state.
    StateChanged(WindowState),
    /// The surface moved in screen coordinates (windowed mode only).
    PositionChanged {
        /// X position on screen.
        x: i32,
        /// Y position on screen.
        y: i32,
    },
    /// The compositor asks the client to close.
    Close,
    /// Visible areas of the surface changed.
    Exposed(Vec<Rect>),
    /// The state is about to change; the client may prepare.
    StateAboutToChange(WindowState),
}

/// Build a `WindowOptions` for an app id.
#[derive(Debug, Clone)]
pub struct WindowOptions {
    pub(crate) app_id: String,
    pub(crate) title: Option<String>,
    pub(crate) window_type: Option<String>,
    pub(crate) fullscreen: bool,
    pub(crate) properties: Vec<(String, String)>,
}

impl WindowOptions {
    /// Create options for an app id (for example `com.example.app`).
    pub fn new(app_id: impl Into<String>) -> Self {
        Self {
            app_id: app_id.into(),
            title: None,
            window_type: None,
            fullscreen: true,
            properties: Vec::new(),
        }
    }

    /// Read `APPID` from the environment.
    pub fn from_env() -> Result<Self, Error> {
        let app_id = std::env::var("APPID").map_err(|_| Error::MissingEnv("APPID"))?;
        Ok(Self::new(app_id))
    }

    /// The webOS app id.
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// Set the window title (sent as the webOS `title` property).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set the webOS window type, for example `_WEBOS_WINDOW_TYPE_CARD`.
    pub fn window_type(mut self, window_type: impl Into<String>) -> Self {
        self.window_type = Some(window_type.into());
        self
    }

    /// Request fullscreen on creation (default `true`).
    pub fn fullscreen(mut self, fullscreen: bool) -> Self {
        self.fullscreen = fullscreen;
        self
    }

    /// Append an arbitrary `wl_webos_shell_surface` property.
    pub fn property(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.properties.push((name.into(), value.into()));
        self
    }

    /// Validate all strings before they cross the Wayland socket.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.app_id.is_empty() {
            return Err(Error::InvalidInput("app_id must not be empty"));
        }
        if self.app_id.contains('\0') {
            return Err(Error::InvalidInput("app_id must not contain NUL"));
        }
        if let Some(title) = &self.title {
            if title.contains('\0') {
                return Err(Error::InvalidInput("title must not contain NUL"));
            }
        }
        if let Some(window_type) = &self.window_type {
            if !window_type.starts_with(WINDOW_TYPE_PREFIX) {
                return Err(Error::InvalidInput(
                    "window_type must start with _WEBOS_WINDOW_TYPE_",
                ));
            }
            if window_type.contains('\0') {
                return Err(Error::InvalidInput("window_type must not contain NUL"));
            }
        }
        for (name, value) in &self.properties {
            if name.is_empty() {
                return Err(Error::InvalidInput("property name must not be empty"));
            }
            if name.contains('\0') || value.contains('\0') {
                return Err(Error::InvalidInput("property must not contain NUL"));
            }
        }
        Ok(())
    }

    /// Build the property list in the order it should be sent.
    pub(crate) fn properties_to_send(&self) -> Vec<(&str, &str)> {
        let mut props = Vec::with_capacity(self.properties.len() + 3);
        props.push(("appId", self.app_id.as_str()));
        if let Some(window_type) = &self.window_type {
            props.push(("_WEBOS_WINDOW_TYPE", window_type.as_str()));
        }
        for (name, value) in &self.properties {
            props.push((name.as_str(), value.as_str()));
        }
        if let Some(title) = &self.title {
            props.push(("title", title.as_str()));
        }
        props
    }
}

/// A mapped webOS shell window.
///
/// Dropping the window destroys its shell surface and wl_surface. Drop any GL
/// context created for this window first.
pub struct Window {
    pub(crate) surface: WlSurface,
    pub(crate) shell_surface: WlShellSurface,
    pub(crate) webos_shell_surface: WlWebosShellSurface,
    fullscreen: Cell<bool>,
}

impl Window {
    pub(crate) fn new(
        surface: WlSurface,
        shell_surface: WlShellSurface,
        webos_shell_surface: WlWebosShellSurface,
        fullscreen: bool,
    ) -> Self {
        Self {
            surface,
            shell_surface,
            webos_shell_surface,
            fullscreen: Cell::new(fullscreen),
        }
    }

    /// The underlying `wl_surface` role object.
    pub fn wl_surface(&self) -> &WlSurface {
        &self.surface
    }

    /// The legacy `wl_shell_surface` role object.
    pub fn shell_surface(&self) -> &WlShellSurface {
        &self.shell_surface
    }

    /// The webOS `wl_webos_shell_surface` object.
    pub fn webos_shell_surface(&self) -> &WlWebosShellSurface {
        &self.webos_shell_surface
    }

    /// Whether this window was created in fullscreen mode.
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen.get()
    }

    /// Set the title property.
    pub fn set_title(&self, title: &str) -> Result<(), Error> {
        if title.contains('\0') {
            return Err(Error::InvalidInput("title must not contain NUL"));
        }
        self.webos_shell_surface
            .set_property("title".to_string(), title.to_string());
        Ok(())
    }

    /// Set an arbitrary `wl_webos_shell_surface` property.
    pub fn set_property(&self, name: &str, value: &str) -> Result<(), Error> {
        if name.is_empty() {
            return Err(Error::InvalidInput("property name must not be empty"));
        }
        if name.contains('\0') || value.contains('\0') {
            return Err(Error::InvalidInput("property must not contain NUL"));
        }
        self.webos_shell_surface
            .set_property(name.to_string(), value.to_string());
        Ok(())
    }

    /// Request fullscreen (state 3) or default windowed state (state 0).
    pub fn set_fullscreen(&self, fullscreen: bool) {
        if fullscreen {
            self.shell_surface.set_fullscreen(
                FullscreenMethod::try_from(0u32).expect("0 is the default fullscreen method"),
                0,
                None,
            );
            self.webos_shell_surface.set_state(STATE_FULLSCREEN);
        } else {
            self.shell_surface.set_toplevel();
            self.webos_shell_surface.set_state(STATE_DEFAULT);
        }
        self.fullscreen.set(fullscreen);
    }

    #[cfg(feature = "gl")]
    pub(crate) fn surface_ptr(&self) -> *mut std::ffi::c_void {
        self.surface.id().as_ptr().cast()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.surface.destroy();
    }
}

/// Decode the `exposed` event's integer array (x,y,w,h,...,-1).
///
/// The wire array is native-endian 32-bit integers. Parsing stops at the
/// terminating `-1` marker or malformed trailing bytes.
pub(crate) fn decode_exposed_rectangles(bytes: &[u8]) -> Vec<Rect> {
    let mut ints = bytes
        .chunks_exact(4)
        .map(|c| i32::from_ne_bytes([c[0], c[1], c[2], c[3]]));
    let mut rects = Vec::new();
    while let Some(x) = ints.next() {
        if x == -1 {
            break;
        }
        let (Some(y), Some(width), Some(height)) = (ints.next(), ints.next(), ints.next()) else {
            break;
        };
        if width < 0 || height < 0 {
            continue;
        }
        rects.push(Rect {
            x,
            y,
            width,
            height,
        });
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exposed_bytes(values: &[i32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(values.len() * 4);
        for value in values {
            out.extend_from_slice(&value.to_ne_bytes());
        }
        out
    }

    #[test]
    fn window_state_roundtrip() {
        for (raw, state) in [
            (0, WindowState::Default),
            (1, WindowState::Minimized),
            (2, WindowState::Maximized),
            (3, WindowState::Fullscreen),
            (99, WindowState::Unknown(99)),
        ] {
            assert_eq!(WindowState::from_raw(raw), state);
            assert_eq!(state.as_raw(), raw);
        }
        assert!(WindowState::Fullscreen.is_fullscreen());
        assert!(WindowState::Minimized.is_minimized());
        assert_eq!(WindowState::Unknown(7).to_string(), "unknown(7)");
    }

    #[test]
    fn options_defaults_and_builder() {
        let opts = WindowOptions::new("com.example.app")
            .title("Nuvio")
            .window_type("_WEBOS_WINDOW_TYPE_CARD")
            .fullscreen(false)
            .property("_WEBOS_ACCESS_POLICY_KEYS_BACK", "true");
        assert_eq!(opts.app_id(), "com.example.app");
        assert!(opts.validate().is_ok());
        assert!(!opts.fullscreen);
        assert_eq!(
            opts.properties_to_send(),
            vec![
                ("appId", "com.example.app"),
                ("_WEBOS_WINDOW_TYPE", "_WEBOS_WINDOW_TYPE_CARD"),
                ("_WEBOS_ACCESS_POLICY_KEYS_BACK", "true"),
                ("title", "Nuvio"),
            ]
        );
    }

    #[test]
    fn options_reject_bad_input() {
        assert!(matches!(
            WindowOptions::new("").validate(),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            WindowOptions::new("com.app\0x").validate(),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            WindowOptions::new("com.app")
                .window_type("_WEBOS_WINDOW_TYPE_BAD\0")
                .validate(),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            WindowOptions::new("com.app").window_type("CARD").validate(),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            WindowOptions::new("com.app")
                .property("", "true")
                .validate(),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            WindowOptions::new("com.app")
                .property("name", "bad\0")
                .validate(),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn decode_exposed_rectangles_handles_terminator_and_trailing_bytes() {
        let bytes = exposed_bytes(&[10, 20, 100, 200, 0, 0, 10, 10, -1]);
        assert_eq!(
            decode_exposed_rectangles(&bytes),
            vec![
                Rect {
                    x: 10,
                    y: 20,
                    width: 100,
                    height: 200
                },
                Rect {
                    x: 0,
                    y: 0,
                    width: 10,
                    height: 10
                },
            ]
        );
        assert!(decode_exposed_rectangles(&[]).is_empty());
        assert!(decode_exposed_rectangles(&[1, 2, 3, 4]).is_empty());
        assert!(decode_exposed_rectangles(&[1, 2]).is_empty());
    }
}
