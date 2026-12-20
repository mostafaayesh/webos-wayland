//! Exported windows for the hardware video pipeline (`wl_webos_foreign`).
//!
//! An exported window names a region of an app surface that the webOS media
//! pipeline can punch through. The compositor replies with a window id, which
//! Starfish's `vp_create_window` consumes.

use std::sync::{Arc, Mutex, PoisonError};

use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::{Connection as WaylandConnection, QueueHandle};

use crate::connection::State;
use crate::error::Error;
use crate::protocols::webos_foreign::wl_webos_exported::WlWebosExported;
use crate::window::Rect;

/// The kind of content an exported window shows (`wl_webos_foreign` enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportedType {
    /// Decoded video (`video_object`).
    VideoObject,
    /// Subtitle overlay (`subtitle_object`).
    SubtitleObject,
    /// Transparent content that does not need to punch through other windows.
    TransparentObject,
    /// Opaque content that always punches through other windows.
    OpaqueObject,
}

impl ExportedType {
    /// The raw protocol value.
    pub const fn raw(self) -> u32 {
        match self {
            Self::VideoObject => 0,
            Self::SubtitleObject => 1,
            Self::TransparentObject => 2,
            Self::OpaqueObject => 3,
        }
    }
}

impl TryFrom<u32> for ExportedType {
    type Error = Error;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::VideoObject),
            1 => Ok(Self::SubtitleObject),
            2 => Ok(Self::TransparentObject),
            3 => Ok(Self::OpaqueObject),
            _ => Err(Error::InvalidInput("unknown exported type")),
        }
    }
}

/// An exported window on an app surface.
///
/// Created by [`Connection::export_window`](crate::Connection::export_window).
/// Dropping the handle destroys the `wl_webos_exported` object.
pub struct ExportedWindow {
    exported: WlWebosExported,
    compositor: WlCompositor,
    qh: QueueHandle<State>,
    conn: WaylandConnection,
    window_id: Arc<Mutex<Option<String>>>,
}

impl ExportedWindow {
    pub(crate) fn new(
        exported: WlWebosExported,
        compositor: WlCompositor,
        qh: QueueHandle<State>,
        conn: WaylandConnection,
        window_id: Arc<Mutex<Option<String>>>,
    ) -> Self {
        Self {
            exported,
            compositor,
            qh,
            conn,
            window_id,
        }
    }

    /// The compositor-assigned window id, or `None` until `window_id_assigned`
    /// has been dispatched.
    ///
    /// Dispatch the connection (with [`Connection::roundtrip`](crate::Connection::roundtrip),
    /// [`Connection::poll_event`](crate::Connection::poll_event) or
    /// [`Connection::blocking_dispatch`](crate::Connection::blocking_dispatch))
    /// to receive the event.
    pub fn window_id(&self) -> Option<String> {
        self.window_id
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Set a `wl_webos_exported` property from a name and value pair.
    pub fn set_property(&self, name: &str, value: &str) -> Result<(), Error> {
        if name.is_empty() {
            return Err(Error::InvalidInput("property name must not be empty"));
        }
        if name.contains('\0') || value.contains('\0') {
            return Err(Error::InvalidInput("property must not contain NUL"));
        }
        self.exported
            .set_property(name.to_string(), value.to_string());
        self.flush()
    }

    /// Set the source and destination rectangles of the exported window.
    pub fn set_exported_window(&self, source: Rect, destination: Rect) -> Result<(), Error> {
        check_rect(source)?;
        check_rect(destination)?;
        let source_region = self.region(source);
        let destination_region = self.region(destination);
        self.exported
            .set_exported_window(&source_region, &destination_region);
        source_region.destroy();
        destination_region.destroy();
        self.flush()
    }

    /// Set a crop region: `original_input` is cropped to `source`, shown at `destination`.
    pub fn set_crop_region(
        &self,
        original_input: Rect,
        source: Rect,
        destination: Rect,
    ) -> Result<(), Error> {
        check_rect(original_input)?;
        check_rect(source)?;
        check_rect(destination)?;
        let original_region = self.region(original_input);
        let source_region = self.region(source);
        let destination_region = self.region(destination);
        self.exported
            .set_crop_region(&original_region, &source_region, &destination_region);
        original_region.destroy();
        source_region.destroy();
        destination_region.destroy();
        self.flush()
    }

    fn region(&self, rect: Rect) -> WlRegion {
        let region = self.compositor.create_region(&self.qh, ());
        region.add(rect.x, rect.y, rect.width, rect.height);
        region
    }

    fn flush(&self) -> Result<(), Error> {
        self.conn.flush().map_err(Error::Wayland)
    }
}

impl Drop for ExportedWindow {
    fn drop(&mut self) {
        self.exported.destroy();
        let _ = self.conn.flush();
    }
}

fn check_rect(rect: Rect) -> Result<(), Error> {
    if rect.width < 0 || rect.height < 0 {
        return Err(Error::InvalidInput("region size must not be negative"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_type_raw_values_roundtrip() {
        for (kind, raw) in [
            (ExportedType::VideoObject, 0),
            (ExportedType::SubtitleObject, 1),
            (ExportedType::TransparentObject, 2),
            (ExportedType::OpaqueObject, 3),
        ] {
            assert_eq!(kind.raw(), raw);
            assert_eq!(ExportedType::try_from(raw).unwrap(), kind);
        }
        assert!(matches!(
            ExportedType::try_from(4),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn region_rects_must_not_be_negative() {
        let ok = Rect {
            x: -10,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert!(check_rect(ok).is_ok());
        let negative = Rect {
            x: 0,
            y: 0,
            width: -1,
            height: 10,
        };
        assert!(matches!(check_rect(negative), Err(Error::InvalidInput(_))));
    }
}
