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
- WebOS remote keys are delivered as Linux evdev scancodes through `wl_seat`;
  the Magic Remote pointer uses `starfish_pointer` / `webos-input-manager`.
- Exported windows for hardware video decode/display go through
  `wl_webos_foreign` (get window id) and the webOS media pipeline.

## Module layout

| Module | Status | Responsibility |
| --- | --- | --- |
| `protocol` | implemented | Generated client bindings for vendored webOS XML protocols |
| `connection` | implemented | Connect to `WAYLAND_DISPLAY`, discover globals, event queue |
| `window` | implemented | Create webOS shell surface, properties, state, shell events |
| `gl` | implemented (`gl` feature) | EGL display/config/context and `wl_egl_window`, GL proc lookup |
| planned: `input` | M2 | `wl_seat` keyboard + webOS remote key mapping |
| planned: `text_input` | M5 | OSK via `text_model_factory` / `text_model` |
| planned: `exported_window` | M4 | `wl_webos_foreign` window id/rect for Starfish/ACB |
| planned: `pointer` | M5 | Magic Remote pointer |
| planned: `lifecycle` | M6 | suspend/resume and relaunch payload helpers |

## Milestones

- **M0** Crate scaffold, vendored protocol XMLs, generated bindings, CI.
- **M1** Connection, shell window (appId/fullscreen/close), EGL + GLES context,
  `clear` example verified on the TV.
- **M2** Remote input: `wl_seat` keyboard, webOS key map captured on TV.
- **M3** Nuvio integration (SDL removed from TV app graph).
- **M4** Exported window id for Starfish playback.
- **M5** OSK + pointer.
- **M6** Lifecycle parity and hardening.

## Dependencies

- `wayland-client` (system backend + `dlopen`) for the Wayland wire protocol
- `wayland-scanner` (proc macro) for generated protocol code
- `libc` for dynamic loading and EGL/GLES FFI
