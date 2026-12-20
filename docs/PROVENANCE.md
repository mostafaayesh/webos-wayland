# Vendored protocols

The XML files in `protocols/` are browser/webOS Wayland protocol extensions
generated from LG's own protocol definitions as shipped by
[SDL-webOS](https://github.com/webosbrew/SDL-webOS). They are vendored so a
crate build and consumers do not need a webOS NDK or network access.

| File | Protocol | Interfaces |
| --- | --- | --- |
| `webos-shell.xml` | `webos_shell` | `wl_webos_shell`, `wl_webos_shell_surface` |
| `webos-foreign.xml` | `webos_foreign` | `wl_webos_foreign`, `wl_webos_exported`, `wl_webos_imported` |
| `webos-input-manager.xml` | `webos_input_manager` | `wl_webos_input_manager`, `wl_webos_seat`, `wl_webos_gyroscope`, `wl_webos_accelerometer` |
| `starfish.xml` | `starfish` | `wl_starfish_pointer`, `wl_starfish_output` |
| `text.xml` | `text` | `text_model_factory`, `text_model` |

## Source

- Repository: https://github.com/webosbrew/SDL-webOS
- Commit: `195cc1c52835e9189e13c90b768caeffb0ca9350` (branch `webOS-2.30.x`)
- Path: `wayland-protocols/`
- License: zlib (SDL-webOS's `LICENSE.txt`, Copyright (C) 1997-2025 Sam Lantinga).
  The XML files are copied verbatim with one mechanical, description-only fix:
  XML `&quot;` entity references (5 occurrences across `webos-shell.xml`,
  `webos-foreign.xml`, `webos-input-manager.xml`) were replaced with literal
  `"` characters. `wayland-scanner` 0.31.11 ignores `GeneralRef` tokens inside
  `<description>` text and panics on them; literal quotes are valid XML text
  and do not change any wire interfaces.

The `webos_shell`, `webos_foreign`, `webos-input-manager`, `starfish` and
`text` protocols are LG webOS platform interfaces; they are not part of the
standard `wayland-protocols` collection. Code generation uses the standalone
[`wayland-scanner`](https://crates.io/crates/wayland-scanner) crate, so no C
scanner or generated C headers are needed.
