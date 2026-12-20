//! Wayland connection: registry discovery and the webOS event loop.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, PoisonError};

use wayland_client::backend::WaylandError;
use wayland_client::globals::{registry_queue_init, Global, GlobalList, GlobalListContents};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_output::{self, Mode as ModeFlags, WlOutput};
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::protocol::wl_shell::WlShell;
use wayland_client::protocol::wl_shell_surface::{self, FullscreenMethod, WlShellSurface};
use wayland_client::protocol::wl_surface::{self, WlSurface};
use wayland_client::{
    Connection as WaylandConnection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};

use crate::error::Error;
use crate::exported_window::{ExportedType, ExportedWindow};
use crate::input::{KeyEvent, KeyState, RemoteKey};
use crate::output::{OutputInfo, OutputMode};
use crate::pointer::{PointerEvent, PointerState};
use crate::protocols::text::text_model_factory::TextModelFactory;
use crate::protocols::webos_foreign::wl_webos_exported::{self, WlWebosExported};
use crate::protocols::webos_foreign::wl_webos_foreign::WlWebosForeign;
use crate::protocols::webos_shell::wl_webos_shell::WlWebosShell;
use crate::protocols::webos_shell::wl_webos_shell_surface::{self, WlWebosShellSurface};
use crate::text_input::{TextEvent, TextInput};
use crate::window::{
    decode_exposed_rectangles, Window, WindowEvent, WindowOptions, WindowState, STATE_FULLSCREEN,
};

struct Bindings {
    compositor: WlCompositor,
    shell: WlShell,
    webos_shell: WlWebosShell,
}

#[derive(Default)]
pub(crate) struct State {
    bindings: Option<Bindings>,
    webos_foreign: Option<WlWebosForeign>,
    text_model_factory: Option<TextModelFactory>,
    events: VecDeque<WindowEvent>,
    outputs: Vec<OutputInfo>,
    output_proxies: Vec<(WlOutput, u32)>,
    seats: Vec<(WlSeat, u32)>,
    keyboards: Vec<(WlKeyboard, u32)>,
    keys: Vec<KeyEvent>,
    pub(crate) text_events: Vec<TextEvent>,
    pub(crate) pointer: PointerState,
    frames_done: u32,
}

impl State {
    fn bind_output(
        &mut self,
        registry: &WlRegistry,
        name: u32,
        version: u32,
        qh: &QueueHandle<State>,
    ) {
        if self
            .outputs
            .iter()
            .any(|output| output.registry_name == name)
        {
            return;
        }
        let version = version.min(4);
        let output = registry.bind::<WlOutput, u32, State>(name, version, qh, name);
        self.outputs.push(OutputInfo::new(name));
        self.output_proxies.push((output, name));
    }

    fn remove_output(&mut self, name: u32) {
        self.outputs.retain(|output| output.registry_name != name);
        if let Some(index) = self
            .output_proxies
            .iter()
            .position(|(_, output_name)| *output_name == name)
        {
            let (output, _) = self.output_proxies.swap_remove(index);
            if output.version() >= 3 {
                output.release();
            }
        }
    }

    fn bind_seat(
        &mut self,
        registry: &WlRegistry,
        name: u32,
        version: u32,
        qh: &QueueHandle<State>,
    ) {
        if self.seats.iter().any(|(_, seat_name)| *seat_name == name) {
            return;
        }
        let seat = registry.bind::<WlSeat, u32, State>(name, version.min(4), qh, name);
        self.seats.push((seat, name));
    }

    fn remove_seat(&mut self, name: u32) {
        self.seats.retain(|(_, seat_name)| *seat_name != name);
        self.drop_keyboard(name);
        self.pointer.drop_pointer(name);
    }

    fn update_keyboard(
        &mut self,
        seat: &WlSeat,
        name: u32,
        has_keyboard: bool,
        qh: &QueueHandle<State>,
    ) {
        let attached = self.keyboards.iter().any(|(_, kb_name)| *kb_name == name);
        if has_keyboard && !attached {
            let keyboard = seat.get_keyboard(qh, name);
            self.keyboards.push((keyboard, name));
        } else if !has_keyboard {
            self.drop_keyboard(name);
        }
    }

    fn drop_keyboard(&mut self, name: u32) {
        if let Some(index) = self
            .keyboards
            .iter()
            .position(|(_, kb_name)| *kb_name == name)
        {
            let (keyboard, _) = self.keyboards.swap_remove(index);
            if keyboard.version() >= 3 {
                keyboard.release();
            }
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        proxy: &WlRegistry,
        event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &WaylandConnection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => state.bind_output(proxy, name, version, qh),
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_seat" => state.bind_seat(proxy, name, version, qh),
            wl_registry::Event::GlobalRemove { name } => {
                state.remove_output(name);
                state.remove_seat(name);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlOutput,
        event: wl_output::Event,
        data: &u32,
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        let Some(info) = state
            .outputs
            .iter_mut()
            .find(|output| output.registry_name == *data)
        else {
            return;
        };
        match event {
            wl_output::Event::Geometry {
                physical_width,
                physical_height,
                make,
                model,
                ..
            } => {
                info.physical_width_mm = physical_width;
                info.physical_height_mm = physical_height;
                info.make = make;
                info.model = model;
            }
            wl_output::Event::Mode {
                flags,
                width,
                height,
                refresh,
            } => {
                let flags = match flags {
                    WEnum::Value(flags) => flags,
                    WEnum::Unknown(raw) => ModeFlags::from_bits_truncate(raw),
                };
                info.modes.push(OutputMode {
                    width,
                    height,
                    refresh_mhz: refresh,
                    current: flags.contains(ModeFlags::Current),
                    preferred: flags.contains(ModeFlags::Preferred),
                });
            }
            wl_output::Event::Scale { factor } => info.scale = factor,
            wl_output::Event::Name { name } => info.name = name,
            wl_output::Event::Description { description } => info.description = description,
            wl_output::Event::Done => {}
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, u32> for State {
    fn event(
        state: &mut Self,
        proxy: &WlSeat,
        event: wl_seat::Event,
        data: &u32,
        _conn: &WaylandConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event {
            let capabilities = match capabilities {
                WEnum::Value(flags) => flags,
                WEnum::Unknown(raw) => wl_seat::Capability::from_bits_truncate(raw),
            };
            let has_keyboard = capabilities.contains(wl_seat::Capability::Keyboard);
            let has_pointer = capabilities.contains(wl_seat::Capability::Pointer);
            state.update_keyboard(proxy, *data, has_keyboard, qh);
            state.pointer.update_pointer(proxy, *data, has_pointer, qh);
        }
    }
}

impl Dispatch<WlKeyboard, u32> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlKeyboard,
        event: wl_keyboard::Event,
        _data: &u32,
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            time,
            key,
            state: key_state,
            ..
        } = event
        {
            let key_state = match key_state {
                WEnum::Value(wl_keyboard::KeyState::Pressed) => KeyState::Pressed,
                WEnum::Value(wl_keyboard::KeyState::Released) => KeyState::Released,
                _ => return,
            };
            state.keys.push(KeyEvent {
                key: RemoteKey::from_evdev(key),
                raw: key,
                state: key_state,
                time_ms: time,
            });
        }
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlCallback,
        _event: wl_callback::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        state.frames_done = state.frames_done.saturating_add(1);
    }
}

impl Dispatch<WlCompositor, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlCompositor,
        _event: <WlCompositor as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlSurface,
        _event: wl_surface::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShell, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlShell,
        _event: <WlShell as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShellSurface, ()> for State {
    fn event(
        _state: &mut Self,
        proxy: &WlShellSurface,
        event: wl_shell_surface::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_shell_surface::Event::Ping { serial } = event {
            proxy.pong(serial);
        }
    }
}

impl Dispatch<WlWebosShell, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlWebosShell,
        _event: <WlWebosShell as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlWebosShellSurface, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlWebosShellSurface,
        event: wl_webos_shell_surface::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        let mapped = match event {
            wl_webos_shell_surface::Event::StateChanged { state } => {
                WindowEvent::StateChanged(WindowState::from_raw(state))
            }
            wl_webos_shell_surface::Event::PositionChanged { x, y } => {
                WindowEvent::PositionChanged { x, y }
            }
            wl_webos_shell_surface::Event::Close => WindowEvent::Close,
            wl_webos_shell_surface::Event::Exposed { rectangles } => {
                WindowEvent::Exposed(decode_exposed_rectangles(&rectangles))
            }
            wl_webos_shell_surface::Event::StateAboutToChange { state } => {
                WindowEvent::StateAboutToChange(WindowState::from_raw(state))
            }
        };
        state.events.push_back(mapped);
    }
}

impl Dispatch<WlWebosForeign, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlWebosForeign,
        _event: <WlWebosForeign as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlWebosExported, Arc<Mutex<Option<String>>>> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlWebosExported,
        event: wl_webos_exported::Event,
        data: &Arc<Mutex<Option<String>>>,
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        let wl_webos_exported::Event::WindowIdAssigned { window_id, .. } = event;
        *data.lock().unwrap_or_else(PoisonError::into_inner) = Some(window_id);
    }
}

impl Dispatch<WlRegion, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlRegion,
        _event: <WlRegion as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

/// A connection to the webOS Wayland compositor.
///
/// The connection owns the default event queue. Call [`Connection::next_event`]
/// or [`Connection::dispatch_pending`] to receive window events.
pub struct Connection {
    conn: WaylandConnection,
    globals: GlobalList,
    event_queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
}

impl Connection {
    /// Connect to the compositor named by `WAYLAND_DISPLAY` and fetch globals.
    ///
    /// Every advertised `wl_output` is bound immediately; call [`Self::roundtrip`]
    /// (or any dispatch) once to receive their modes in [`Self::outputs`].
    pub fn connect() -> Result<Self, Error> {
        let conn = WaylandConnection::connect_to_env()?;
        let (globals, event_queue) = registry_queue_init::<State>(&conn)?;
        let qh = event_queue.handle();
        let mut state = State::default();
        for global in globals.contents().clone_list() {
            if global.interface == "wl_output" {
                state.bind_output(globals.registry(), global.name, global.version, &qh);
            }
            if global.interface == "wl_seat" {
                state.bind_seat(globals.registry(), global.name, global.version, &qh);
            }
        }
        Ok(Self {
            conn,
            globals,
            event_queue,
            qh,
            state,
        })
    }

    /// Outputs advertised by the compositor with the modes received so far.
    ///
    /// Events are applied by [`Self::dispatch_pending`], [`Self::roundtrip`],
    /// [`Self::poll_event`] and [`Self::next_event`].
    pub fn outputs(&self) -> &[OutputInfo] {
        &self.state.outputs
    }

    /// A copy of the compositor's advertised globals.
    pub fn globals(&self) -> Vec<Global> {
        self.globals.contents().clone_list()
    }

    /// Whether the compositor advertises a global with `interface`.
    pub fn has_global(&self, interface: &str) -> bool {
        self.globals
            .contents()
            .with_list(|list| list.iter().any(|g| g.interface == interface))
    }

    /// Create a mapped webOS shell window.
    ///
    /// Required globals: `wl_compositor`, `wl_shell` and `wl_webos_shell`. The
    /// returned window has its app id and properties applied; the first
    /// [`Self::dispatch_pending`] or [`Self::roundtrip`] flushes the requests.
    pub fn create_window(&mut self, options: WindowOptions) -> Result<Window, Error> {
        options.validate()?;

        if self.state.bindings.is_none() {
            if !self.has_global("wl_compositor") {
                return Err(Error::MissingGlobal("wl_compositor"));
            }
            if !self.has_global("wl_shell") {
                return Err(Error::MissingGlobal("wl_shell"));
            }
            if !self.has_global("wl_webos_shell") {
                return Err(Error::MissingGlobal("wl_webos_shell"));
            }
            let bindings = Bindings {
                compositor: self
                    .globals
                    .bind::<WlCompositor, State, ()>(&self.qh, 1..=1, ())
                    .map_err(|source| Error::Bind {
                        interface: "wl_compositor",
                        source,
                    })?,
                shell: self
                    .globals
                    .bind::<WlShell, State, ()>(&self.qh, 1..=1, ())
                    .map_err(|source| Error::Bind {
                        interface: "wl_shell",
                        source,
                    })?,
                webos_shell: self
                    .globals
                    .bind::<WlWebosShell, State, ()>(&self.qh, 1..=1, ())
                    .map_err(|source| Error::Bind {
                        interface: "wl_webos_shell",
                        source,
                    })?,
            };
            self.state.bindings = Some(bindings);
        }

        let bindings = self
            .state
            .bindings
            .as_ref()
            .expect("bindings initialized above");
        let surface = bindings.compositor.create_surface(&self.qh, ());
        let shell_surface = bindings.shell.get_shell_surface(&surface, &self.qh, ());
        let webos_shell_surface = bindings
            .webos_shell
            .get_shell_surface(&surface, &self.qh, ());

        shell_surface.set_class(options.app_id.clone());
        shell_surface.set_toplevel();
        if options.fullscreen {
            shell_surface.set_fullscreen(
                FullscreenMethod::try_from(0u32).expect("0 is the default fullscreen method"),
                0,
                None,
            );
            webos_shell_surface.set_state(STATE_FULLSCREEN);
        }
        for (name, value) in options.properties_to_send() {
            webos_shell_surface.set_property(name.to_string(), value.to_string());
        }

        Ok(Window::new(
            surface,
            shell_surface,
            webos_shell_surface,
            options.fullscreen,
        ))
    }

    /// Export `window`'s surface as a hardware video region of `exported_type`.
    ///
    /// Requires `wl_webos_foreign`, and a `window` created by this connection.
    /// The compositor answers with a `window_id_assigned` event, and
    /// [`ExportedWindow::window_id`] returns `None` until that event is
    /// dispatched. Dispatch the connection ([`Self::roundtrip`],
    /// [`Self::poll_event`] or [`Self::blocking_dispatch`]) to receive it.
    pub fn export_window(
        &mut self,
        window: &Window,
        exported_type: ExportedType,
    ) -> Result<ExportedWindow, Error> {
        if self.state.webos_foreign.is_none() {
            if !self.has_global("wl_webos_foreign") {
                return Err(Error::MissingGlobal("wl_webos_foreign"));
            }
            let foreign = self
                .globals
                .bind::<WlWebosForeign, State, ()>(&self.qh, 1..=1, ())
                .map_err(|source| Error::Bind {
                    interface: "wl_webos_foreign",
                    source,
                })?;
            self.state.webos_foreign = Some(foreign);
        }
        let bindings = self.state.bindings.as_ref().ok_or(Error::InvalidInput(
            "export_window needs a window created by this connection",
        ))?;
        let foreign = self
            .state
            .webos_foreign
            .as_ref()
            .expect("wl_webos_foreign bound above");
        let window_id = Arc::new(Mutex::new(None));
        let exported = foreign.export_element(
            &window.surface,
            exported_type.raw(),
            &self.qh,
            Arc::clone(&window_id),
        );
        let compositor = bindings.compositor.clone();
        self.flush()?;
        Ok(ExportedWindow::new(
            exported,
            compositor,
            self.qh.clone(),
            self.conn.clone(),
            window_id,
        ))
    }

    /// Create a text model for `window`'s surface (on-screen keyboard input).
    ///
    /// Requires `text_model_factory` and a `wl_seat`. The input panel only
    /// shows after [`TextInput::activate`] and [`TextInput::show`]. Text events
    /// from the compositor are drained with [`Self::take_text_events`].
    pub fn create_text_input(&mut self, window: &Window) -> Result<TextInput, Error> {
        if self.state.text_model_factory.is_none() {
            if !self.has_global("text_model_factory") {
                return Err(Error::MissingGlobal("text_model_factory"));
            }
            let factory = self
                .globals
                .bind::<TextModelFactory, State, ()>(&self.qh, 1..=1, ())
                .map_err(|source| Error::Bind {
                    interface: "text_model_factory",
                    source,
                })?;
            self.state.text_model_factory = Some(factory);
        }
        let seat = self
            .state
            .seats
            .first()
            .map(|(seat, _)| seat.clone())
            .ok_or(Error::MissingGlobal("wl_seat"))?;
        let factory = self
            .state
            .text_model_factory
            .as_ref()
            .expect("text_model_factory bound above");
        let model = factory.create_text_model(&self.qh, ());
        self.flush()?;
        Ok(TextInput::new(
            model,
            seat,
            window.surface.clone(),
            self.conn.clone(),
        ))
    }

    /// Clone the underlying Wayland connection (used by the EGL module).
    #[cfg(feature = "gl")]
    pub(crate) fn backend_connection(&self) -> WaylandConnection {
        self.conn.clone()
    }

    /// Flush buffered requests without waiting for a reply.
    pub fn flush(&self) -> Result<(), Error> {
        self.conn.flush().map_err(Error::Wayland)
    }

    /// Block until the compositor has processed all requests sent so far.
    pub fn roundtrip(&mut self) -> Result<usize, Error> {
        self.event_queue
            .roundtrip(&mut self.state)
            .map_err(Error::Dispatch)
    }

    /// Read any available Wayland events without blocking, then dispatch them.
    ///
    /// Returns the number of queued callbacks dispatched (zero if none).
    pub fn dispatch_pending(&mut self) -> Result<usize, Error> {
        self.conn.flush().map_err(Error::Wayland)?;
        if let Some(guard) = self.conn.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(err)) if err.kind() == ErrorKind::WouldBlock => {}
                Err(err) => return Err(Error::Wayland(err)),
            }
        }
        self.event_queue
            .dispatch_pending(&mut self.state)
            .map_err(Error::Dispatch)
    }

    /// Return the next pending window event, if any, without blocking.
    pub fn poll_event(&mut self) -> Result<Option<WindowEvent>, Error> {
        self.dispatch_pending()?;
        Ok(self.state.events.pop_front())
    }

    /// Block until the next window event arrives.
    pub fn next_event(&mut self) -> Result<WindowEvent, Error> {
        loop {
            if let Some(event) = self.state.events.pop_front() {
                return Ok(event);
            }
            self.event_queue
                .blocking_dispatch(&mut self.state)
                .map_err(Error::Dispatch)?;
        }
    }

    /// Block until the compositor sends any event (frame callback, output or
    /// window event) and dispatch it.
    pub fn blocking_dispatch(&mut self) -> Result<(), Error> {
        self.event_queue
            .blocking_dispatch(&mut self.state)
            .map_err(Error::Dispatch)?;
        Ok(())
    }

    /// Ask the compositor to invoke a frame callback after the next
    /// presentation of `window`.
    ///
    /// Completed callbacks are counted by [`Self::take_frames_done`].
    pub fn request_frame(&mut self, window: &Window) -> Result<(), Error> {
        window.surface.frame(&self.qh, ());
        self.conn.flush().map_err(Error::Wayland)?;
        Ok(())
    }

    /// Take the number of frame callbacks completed since the last call.
    pub fn take_frames_done(&mut self) -> u32 {
        std::mem::take(&mut self.state.frames_done)
    }

    /// Whether a seat with the keyboard capability has delivered a `wl_keyboard`.
    pub fn has_keyboard(&self) -> bool {
        !self.state.keyboards.is_empty()
    }

    /// Take the remote key events received since the last call, in arrival order.
    ///
    /// Events are queued by the dispatch calls ([`Self::dispatch_pending`],
    /// [`Self::poll_event`], [`Self::next_event`], [`Self::blocking_dispatch`],
    /// [`Self::roundtrip`]). Each key code is decoded with [`RemoteKey::from_evdev`].
    pub fn take_key_events(&mut self) -> Vec<KeyEvent> {
        std::mem::take(&mut self.state.keys)
    }

    /// Take the text-model events received since the last call, in arrival order.
    ///
    /// Commit, pre-edit, input-panel and key events are queued by the dispatch
    /// calls ([`Self::dispatch_pending`], [`Self::poll_event`],
    /// [`Self::next_event`], [`Self::blocking_dispatch`], [`Self::roundtrip`]).
    pub fn take_text_events(&mut self) -> Vec<TextEvent> {
        std::mem::take(&mut self.state.text_events)
    }

    /// Whether a seat with the pointer capability has delivered a `wl_pointer`.
    pub fn has_pointer(&self) -> bool {
        self.state.pointer.has_pointer()
    }

    /// Take the pointer events received since the last call, in arrival order.
    ///
    /// Events are queued by the dispatch calls ([`Self::dispatch_pending`],
    /// [`Self::poll_event`], [`Self::next_event`], [`Self::blocking_dispatch`],
    /// [`Self::roundtrip`]).
    pub fn take_pointer_events(&mut self) -> Vec<PointerEvent> {
        self.state.pointer.take_events()
    }

    /// Show or hide the cursor through `wl_webos_input_manager`.
    ///
    /// Binds `wl_webos_input_manager` on first use. Returns
    /// [`Error::MissingGlobal`] when the compositor does not advertise it.
    pub fn set_cursor_visibility(&mut self, visible: bool) -> Result<(), Error> {
        self.state
            .pointer
            .set_cursor_visibility(&self.globals, &self.qh, visible)
    }

    /// Set the Magic Remote standby timer through `wl_starfish_pointer`.
    ///
    /// Binds `wl_starfish_pointer` on first use. Returns
    /// [`Error::MissingGlobal`] when the compositor does not advertise it.
    pub fn set_mrcu_standby_timer(&mut self, seconds: u32) -> Result<(), Error> {
        self.state
            .pointer
            .set_mrcu_standby_timer(&self.globals, &self.qh, seconds)
    }

    /// Ask `wl_starfish_pointer` for the current Magic Remote standby timer.
    ///
    /// The answer arrives as an event; collect it with
    /// [`Self::take_mrcu_timer_values`] after a dispatch call.
    pub fn request_mrcu_standby_timer(&mut self) -> Result<(), Error> {
        self.state
            .pointer
            .request_mrcu_standby_timer(&self.globals, &self.qh)
    }

    /// Move the Magic Remote cursor to `(x, y)` through `wl_starfish_pointer`.
    ///
    /// Binds `wl_starfish_pointer` on first use. Returns
    /// [`Error::MissingGlobal`] when the compositor does not advertise it.
    pub fn set_cursor_position(&mut self, x: u32, y: u32) -> Result<(), Error> {
        self.state
            .pointer
            .set_cursor_position(&self.globals, &self.qh, x, y)
    }

    /// Take the standby timer values reported since the last call.
    pub fn take_mrcu_timer_values(&mut self) -> Vec<u32> {
        self.state.pointer.take_timer_values()
    }
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_to_env_only_runs_when_a_compositor_is_configured() {
        if std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return;
        }
        let connection = match Connection::connect() {
            Ok(connection) => connection,
            // WSLg/CI environments can have WAYLAND_DISPLAY set but no live socket.
            Err(_) => return,
        };
        assert!(connection.has_global("wl_compositor"));
        assert!(connection
            .globals()
            .iter()
            .any(|global| global.interface == "wl_compositor"));
    }
}
