//! Magic Remote pointer: `wl_pointer` events and the webOS cursor controls.
//!
//! When the seat advertises the pointer capability, the compositor sends
//! `wl_pointer` events; they are queued by the dispatch calls and drained with
//! [`Connection::take_pointer_events`](crate::Connection::take_pointer_events).
//! Event codes that this crate does not model (unknown button states, unknown
//! axes, axis-source and discrete-step events) are skipped rather than reported.
//!
//! The webOS controls live on two globals that are bound lazily on first use:
//! `wl_webos_input_manager` (cursor visibility) and `wl_starfish_pointer`
//! (standby timer and cursor position). On a host compositor that does not
//! advertise them, those methods return [`Error::MissingGlobal`].

use wayland_client::globals::GlobalList;
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection as WaylandConnection, Dispatch, Proxy, QueueHandle, WEnum};

use crate::connection::State;
use crate::error::Error;
use crate::protocols::starfish::wl_starfish_pointer::{self, WlStarfishPointer};
use crate::protocols::webos_input_manager::wl_webos_input_manager::WlWebosInputManager;

/// Whether a pointer button was pressed or released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButtonState {
    /// The button went down.
    Pressed,
    /// The button came up.
    Released,
}

/// A scroll axis reported by `wl_pointer.axis`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerAxis {
    /// Vertical scrolling (wheel up/down).
    VerticalScroll,
    /// Horizontal scrolling (wheel left/right).
    HorizontalScroll,
}

/// A pointer event from `wl_pointer`.
///
/// Positions are surface-local, in the compositor's logical units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    /// The pointer entered the window surface.
    Enter {
        /// Surface-local x coordinate.
        surface_x: f64,
        /// Surface-local y coordinate.
        surface_y: f64,
    },
    /// The pointer left the window surface.
    Leave,
    /// The pointer moved.
    Motion {
        /// Surface-local x coordinate.
        x: f64,
        /// Surface-local y coordinate.
        y: f64,
        /// Compositor timestamp in milliseconds (wraps at 2^32).
        time_ms: u32,
    },
    /// A pointer button was pressed or released.
    Button {
        /// Linux evdev button code (for example `BTN_LEFT`, 272).
        button: u32,
        /// Press or release.
        state: PointerButtonState,
        /// Compositor timestamp in milliseconds (wraps at 2^32).
        time_ms: u32,
    },
    /// A scroll axis changed by `value`.
    Axis {
        /// The axis that scrolled.
        axis: PointerAxis,
        /// Scroll amount reported by the compositor.
        value: f64,
        /// Compositor timestamp in milliseconds (wraps at 2^32).
        time_ms: u32,
    },
    /// End of a group of pointer events that belong together.
    Frame,
}

fn button_state(state: WEnum<wl_pointer::ButtonState>) -> Option<PointerButtonState> {
    match state {
        WEnum::Value(wl_pointer::ButtonState::Pressed) => Some(PointerButtonState::Pressed),
        WEnum::Value(wl_pointer::ButtonState::Released) => Some(PointerButtonState::Released),
        _ => None,
    }
}

fn pointer_axis(axis: WEnum<wl_pointer::Axis>) -> Option<PointerAxis> {
    match axis {
        WEnum::Value(wl_pointer::Axis::VerticalScroll) => Some(PointerAxis::VerticalScroll),
        WEnum::Value(wl_pointer::Axis::HorizontalScroll) => Some(PointerAxis::HorizontalScroll),
        _ => None,
    }
}

fn map_event(event: wl_pointer::Event) -> Option<PointerEvent> {
    Some(match event {
        wl_pointer::Event::Enter {
            surface_x,
            surface_y,
            ..
        } => PointerEvent::Enter {
            surface_x,
            surface_y,
        },
        wl_pointer::Event::Leave { .. } => PointerEvent::Leave,
        wl_pointer::Event::Motion {
            time,
            surface_x,
            surface_y,
        } => PointerEvent::Motion {
            x: surface_x,
            y: surface_y,
            time_ms: time,
        },
        wl_pointer::Event::Button {
            time,
            button,
            state,
            ..
        } => PointerEvent::Button {
            button,
            state: button_state(state)?,
            time_ms: time,
        },
        wl_pointer::Event::Axis { time, axis, value } => PointerEvent::Axis {
            axis: pointer_axis(axis)?,
            value,
            time_ms: time,
        },
        wl_pointer::Event::Frame => PointerEvent::Frame,
        _ => return None,
    })
}

/// Pointer and Magic Remote state owned by the connection's [`State`].
#[derive(Default)]
pub(crate) struct PointerState {
    pointers: Vec<(WlPointer, u32)>,
    events: Vec<PointerEvent>,
    timer_values: Vec<u32>,
    input_manager: Option<WlWebosInputManager>,
    starfish: Option<WlStarfishPointer>,
}

/// Return the lazily bound global in `slot`, binding it first if needed.
fn bind_once<'a, I>(
    slot: &'a mut Option<I>,
    globals: &GlobalList,
    qh: &QueueHandle<State>,
    interface: &'static str,
) -> Result<&'a I, Error>
where
    I: Proxy + 'static,
    State: Dispatch<I, ()>,
{
    if slot.is_none() {
        if !globals
            .contents()
            .with_list(|list| list.iter().any(|global| global.interface == interface))
        {
            return Err(Error::MissingGlobal(interface));
        }
        let proxy = globals
            .bind::<I, State, ()>(qh, 1..=1, ())
            .map_err(|source| Error::Bind { interface, source })?;
        *slot = Some(proxy);
    }
    Ok(slot.as_ref().expect("bound above"))
}

impl PointerState {
    pub(crate) fn update_pointer(
        &mut self,
        seat: &WlSeat,
        name: u32,
        has_pointer: bool,
        qh: &QueueHandle<State>,
    ) {
        let attached = self
            .pointers
            .iter()
            .any(|(_, seat_name)| *seat_name == name);
        if has_pointer && !attached {
            let pointer = seat.get_pointer(qh, name);
            self.pointers.push((pointer, name));
        } else if !has_pointer {
            self.drop_pointer(name);
        }
    }

    pub(crate) fn drop_pointer(&mut self, name: u32) {
        if let Some(index) = self
            .pointers
            .iter()
            .position(|(_, seat_name)| *seat_name == name)
        {
            let (pointer, _) = self.pointers.swap_remove(index);
            if pointer.version() >= 3 {
                pointer.release();
            }
        }
    }

    pub(crate) fn has_pointer(&self) -> bool {
        !self.pointers.is_empty()
    }

    pub(crate) fn take_events(&mut self) -> Vec<PointerEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn take_timer_values(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.timer_values)
    }

    pub(crate) fn set_cursor_visibility(
        &mut self,
        globals: &GlobalList,
        qh: &QueueHandle<State>,
        visible: bool,
    ) -> Result<(), Error> {
        bind_once(
            &mut self.input_manager,
            globals,
            qh,
            "wl_webos_input_manager",
        )?
        .set_cursor_visibility(u32::from(visible));
        Ok(())
    }

    pub(crate) fn set_mrcu_standby_timer(
        &mut self,
        globals: &GlobalList,
        qh: &QueueHandle<State>,
        seconds: u32,
    ) -> Result<(), Error> {
        bind_once(&mut self.starfish, globals, qh, "wl_starfish_pointer")?
            .set_mrcu_standby_timer(seconds);
        Ok(())
    }

    pub(crate) fn request_mrcu_standby_timer(
        &mut self,
        globals: &GlobalList,
        qh: &QueueHandle<State>,
    ) -> Result<(), Error> {
        bind_once(&mut self.starfish, globals, qh, "wl_starfish_pointer")?.get_mrcu_standby_timer();
        Ok(())
    }

    pub(crate) fn set_cursor_position(
        &mut self,
        globals: &GlobalList,
        qh: &QueueHandle<State>,
        x: u32,
        y: u32,
    ) -> Result<(), Error> {
        bind_once(&mut self.starfish, globals, qh, "wl_starfish_pointer")?
            .set_cursor_position(x, y);
        Ok(())
    }
}

impl Dispatch<WlPointer, u32> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlPointer,
        event: wl_pointer::Event,
        _data: &u32,
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        if let Some(event) = map_event(event) {
            state.pointer.events.push(event);
        }
    }
}

impl Dispatch<WlWebosInputManager, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlWebosInputManager,
        _event: <WlWebosInputManager as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlStarfishPointer, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &WlStarfishPointer,
        event: wl_starfish_pointer::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        let wl_starfish_pointer::Event::TimerValue { p0 } = event;
        state.pointer.timer_values.push(p0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_states_map_and_unknown_is_skipped() {
        assert_eq!(
            button_state(WEnum::Value(wl_pointer::ButtonState::Pressed)),
            Some(PointerButtonState::Pressed)
        );
        assert_eq!(
            button_state(WEnum::Value(wl_pointer::ButtonState::Released)),
            Some(PointerButtonState::Released)
        );
        assert_eq!(button_state(WEnum::Unknown(7)), None);
    }

    #[test]
    fn axes_map_and_unknown_is_skipped() {
        assert_eq!(
            pointer_axis(WEnum::Value(wl_pointer::Axis::VerticalScroll)),
            Some(PointerAxis::VerticalScroll)
        );
        assert_eq!(
            pointer_axis(WEnum::Value(wl_pointer::Axis::HorizontalScroll)),
            Some(PointerAxis::HorizontalScroll)
        );
        assert_eq!(pointer_axis(WEnum::Unknown(9)), None);
    }

    #[test]
    fn motion_button_and_frame_events_map() {
        assert_eq!(
            map_event(wl_pointer::Event::Motion {
                time: 5,
                surface_x: 1.5,
                surface_y: 2.0,
            }),
            Some(PointerEvent::Motion {
                x: 1.5,
                y: 2.0,
                time_ms: 5,
            })
        );
        assert_eq!(
            map_event(wl_pointer::Event::Button {
                serial: 1,
                time: 7,
                button: 272,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            }),
            Some(PointerEvent::Button {
                button: 272,
                state: PointerButtonState::Pressed,
                time_ms: 7,
            })
        );
        assert_eq!(
            map_event(wl_pointer::Event::Button {
                serial: 1,
                time: 7,
                button: 272,
                state: WEnum::Unknown(3),
            }),
            None
        );
        assert_eq!(
            map_event(wl_pointer::Event::Axis {
                time: 8,
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value: -15.0,
            }),
            Some(PointerEvent::Axis {
                axis: PointerAxis::VerticalScroll,
                value: -15.0,
                time_ms: 8,
            })
        );
        assert_eq!(
            map_event(wl_pointer::Event::Frame),
            Some(PointerEvent::Frame)
        );
    }

    #[test]
    fn default_state_has_no_pointer_or_events() {
        let mut state = PointerState::default();
        assert!(!state.has_pointer());
        assert!(state.take_events().is_empty());
        assert!(state.take_timer_values().is_empty());
    }
}
