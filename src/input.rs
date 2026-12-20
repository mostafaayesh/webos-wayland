//! Remote control keys delivered through `wl_seat` / `wl_keyboard`.
//!
//! The webOS remote reaches the client as raw Linux evdev key codes in
//! `wl_keyboard.key`. [`RemoteKey::from_evdev`] maps those codes to named keys;
//! codes outside the table are kept as [`RemoteKey::Unknown`] so nothing is
//! silently dropped.

/// A named key on the webOS TV remote, decoded from an evdev key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RemoteKey {
    /// Directional pad up (`KEY_UP`, 103).
    Up,
    /// Directional pad down (`KEY_DOWN`, 108).
    Down,
    /// Directional pad left (`KEY_LEFT`, 105).
    Left,
    /// Directional pad right (`KEY_RIGHT`, 106).
    Right,
    /// OK / select (`KEY_OK`, 352). `KEY_ENTER` (28) is also mapped here.
    Ok,
    /// Back (`KEY_BACK`, 158).
    Back,
    /// Home (`KEY_HOMEPAGE`, 172).
    Home,
    /// Menu (`KEY_MENU`, 139).
    Menu,
    /// Exit (`KEY_EXIT`, 174).
    Exit,
    /// Info (`KEY_INFO`, 358).
    Info,
    /// Setup (`KEY_SETUP`, 141).
    Setup,
    /// Red colour key (`KEY_RED`, 398).
    Red,
    /// Green colour key (`KEY_GREEN`, 399).
    Green,
    /// Yellow colour key (`KEY_YELLOW`, 400).
    Yellow,
    /// Blue colour key (`KEY_BLUE`, 401).
    Blue,
    /// Channel up (`KEY_CHANNELUP`, 402).
    ChannelUp,
    /// Channel down (`KEY_CHANNELDOWN`, 403).
    ChannelDown,
    /// Volume up (`KEY_VOLUMEUP`, 115).
    VolumeUp,
    /// Volume down (`KEY_VOLUMEDOWN`, 114).
    VolumeDown,
    /// Mute (`KEY_MUTE`, 113).
    Mute,
    /// Play/pause toggle (`KEY_PLAYPAUSE`, 164).
    PlayPause,
    /// Play (`KEY_PLAY`, 207).
    Play,
    /// Pause (`KEY_PAUSE`, 119).
    Pause,
    /// Stop (`KEY_STOP`, 166).
    Stop,
    /// Rewind (`KEY_REWIND`, 168).
    Rewind,
    /// Fast forward (`KEY_FASTFORWARD`, 208).
    FastForward,
    /// Record (`KEY_RECORD`, 167).
    Record,
    /// Subtitles (`KEY_SUBTITLE`, 370).
    Subtitles,
    /// Audio (`KEY_AUDIO`, 392).
    Audio,
    /// Text / teletext (`KEY_TEXT`, 388).
    Text,
    /// Search (`KEY_SEARCH`, 217).
    Search,
    /// Favorites (`KEY_FAVORITES`, 364).
    Favorites,
    /// List (`KEY_LIST`, 395).
    List,
    /// Backspace (`KEY_BACKSPACE`, 14).
    Backspace,
    /// Digit key `0..=9` (`KEY_0` = 11, `KEY_1`..`KEY_9` = 2..=10).
    Digit(u8),
    /// Any evdev code not in this table, kept verbatim.
    Unknown(u32),
}

impl RemoteKey {
    /// Map a Linux evdev key code to a [`RemoteKey`].
    ///
    /// Codes outside the table become [`RemoteKey::Unknown`]. Never returns
    /// `Unknown` for a code in the table.
    pub fn from_evdev(code: u32) -> Self {
        match code {
            103 => Self::Up,
            108 => Self::Down,
            105 => Self::Left,
            106 => Self::Right,
            352 | 28 => Self::Ok,
            // 412 (0x19C) is what the LG Magic Remote sends once the app claims
            // `_WEBOS_ACCESS_POLICY_KEYS_BACK` on its shell surface.
            158 | 412 => Self::Back,
            172 => Self::Home,
            139 => Self::Menu,
            174 => Self::Exit,
            358 => Self::Info,
            141 => Self::Setup,
            398 => Self::Red,
            399 => Self::Green,
            400 => Self::Yellow,
            401 => Self::Blue,
            402 => Self::ChannelUp,
            403 => Self::ChannelDown,
            115 => Self::VolumeUp,
            114 => Self::VolumeDown,
            113 => Self::Mute,
            164 => Self::PlayPause,
            207 => Self::Play,
            119 => Self::Pause,
            166 => Self::Stop,
            168 => Self::Rewind,
            208 => Self::FastForward,
            167 => Self::Record,
            370 => Self::Subtitles,
            392 => Self::Audio,
            388 => Self::Text,
            217 => Self::Search,
            364 => Self::Favorites,
            395 => Self::List,
            14 => Self::Backspace,
            11 => Self::Digit(0),
            2..=10 => Self::Digit((code - 1) as u8),
            other => Self::Unknown(other),
        }
    }

    /// The canonical evdev key code for this key.
    ///
    /// `Ok` maps to `KEY_OK` (352), not `KEY_ENTER`. `Unknown(n)` returns
    /// `Some(n)`, so it round-trips through [`Self::from_evdev`]. `Digit(d)`
    /// with `d > 9` has no code and returns `None`.
    pub fn as_evdev(self) -> Option<u32> {
        Some(match self {
            Self::Up => 103,
            Self::Down => 108,
            Self::Left => 105,
            Self::Right => 106,
            Self::Ok => 352,
            Self::Back => 158,
            Self::Home => 172,
            Self::Menu => 139,
            Self::Exit => 174,
            Self::Info => 358,
            Self::Setup => 141,
            Self::Red => 398,
            Self::Green => 399,
            Self::Yellow => 400,
            Self::Blue => 401,
            Self::ChannelUp => 402,
            Self::ChannelDown => 403,
            Self::VolumeUp => 115,
            Self::VolumeDown => 114,
            Self::Mute => 113,
            Self::PlayPause => 164,
            Self::Play => 207,
            Self::Pause => 119,
            Self::Stop => 166,
            Self::Rewind => 168,
            Self::FastForward => 208,
            Self::Record => 167,
            Self::Subtitles => 370,
            Self::Audio => 392,
            Self::Text => 388,
            Self::Search => 217,
            Self::Favorites => 364,
            Self::List => 395,
            Self::Backspace => 14,
            Self::Digit(0) => 11,
            Self::Digit(digit @ 1..=9) => u32::from(digit) + 1,
            Self::Digit(_) => return None,
            Self::Unknown(code) => code,
        })
    }
}

/// Whether a key was pressed or released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState {
    /// The key went down.
    Pressed,
    /// The key came up.
    Released,
}

/// A remote key event from `wl_keyboard.key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// The decoded key.
    pub key: RemoteKey,
    /// The raw evdev key code as sent by the compositor.
    pub raw: u32,
    /// Press or release.
    pub state: KeyState,
    /// Compositor timestamp in milliseconds (wraps at 2^32).
    pub time_ms: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_keys_map_from_evdev() {
        for (code, key) in [
            (103, RemoteKey::Up),
            (108, RemoteKey::Down),
            (105, RemoteKey::Left),
            (106, RemoteKey::Right),
            (352, RemoteKey::Ok),
            (158, RemoteKey::Back),
            (172, RemoteKey::Home),
            (139, RemoteKey::Menu),
            (174, RemoteKey::Exit),
            (358, RemoteKey::Info),
            (141, RemoteKey::Setup),
            (398, RemoteKey::Red),
            (399, RemoteKey::Green),
            (400, RemoteKey::Yellow),
            (401, RemoteKey::Blue),
            (402, RemoteKey::ChannelUp),
            (403, RemoteKey::ChannelDown),
            (115, RemoteKey::VolumeUp),
            (114, RemoteKey::VolumeDown),
            (113, RemoteKey::Mute),
            (164, RemoteKey::PlayPause),
            (207, RemoteKey::Play),
            (119, RemoteKey::Pause),
            (166, RemoteKey::Stop),
            (168, RemoteKey::Rewind),
            (208, RemoteKey::FastForward),
            (167, RemoteKey::Record),
            (370, RemoteKey::Subtitles),
            (392, RemoteKey::Audio),
            (388, RemoteKey::Text),
            (217, RemoteKey::Search),
            (364, RemoteKey::Favorites),
            (395, RemoteKey::List),
            (14, RemoteKey::Backspace),
        ] {
            assert_eq!(RemoteKey::from_evdev(code), key, "code {code}");
            assert_eq!(key.as_evdev(), Some(code), "key {key:?}");
        }
    }

    #[test]
    fn enter_is_an_alias_for_ok() {
        assert_eq!(RemoteKey::from_evdev(28), RemoteKey::Ok);
        assert_eq!(RemoteKey::Ok.as_evdev(), Some(352));
    }

    #[test]
    fn access_policy_back_is_an_alias_for_back() {
        // With `_WEBOS_ACCESS_POLICY_KEYS_BACK=true` the LG remote sends 412 (0x19C).
        assert_eq!(RemoteKey::from_evdev(412), RemoteKey::Back);
        assert_eq!(RemoteKey::Back.as_evdev(), Some(158));
    }

    #[test]
    fn digits_map_both_ways() {
        assert_eq!(RemoteKey::from_evdev(2), RemoteKey::Digit(1));
        assert_eq!(RemoteKey::from_evdev(10), RemoteKey::Digit(9));
        assert_eq!(RemoteKey::from_evdev(11), RemoteKey::Digit(0));
        assert_eq!(RemoteKey::Digit(1).as_evdev(), Some(2));
        assert_eq!(RemoteKey::Digit(9).as_evdev(), Some(10));
        assert_eq!(RemoteKey::Digit(0).as_evdev(), Some(11));
        assert_eq!(RemoteKey::Digit(10).as_evdev(), None);
    }

    #[test]
    fn unknown_codes_are_preserved() {
        assert_eq!(RemoteKey::from_evdev(0), RemoteKey::Unknown(0));
        assert_eq!(RemoteKey::from_evdev(999), RemoteKey::Unknown(999));
        assert_eq!(RemoteKey::Unknown(999).as_evdev(), Some(999));
        assert_eq!(RemoteKey::from_evdev(1), RemoteKey::Unknown(1));
    }
}
