# Architecture

## Goal

`webos-wayland` is a reusable native Wayland client library for LG webOS TVs.
It replaces the parts an application would otherwise need SDL-webOS for:

- Wayland connection and `wl_webos_shell` window setup (appId, window type,
  access policy keys, fullscreen state, shell events)
- EGL/GLES context creation on a Wayland surface
- WebOS remote input, Magic Remote pointer, on-screen keyboard and exported
  windows for hardware video (follow-up milestones)

It is a library, not a toolkit: it delivers events and GL functions, and leaves
rendering, focus and widgets to callers.

## TV facts that shape the code

- The TV compositor has no `xdg-shell`. A surface needs the legacy
  `wl_shell_surface` role plus `wl_webos_shell_surface` properties; without an
  `appId` property the surface disappears immediately.
- `wl_webos_shell_surface.set_state(3)` requests fullscreen; state 1 is
  minimized. The compositor sends `state_changed`, `close`, and `exposed`.
- `libwayland-client`, `libEGL` and `libwayland-egl` are loaded with `dlopen`
  at runtime, so the crate has no link-time dependency on their (sometimes
  stub) shared objects and cross-compiles with only the NDK sysroot.
- WebOS remote keys are delivered as Linux evdev scancodes through `wl_seat`
  (`wl_keyboard.key`); they are mapped through `RemoteKey`. The exact codes the
  LG remote sends are still to be confirmed on the TV (M2). The Magic Remote
  pointer uses `starfish_pointer` / `webos-input-manager`.
- Exported windows for hardware video decode/display go through
  `wl_webos_foreign`: `export_element` on the app surface returns a
  `wl_webos_exported` whose `window_id_assigned` event carries the window id that
  Starfish's `vp_create_window` consumes. The id arrives only after the app has
  committed a buffer, and only once the connection is dispatched.

## Module layout

| Module | Status | Responsibility |
| --- | --- | --- |
| `protocols` | implemented | Generated client bindings for vendored webOS XML protocols |
| `connection` | implemented | Connect to `WAYLAND_DISPLAY`, discover globals, event queue, frame callbacks |
| `output` | implemented | `wl_output` modes (resolution/refresh/current/preferred), scale, name |
| `window` | implemented | Create webOS shell surface, properties, state, shell events |
| `gl` | implemented (`gl` feature) | EGL display/config/context, `wl_egl_window`, GL proc lookup, EGL strings and surface size |
| `input` | implemented (M2) | `wl_seat` keyboard, webOS remote key map (`RemoteKey`, evdev codes) |
| `text_input` | implemented (M5) | OSK via `text_model_factory` / `text_model`: input panel show/hide, commit/preedit text, keysym events |
| `exported_window` | implemented | `wl_webos_foreign` export of a window surface; window id from `window_id_assigned` for Starfish/ACB |
| `pointer` | implemented (M5) | `wl_pointer` events; `wl_webos_input_manager` cursor visibility; `wl_starfish_pointer` standby timer and cursor position |
| planned: `lifecycle` | M6 | suspend/resume and relaunch payload helpers |

## Milestones

- **M0** Crate scaffold, vendored protocol XMLs, generated bindings, CI.
- **M1** Connection, shell window (appId/fullscreen/close), EGL + GLES context,
  `clear` example verified on the TV.
- **M2** Remote input: `wl_seat` keyboard, webOS key map captured on TV. With `_WEBOS_ACCESS_POLICY_KEYS_BACK=true` set on the shell surface the LG remote delivers Back as evdev 412 (0x19C), aliased to `RemoteKey::Back`; without it the compositor consumes Back and minimizes/exits the app.
- **M3** Nuvio integration (SDL removed from TV app graph).
- **M4** Exported window id for Starfish playback.
- **M5** OSK + pointer.
- **M6** Lifecycle parity and hardening.

## Event model

- `Connection::dispatch_pending` flushes outgoing requests, reads available
  socket data non-blocking and dispatches queued callbacks. It is the engine
  behind `poll_event`, which returns the next `WindowEvent` without blocking.
- `Connection::blocking_dispatch` blocks until any event arrives (frame
  callback, output or window event) and dispatches it.
- `Connection::next_event` blocks until a `WindowEvent` arrives.
- `Connection::roundtrip` blocks until the compositor has processed all requests
  sent so far; call it once after `create_window` so appId/fullscreen properties
  are live before the first EGL swap.
- `wl_webos_shell_surface` events are translated into `WindowEvent`
  (`StateChanged`, `StateAboutToChange`, `PositionChanged`, `Exposed`,
  `Close`). `wl_shell_surface::ping` is answered with `pong` immediately.
- `Connection::connect` binds every advertised `wl_output` (up to protocol
  version 4); its `geometry`, `mode`, `scale`, `name` and `description` events
  fill `Connection::outputs()`. Dynamic `Global`/`GlobalRemove` registry events
  are tracked as well.
- `Connection::request_frame(&window)` issues a `wl_surface.frame` callback and
  `Connection::take_frames_done()` returns how many callbacks completed since
  the last call. A frame request takes effect at the next surface commit, so
  request it before the `eglSwapBuffers` that commits the frame; the callback
  then arrives once that frame has been presented.
- Remote key presses from `wl_keyboard.key` are queued like frame callbacks and
  drained with `Connection::take_key_events()` in arrival order. Each `KeyEvent`
  carries the decoded `RemoteKey`, the raw evdev code, press/release and the
  compositor timestamp. Events are queued by any dispatch call.
- `Connection::create_text_input(&window)` binds `text_model_factory` and creates
  a `text_model` for the window's surface, using the first advertised `wl_seat`.
  `TextInput::show` / `hide` request the input panel, and `activate` /
  `deactivate` set focus. `TextInput::set_surrounding_text` sends the text around
  the cursor and commits it. Commit, pre-edit, panel-state and keysym events are
  drained with `Connection::take_text_events()`; any dispatch call queues them.

## TV facts (observed on webOS 9.2.4, board k24 / OLED65B4PUA)

- The compositor (surface-manager) listens on `/tmp/xdg/wayland-0`; from a root
  shell use `XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=wayland-0`.
- The app-rendered space is the surface-manager `compositorGeometry` config
  (`/etc/configd/layers/base/com.webos.surfacemanager.json`):
  `1920x1080+0+0r0s1`. Most boards use 1080p; a few (e60n, o228k, o22n8k,
  o22n28k) set `3840x2160`. The framebuffer `/sys/class/graphics/fb0` reports
  `U:1920x1080p-60` and the 4K panel is fed an upscaled frame.
- `libwayland-client`, `libEGL`, `libwayland-egl` are `dlopen`ed at runtime; the
  binary only links libc, so the NDK glibc 2.12 needs the `getauxval` fallback in
  `examples/common/compat.rs` (std references it on Linux).
- `luna-send` can read/write the compositor geometry at runtime:
  `luna://com.webos.service.config/getConfigs` /
  `setConfigs` with `com.webos.surfacemanager.compositorGeometry`.
- HDR on webOS is driven by the hardware video plane (Starfish/ACB), not the UI
  compositor; whether the EGL stack offers `EGL_EXT_gl_colorspace_bt2020_pq` is
  reported by `probe`.
- First `probe` run on that TV (2026-12-20): `wl_output` reports a single
  `1920x1080 @ 60 Hz` current/preferred mode; the global was advertised below
  version 2 (no scale/name/description events). EGL is
  `1.4 Valhall-"r41p0-01eac0"` (vendor ARM), GLES is `3.2` on `Mali-G57`; the
  EGL surface is `1920x1080`. `EGL_KHR_gl_colorspace` and
  `EGL_EXT_image_gl_colorspace` are present, but the BT.2020/PQ/HLG and
  CTA-861/SMPTE-2086 metadata extensions are not offered. With the TV screen off
  the compositor stops presenting: surfaces and EGL work, but frame callbacks
  never arrive (the probe times out with that message). Pacing measurements
  need the screen on.
- **Remote input on TV (2026-12-20)**: `wl_seat` delivers a keyboard; a mapped
  fullscreen surface (buffer committed) gets keyboard focus, while an unmapped
  surface (no buffer) never does and the foreground app keeps focus.
  `wl_keyboard.key` carries Linux evdev codes directly (no +8 offset): verified
  D-pad `Up=103, Down=108, Left=105, Right=106`, `OK=28` (`KEY_ENTER`, not
  `KEY_OK=352`), colored buttons `Red=398, Green=399, Yellow=400, Blue=401`,
  and digits `1..9=2..10`, `0=11`. Press/release pairs arrive with the
  compositor timestamp (ms). Some remote buttons arrive as vendor codes outside
  the standard evdev table (`Unknown(241)`, `Unknown(1198)`, `Unknown(1199)`
  were observed); the Home button is handled by the compositor and minimized
  the app (`WindowEvent::StateChanged(Minimized)`) instead of reaching the
  client as a usable key event.
- **OSK on TV (M5)**: not yet verified. The `text_model` request and event
  semantics are taken from `protocols/text.xml` alone. Still to confirm on the
  TV: that `show_input_panel` displays the panel, that `input_panel_state`
  reports 0/1, and whether `commit_string` and `keysym` events arrive for
  remote-driven OSK input.
- **Magic Remote pointer (M5)**: `wl_pointer` and the webOS pointer globals are
  implemented, but pointer verification on TV is pending. Also unconfirmed:
  whether the cursor needs `wl_webos_seat` (`get_webos_seat`) to take effect,
  the `set_cursor_position` coordinate space, and whether the TV advertises
  `wl_webos_input_manager` / `wl_starfish_pointer` and a pointer capability.
- **Exported window on TV (2026-12-20)**: `wl_webos_foreign.export_element` on
  a mapped fullscreen surface returned `window_id_assigned` with
  `_Window_Id_1` (after one committed GL frame and a dispatch).
- **4K UI unlock (2026-12-20)**: `luna-send` to
  `com.webos.service.config/setConfigs` with
  `{"configs":{"com.webos.surfacemanager.compositorGeometry":"3840x2160+0+0r0s1"}}`
  followed by restarting `surface-manager-daemon.service` makes
  `surface-manager.sh` export `WEBOS_COMPOSITOR_GEOMETRY=3840x2160+0+0r0s1`.
  `wl_output` then lists `1920x1080` (not current) and `3840x2160` (current and
  preferred); both still report 60 Hz in the mode event. Pacing: 121 fps at
  1080p geometry; at 4K geometry 97.8 fps with a 1080p client surface and
  91.9 fps with a 3840x2160 surface, with a steady interval distribution
  (median 10.41 ms, p95 12.35 ms, not 8.33/16.67 ms vblank misses) â€” so
  surface-manager itself is the 4K bottleneck, independent of client surface
  size. The compositor does not upscale 1080p client surfaces: a 1920x1080
  surface gets a 1920x1080 rectangle in the top-left of the 4K space (existing
  1080p apps, the system UI and SDL apps look cut off; launching
  `com.webos.app.home` relaunched the installed 1080p launcher here), while a
  client that attaches a 3840x2160 surface (the `probe --width 3840 --height 2160`) gets
  `exposed 3840x2160` and covers the output. Revert is the same `setConfigs`
  with `1920x1080+0+0r0s1` plus the service restart. `luna-send` returns nothing
  without a TTY; wrap it in `script -qc '<cmd>' /dev/null` from non-tty SSH.

## EGL/GLES window context

`GlContext::new(&conn, &window, width, height)` opens `libEGL.so.1` and
`libwayland-egl.so.1` with `dlopen`, initializes the Wayland EGL display,
selects an ES2-capable RGBA8 window config, creates a `wl_egl_window`, an
`EGLWindowSurface` and a GLES2 context, and makes the context current. Drop
destroys the surface/context/`wl_egl_window`; the `Window` must outlive the
borrowing `GlContext`. GL entry points are resolved through the context's
`proc_address` (`eglGetProcAddress`), which keeps GLES headers and link-time
imports out of the crate.

## Dependencies

- `wayland-client` (system backend + `dlopen`) for the Wayland wire protocol
- `wayland-scanner` (proc macro) for generated protocol code
- `libc` for dynamic loading and EGL/GLES FFI
