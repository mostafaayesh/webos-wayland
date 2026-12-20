# webos-wayland

Native LG webOS Wayland client library for Rust — built for webOS TVs without
SDL.

The crate talks directly to the TV compositor over Wayland (`libwayland-client`
loaded at runtime, no link-time dependency) and exposes the webOS-specific
protocols as a reusable, app-agnostic Rust API:

- **Shell windows** — `wl_webos_shell_surface` appId registration, window type,
  key/access policies, fullscreen state and close/state/exposed events.
- **EGL + GLES** — an EGL window context over a `wl_egl_window` (Mesa/Mali,
  ready for GLES2+ rendering), with EGL version/extensions and surface size
  queries.
- **Display info** — `wl_output` modes (resolution, refresh, current/preferred),
  scale and name, plus frame-callback pacing (`request_frame` /
  `take_frames_done`).
- **Exported windows** — `wl_webos_foreign` export of a window surface; the
  compositor's window id is what Starfish's `vp_create_window` consumes for
  hardware video.
- **Remote input** — `wl_seat` keyboard events decoded into webOS remote keys
  (`RemoteKey`, evdev codes), drained with `Connection::take_key_events`.
- **On-screen keyboard** — `text_model` input panel show/hide, focus, commit and
  pre-edit text, and keysym events (`Connection::create_text_input`,
  `Connection::take_text_events`).
- **Magic Remote pointer** — `wl_pointer` enter/leave/motion/button/axis events
  drained with `Connection::take_pointer_events`, plus the webOS cursor controls
  (`wl_webos_input_manager` cursor visibility, `wl_starfish_pointer` standby
  timer and cursor position) bound lazily and optional on other hosts.
- Planned in later milestones: lifecycle hooks.

The crate is app-agnostic; the first consumer is
[Nuvio](https://github.com/mostafaayesh/nuvio-rs).

## Status

Milestones M0–M2 (crate scaffolding, vendored protocol bindings, Wayland
connection, webOS shell window, EGL/GLES context, remote input via `wl_seat`
keyboard) and M4 (exported window id via `wl_webos_foreign`). The `clear`
example covers M1, `probe` reports the TV's outputs, EGL/GL extensions and
frame pacing, `keys` prints remote key presses, and `exported` requests a
video-object window id, `osk` shows the on-screen keyboard and prints the text
it produces, and `pointer` prints Magic Remote pointer events. Their on-TV runs
are the remaining verification.

CI runs host checks on `ubuntu-latest` and cross-builds the examples for
`armv7-unknown-linux-gnueabi` with the webOS NDK on `ubuntu-24.04-arm`.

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
APPID=com.example.probe ./probe --seconds 5
APPID=com.example.probe ./probe --width 3840 --height 2160 --seconds 5
APPID=com.example.exported ./exported --seconds 5
APPID=com.example.osk ./osk --seconds 30
```

`exported` creates a fullscreen window, exports it as a video object with
`wl_webos_foreign` and prints the window id assigned by the compositor.

`probe` prints the compositor's `wl_output` modes, the EGL/GL strings, whether
HDR colorspace extensions are offered, the real EGL surface size and the
presentation pacing measured from frame callbacks (`--free-run` measures
without frame callbacks instead).

`keys` creates a fullscreen window so the seat gives it keyboard focus, then
prints each remote key press and release (`key=Up raw=103 pressed=true t=1234`)
for `--seconds` (default 10):

```sh
APPID=com.example.keys ./keys --seconds 30
```

`osk` creates a fullscreen window, shows the on-screen keyboard for `--seconds`
(default 15), prints the commit, pre-edit and panel-state events it receives,
and hides the keyboard at the end. Remote key presses are printed too, so OK on
the keyboard can be checked:

```sh
APPID=com.example.osk ./osk --seconds 30
```

`pointer` creates a fullscreen window and prints `wl_pointer` enter, leave,
motion, button and axis events, plus remote key presses, for `--seconds`
(default 15). It also reports whether `wl_webos_input_manager` and
`wl_starfish_pointer` are advertised and, if so, requests the cursor
visibility and the Magic Remote standby timer:

```sh
APPID=com.example.pointer ./pointer --seconds 30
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
