//! Generated client bindings for the vendored LG webOS Wayland protocols.
//!
//! Each submodule corresponds to one XML file under `protocols/` (see
//! `docs/PROVENANCE.md`). The modules expose the raw `wayland-client` proxy
//! types and event enums; higher-level wrappers live in the crate root.

/// Client bindings for `protocols/webos-shell.xml` (`wl_webos_shell`,
/// `wl_webos_shell_surface`).
#[allow(missing_docs)]
pub mod webos_shell {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/webos-shell.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/webos-shell.xml");
}

/// Client bindings for `protocols/webos-foreign.xml` (`wl_webos_foreign`,
/// `wl_webos_exported`, `wl_webos_imported`).
#[allow(missing_docs)]
pub mod webos_foreign {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/webos-foreign.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/webos-foreign.xml");
}

/// Client bindings for `protocols/webos-input-manager.xml`
/// (`wl_webos_input_manager`, `wl_webos_seat`, `wl_webos_gyroscope`,
/// `wl_webos_accelerometer`).
#[allow(missing_docs)]
pub mod webos_input_manager {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/webos-input-manager.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/webos-input-manager.xml");
}

/// Client bindings for `protocols/starfish.xml` (`wl_starfish_pointer`,
/// `wl_starfish_output`).
#[allow(missing_docs)]
pub mod starfish {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/starfish.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/starfish.xml");
}

/// Client bindings for `protocols/text.xml` (`text_model_factory`,
/// `text_model`).
#[allow(missing_docs)]
pub mod text {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/text.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/text.xml");
}

#[cfg(test)]
mod tests {
    use wayland_backend::protocol::Interface;

    fn assert_interface(interface: &Interface, name: &str) {
        assert_eq!(interface.name, name);
        assert_eq!(interface.version, 1);
    }

    #[test]
    fn generated_interfaces_match_vendored_protocols() {
        use super::*;

        assert_interface(
            &webos_shell::__interfaces::WL_WEBOS_SHELL_INTERFACE,
            "wl_webos_shell",
        );
        assert_interface(
            &webos_shell::__interfaces::WL_WEBOS_SHELL_SURFACE_INTERFACE,
            "wl_webos_shell_surface",
        );
        assert_interface(
            &webos_foreign::__interfaces::WL_WEBOS_FOREIGN_INTERFACE,
            "wl_webos_foreign",
        );
        assert_interface(
            &webos_foreign::__interfaces::WL_WEBOS_EXPORTED_INTERFACE,
            "wl_webos_exported",
        );
        assert_interface(
            &webos_foreign::__interfaces::WL_WEBOS_IMPORTED_INTERFACE,
            "wl_webos_imported",
        );
        assert_interface(
            &webos_input_manager::__interfaces::WL_WEBOS_INPUT_MANAGER_INTERFACE,
            "wl_webos_input_manager",
        );
        assert_interface(
            &webos_input_manager::__interfaces::WL_WEBOS_SEAT_INTERFACE,
            "wl_webos_seat",
        );
        assert_interface(
            &webos_input_manager::__interfaces::WL_WEBOS_GYROSCOPE_INTERFACE,
            "wl_webos_gyroscope",
        );
        assert_interface(
            &webos_input_manager::__interfaces::WL_WEBOS_ACCELEROMETER_INTERFACE,
            "wl_webos_accelerometer",
        );
        assert_interface(
            &starfish::__interfaces::WL_STARFISH_POINTER_INTERFACE,
            "wl_starfish_pointer",
        );
        assert_interface(
            &starfish::__interfaces::WL_STARFISH_OUTPUT_INTERFACE,
            "wl_starfish_output",
        );
        assert_interface(
            &text::__interfaces::TEXT_MODEL_FACTORY_INTERFACE,
            "text_model_factory",
        );
        assert_interface(&text::__interfaces::TEXT_MODEL_INTERFACE, "text_model");
    }
}
