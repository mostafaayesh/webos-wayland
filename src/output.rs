//! Compositor outputs: advertised modes, refresh rate and scale.
//!
//! The `wl_output` global publishes the display configuration the compositor
//! is running (for example `1920x1080 @ 60 Hz`), which is the resolution a
//! webOS shell surface is composed in. It is not necessarily the panel's
//! native resolution.

/// One mode advertised by a `wl_output`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputMode {
    /// Width in hardware units (pixels).
    pub width: i32,
    /// Height in hardware units (pixels).
    pub height: i32,
    /// Vertical refresh rate in millihertz (60000 = 60 Hz).
    pub refresh_mhz: i32,
    /// This is the mode currently in use.
    pub current: bool,
    /// This is the preferred mode of the output.
    pub preferred: bool,
}

impl OutputMode {
    /// Vertical refresh rate in hertz (for example `60.0` or `119.88`).
    pub fn refresh_hz(&self) -> f64 {
        f64::from(self.refresh_mhz) / 1000.0
    }
}

/// A compositor output (`wl_output`), built from its Wayland events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputInfo {
    /// Wayland registry name of the global (stable for the compositor run).
    pub registry_name: u32,
    /// Logical output name (`wl_output.name`, protocol version 4+).
    pub name: String,
    /// Human-readable description (`wl_output.description`, version 4+).
    pub description: String,
    /// Manufacturer string from `wl_output.geometry`.
    pub make: String,
    /// Model string from `wl_output.geometry`.
    pub model: String,
    /// Physical width in millimetres.
    pub physical_width_mm: i32,
    /// Physical height in millimetres.
    pub physical_height_mm: i32,
    /// Buffer scale factor of the output.
    pub scale: i32,
    /// All modes advertised by this output.
    pub modes: Vec<OutputMode>,
}

impl OutputInfo {
    pub(crate) fn new(registry_name: u32) -> Self {
        Self {
            registry_name,
            ..Self::default()
        }
    }

    /// The mode flagged `current` by the compositor.
    pub fn current_mode(&self) -> Option<OutputMode> {
        self.modes.iter().copied().find(|mode| mode.current)
    }

    /// The mode flagged `preferred` by the compositor.
    pub fn preferred_mode(&self) -> Option<OutputMode> {
        self.modes.iter().copied().find(|mode| mode.preferred)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_hz_conversion() {
        let mode = OutputMode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60000,
            current: true,
            preferred: false,
        };
        assert_eq!(mode.refresh_hz(), 60.0);
        let mode = OutputMode {
            refresh_mhz: 119_880,
            ..mode
        };
        assert!((mode.refresh_hz() - 119.88).abs() < 1e-9);
    }

    #[test]
    fn current_and_preferred_mode_selection() {
        let mode_a = OutputMode {
            width: 3840,
            height: 2160,
            refresh_mhz: 60000,
            current: false,
            preferred: true,
        };
        let mode_b = OutputMode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60000,
            current: true,
            preferred: false,
        };
        let info = OutputInfo {
            modes: vec![mode_a, mode_b],
            ..OutputInfo::new(7)
        };
        assert_eq!(info.registry_name, 7);
        assert_eq!(info.current_mode(), Some(mode_b));
        assert_eq!(info.preferred_mode(), Some(mode_a));
    }

    #[test]
    fn no_modes_yet() {
        let info = OutputInfo::new(1);
        assert_eq!(info.current_mode(), None);
        assert_eq!(info.preferred_mode(), None);
    }
}
