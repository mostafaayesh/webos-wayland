//! On-screen keyboard through the webOS `text_model` protocol.
//!
//! A [`TextInput`] pairs a `text_model` with a window. Activating it tells the
//! compositor that the window's text entry has focus; [`TextInput::show`] and
//! [`TextInput::hide`] ask the compositor to show or hide its input panel (the
//! on-screen keyboard). Input the user types arrives as [`TextEvent`]s from
//! [`Connection::take_text_events`](crate::Connection::take_text_events).
//!
//! The `text_model` protocol has no destroy request, so dropping a
//! [`TextInput`] only releases the client-side proxy.

use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection as WaylandConnection, Dispatch, Proxy, QueueHandle};

use crate::connection::State;
use crate::error::Error;
use crate::input::KeyState;
use crate::protocols::text::text_model::{self, TextModel};
use crate::protocols::text::text_model_factory::TextModelFactory;
use crate::window::Rect;

/// Whether the compositor's input panel is shown, from `input_panel_state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputPanelState {
    /// The input panel is hidden (protocol value 0).
    Hidden,
    /// The input panel is shown (protocol value 1).
    Shown,
    /// A value the protocol does not define, kept verbatim.
    Unknown(u32),
}

impl InputPanelState {
    /// Parse a raw `input_panel_state` value.
    pub const fn from_raw(value: u32) -> Self {
        match value {
            0 => Self::Hidden,
            1 => Self::Shown,
            other => Self::Unknown(other),
        }
    }

    /// The raw protocol value.
    pub const fn as_raw(self) -> u32 {
        match self {
            Self::Hidden => 0,
            Self::Shown => 1,
            Self::Unknown(value) => value,
        }
    }
}

/// An input event from the `text_model` protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextEvent {
    /// Text to insert at the cursor (`commit_string`). Replaces any pre-edit text.
    Commit(String),
    /// Composing text to show at the cursor (`preedit_string`). Replaces the
    /// previous pre-edit text.
    Preedit(String),
    /// The input panel was shown or hidden (`input_panel_state`).
    InputPanel(InputPanelState),
    /// A key event forwarded by the input method (`keysym`).
    KeySym {
        /// XKB keysym value.
        sym: u32,
        /// Press or release.
        state: KeyState,
        /// Compositor timestamp in milliseconds (wraps at 2^32).
        time_ms: u32,
    },
}

fn key_state(raw: u32) -> Option<KeyState> {
    match raw {
        0 => Some(KeyState::Released),
        1 => Some(KeyState::Pressed),
        _ => None,
    }
}

fn map_event(event: text_model::Event) -> Option<TextEvent> {
    Some(match event {
        text_model::Event::CommitString { text, .. } => TextEvent::Commit(text),
        text_model::Event::PreeditString { text, .. } => TextEvent::Preedit(text),
        text_model::Event::InputPanelState { state } => {
            TextEvent::InputPanel(InputPanelState::from_raw(state))
        }
        text_model::Event::Keysym {
            time, sym, state, ..
        } => TextEvent::KeySym {
            sym,
            state: key_state(state)?,
            time_ms: time,
        },
        _ => return None,
    })
}

fn check_surrounding_text(text: &str, cursor: u32, anchor: u32) -> Result<(), Error> {
    if text.contains('\0') {
        return Err(Error::InvalidInput("surrounding text must not contain NUL"));
    }
    if !text.is_char_boundary(cursor as usize) || !text.is_char_boundary(anchor as usize) {
        return Err(Error::InvalidInput(
            "cursor and anchor must be byte indices on char boundaries",
        ));
    }
    Ok(())
}

fn panel_rect_args(rect: Rect) -> Result<(i32, i32, u32, u32), Error> {
    let width = u32::try_from(rect.width)
        .map_err(|_| Error::InvalidInput("input panel width must not be negative"))?;
    let height = u32::try_from(rect.height)
        .map_err(|_| Error::InvalidInput("input panel height must not be negative"))?;
    Ok((rect.x, rect.y, width, height))
}

impl Dispatch<TextModelFactory, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &TextModelFactory,
        _event: <TextModelFactory as Proxy>::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<TextModel, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &TextModel,
        event: text_model::Event,
        _data: &(),
        _conn: &WaylandConnection,
        _qh: &QueueHandle<Self>,
    ) {
        if let Some(mapped) = map_event(event) {
            state.text_events.push(mapped);
        }
    }
}

/// A `text_model` attached to a window's surface.
///
/// Created by [`Connection::create_text_input`](crate::Connection::create_text_input).
/// The input panel only shows while the model is activated. Requests are
/// flushed immediately; the dispatch calls receive the replies.
pub struct TextInput {
    model: TextModel,
    seat: WlSeat,
    surface: WlSurface,
    conn: WaylandConnection,
}

impl TextInput {
    pub(crate) fn new(
        model: TextModel,
        seat: WlSeat,
        surface: WlSurface,
        conn: WaylandConnection,
    ) -> Self {
        Self {
            model,
            seat,
            surface,
            conn,
        }
    }

    /// Activate the model for the window's surface and seat (text entry gained focus).
    ///
    /// Sends serial 0. The compositor answers with an `enter` event.
    pub fn activate(&self) -> Result<(), Error> {
        self.model.activate(0, &self.seat, &self.surface);
        self.flush()
    }

    /// Deactivate the model for the seat it was activated on (text entry lost focus).
    pub fn deactivate(&self) -> Result<(), Error> {
        self.model.deactivate(&self.seat);
        self.flush()
    }

    /// Ask the compositor to show the input panel (on-screen keyboard).
    pub fn show(&self) -> Result<(), Error> {
        self.model.show_input_panel();
        self.flush()
    }

    /// Ask the compositor to hide the input panel.
    pub fn hide(&self) -> Result<(), Error> {
        self.model.hide_input_panel();
        self.flush()
    }

    /// Send the text around the cursor to the input method, then commit it.
    ///
    /// `cursor` and `anchor` are byte indices into `text`; equal values mean no
    /// selection. Returns [`Error::InvalidInput`] for NUL bytes or indices that
    /// are not char boundaries.
    pub fn set_surrounding_text(&self, text: &str, cursor: u32, anchor: u32) -> Result<(), Error> {
        check_surrounding_text(text, cursor, anchor)?;
        self.model
            .set_surrounding_text(text.to_string(), cursor, anchor);
        self.model.commit();
        self.flush()
    }

    /// Set the input panel geometry in surface-local coordinates.
    ///
    /// Returns [`Error::InvalidInput`] if the width or height is negative.
    pub fn set_input_panel_rect(&self, rect: Rect) -> Result<(), Error> {
        let (x, y, width, height) = panel_rect_args(rect)?;
        self.model.set_input_panel_rect(x, y, width, height);
        self.flush()
    }

    /// Reset the input panel geometry to the compositor's default.
    pub fn reset_input_panel_rect(&self) -> Result<(), Error> {
        self.model.reset_input_panel_rect();
        self.flush()
    }

    fn flush(&self) -> Result<(), Error> {
        self.conn.flush().map_err(Error::Wayland)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_panel_state_raw_values() {
        assert_eq!(InputPanelState::from_raw(0), InputPanelState::Hidden);
        assert_eq!(InputPanelState::from_raw(1), InputPanelState::Shown);
        assert_eq!(InputPanelState::from_raw(7), InputPanelState::Unknown(7));
        assert_eq!(InputPanelState::Unknown(7).as_raw(), 7);
        assert_eq!(InputPanelState::Shown.as_raw(), 1);
    }

    #[test]
    fn commit_and_preedit_map_to_text_events() {
        assert_eq!(
            map_event(text_model::Event::CommitString {
                serial: 1,
                text: "ab".into(),
            }),
            Some(TextEvent::Commit("ab".into()))
        );
        assert_eq!(
            map_event(text_model::Event::PreeditString {
                serial: 2,
                text: "c".into(),
                commit: String::new(),
            }),
            Some(TextEvent::Preedit("c".into()))
        );
    }

    #[test]
    fn panel_state_maps_to_text_event() {
        assert_eq!(
            map_event(text_model::Event::InputPanelState { state: 1 }),
            Some(TextEvent::InputPanel(InputPanelState::Shown))
        );
        assert_eq!(
            map_event(text_model::Event::InputPanelState { state: 9 }),
            Some(TextEvent::InputPanel(InputPanelState::Unknown(9)))
        );
    }

    #[test]
    fn keysym_maps_press_and_release_and_drops_unknown_state() {
        let keysym = |state| text_model::Event::Keysym {
            serial: 1,
            time: 5,
            sym: 0x61,
            state,
            modifiers: 0,
        };
        assert_eq!(
            map_event(keysym(1)),
            Some(TextEvent::KeySym {
                sym: 0x61,
                state: KeyState::Pressed,
                time_ms: 5,
            })
        );
        assert_eq!(
            map_event(keysym(0)),
            Some(TextEvent::KeySym {
                sym: 0x61,
                state: KeyState::Released,
                time_ms: 5,
            })
        );
        assert_eq!(map_event(keysym(2)), None);
    }

    #[test]
    fn unhandled_events_are_ignored() {
        assert_eq!(map_event(text_model::Event::Leave), None);
    }

    #[test]
    fn panel_rect_must_not_be_negative() {
        let ok = Rect {
            x: -4,
            y: 10,
            width: 1920,
            height: 540,
        };
        assert_eq!(panel_rect_args(ok).unwrap(), (-4, 10, 1920, 540));
        let negative_width = Rect {
            x: 0,
            y: 0,
            width: -1,
            height: 10,
        };
        assert!(matches!(
            panel_rect_args(negative_width),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn surrounding_text_rejects_nul_and_mid_char_indices() {
        assert!(check_surrounding_text("abc", 3, 0).is_ok());
        assert!(check_surrounding_text("", 0, 0).is_ok());
        assert!(matches!(
            check_surrounding_text("a\0b", 0, 0),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            check_surrounding_text("é", 1, 0),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            check_surrounding_text("ab", 3, 0),
            Err(Error::InvalidInput(_))
        ));
        assert!(check_surrounding_text("é", 2, 0).is_ok());
    }
}
