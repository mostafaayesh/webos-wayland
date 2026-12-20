# webos-wayland

Native LG webOS Wayland client library for Rust — built for webOS TVs without
SDL.

The crate talks directly to the TV compositor over Wayland (`libwayland-client`
loaded at runtime, no link-time dependency) and exposes the webOS-specific
protocols as a reusable, app-agnostic Rust API:

- **Shell windows** — `wl_webos_shell_surface` appId registration, window type,
  key/access policies, fullscreen state and close/state/exposed events.
- **EGL + GLES** — an EGL window context over a `wl_egl_window` (Mesa/Mali,
  ready for GLES2+ rendering).
- Planned in later milestones: remote input (`wl_seat` with webOS key codes),
  Magic Remote pointer, OSK (`text_model`), exported windows for hardware video
  (`wl_webos_foreign`), and lifecycle hooks.

The crate is app-agnostic; the first consumer is
[Nuvio](https://github.com/mostafaayesh/nuvio-rs).

## Status

Milestone M0–M1 (crate scaffolding, vendored protocol bindings, Wayland
connection, webOS shell window, EGL/GLES context). The `clear` example covers
M1; its on-TV pixel probe is the remaining verification. Input, OSK and exported
windows are planned follow-ups.

## Usage

```rust,no_run
use webos_wayland::{Connection, GlContext, WindowOptions};

fn main() -> Result<(), webos_wayland::Error> {
    let mut conn = Connection::connect()?;
    let window = conn.create_window(WindowOptions::from_env()?)?;
    conn.roundtrip()?;
    // EGL + GLES2 context (requires the default `gl` feature).
    let gl = GlContext::new(&conn, &window, 1920, 1080)?;
    gl.swap_buffers()?;
    // Poll Wayland events without blocking, or block on `next_event()`.
    let _ = conn.poll_event()?;
    Ok(())
}
```

On a TV, `APPID` is set by webOS. On other hosts (or for standalone examples)
pass `WindowOptions::new("com.example.app")`.

### Examples

Examples require a Wayland display and a webOS compositor providing
`wl_webos_shell` and `wl_shell`:

```sh
cargo run --example clear -- --app-id com.example.clear --seconds 10
```

On a TV:

```sh
APPID=com.example.clear ./clear
```

## Protocols and provenance

Protocol XMLs are vendored unmodified under `protocols/` from
[SDL-webOS](https://github.com/webosbrew/SDL-webOS) — see
[`docs/PROVENANCE.md`](docs/PROVENANCE.md) for commit and license details.
Generated bindings live in `webos_wayland::protocols`.

## Design

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for goals, module layout,
milestones and the TV-specific notes (no `xdg-shell`; appId is required for a
window to stay mapped; runtime `dlopen` of `libwayland-client`, EGL and
`libwayland-egl`).

## License

MIT. Vendored protocol XMLs are zlib-licensed (SDL-webOS).
