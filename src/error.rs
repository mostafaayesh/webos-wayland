/// Error types for the crate.
use std::fmt;

use wayland_client::backend::WaylandError;
use wayland_client::globals::{BindError, GlobalError};
use wayland_client::{ConnectError, DispatchError};

/// Errors returned by `webos-wayland`.
#[derive(Debug)]
pub enum Error {
    /// Could not connect to the Wayland compositor.
    Connect(ConnectError),
    /// Could not initialize the registry / global list.
    Global(GlobalError),
    /// A required webOS global is not advertised by the compositor.
    MissingGlobal(&'static str),
    /// A required global is advertised at an unsupported version.
    Bind {
        /// Wayland interface name that failed to bind.
        interface: &'static str,
        /// Underlying bind error.
        source: BindError,
    },
    /// The event queue could not dispatch an event.
    Dispatch(DispatchError),
    /// A Wayland backend error occurred while reading or flushing.
    Wayland(WaylandError),
    /// Invalid user input, such as an embedded NUL or an empty app id.
    InvalidInput(&'static str),
    /// A required environment variable is missing or empty.
    MissingEnv(&'static str),
    /// EGL/GLES initialization or runtime failure.
    Egl(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "failed to connect to Wayland: {e}"),
            Self::Global(e) => write!(f, "failed to initialize Wayland registry: {e}"),
            Self::MissingGlobal(name) => {
                write!(f, "required Wayland global is not available: {name}")
            }
            Self::Bind { interface, source } => {
                write!(f, "failed to bind Wayland global {interface}: {source}")
            }
            Self::Dispatch(e) => write!(f, "failed to dispatch Wayland events: {e}"),
            Self::Wayland(e) => write!(f, "Wayland backend error: {e}"),
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::MissingEnv(name) => write!(f, "required environment variable {name} is not set"),
            Self::Egl(msg) => write!(f, "EGL error: {msg}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Connect(e) => Some(e),
            Self::Global(e) => Some(e),
            Self::Bind { source, .. } => Some(source),
            Self::Dispatch(e) => Some(e),
            Self::Wayland(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ConnectError> for Error {
    fn from(e: ConnectError) -> Self {
        Self::Connect(e)
    }
}

impl From<GlobalError> for Error {
    fn from(e: GlobalError) -> Self {
        Self::Global(e)
    }
}

impl From<DispatchError> for Error {
    fn from(e: DispatchError) -> Self {
        Self::Dispatch(e)
    }
}

impl From<WaylandError> for Error {
    fn from(e: WaylandError) -> Self {
        Self::Wayland(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_display_and_source() {
        let e = Error::MissingGlobal("wl_webos_shell");
        assert_eq!(
            e.to_string(),
            "required Wayland global is not available: wl_webos_shell"
        );
        assert!(std::error::Error::source(&e).is_none());

        let e = Error::Bind {
            interface: "wl_shell",
            source: BindError::NotPresent,
        };
        assert!(e.to_string().contains("wl_shell"));
        assert!(std::error::Error::source(&e).is_some());

        let e = Error::MissingEnv("APPID");
        assert_eq!(
            e.to_string(),
            "required environment variable APPID is not set"
        );

        let e = Error::Egl("no config".into());
        assert_eq!(e.to_string(), "EGL error: no config");
    }
}
