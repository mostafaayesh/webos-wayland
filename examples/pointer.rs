//! Print Magic Remote pointer events from `wl_pointer`, plus remote key presses.
//!
//! Creates a fullscreen window so the seat gives it pointer and keyboard focus,
//! then prints every pointer event, remote key event and the webOS pointer
//! globals' replies until `--seconds` elapse or the window is closed. Reports
//! whether `wl_webos_input_manager` and `wl_starfish_pointer` are advertised.
//!
//! Run on a TV:
//!
//! ```sh
//! APPID=com.example.pointer ./pointer --seconds 30
//! ```

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use webos_wayland::{Connection, GlContext, KeyState, PointerEvent, WindowEvent, WindowOptions};

#[path = "common/compat.rs"]
mod compat;

fn arg_value(name: &str) -> Option<String> {
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == name {
            return args.next();
        }
        if let Some(value) = arg.strip_prefix(&format!("{name}=")) {
            return Some(value.to_string());
        }
    }
    None
}

fn run() -> Result<(), String> {
    let app_id = arg_value("--app-id")
        .or_else(|| env::var("APPID").ok())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "com.example.pointer".to_string());
    let seconds: u64 = arg_value("--seconds")
        .map(|value| value.parse::<u64>())
        .transpose()
        .map_err(|err| format!("invalid --seconds: {err}"))?
        .unwrap_or(15);

    let mut connection = Connection::connect().map_err(|err| format!("connect: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("registry roundtrip: {err}"))?;
    let window = connection
        .create_window(WindowOptions::new(app_id).title("webos-wayland pointer"))
        .map_err(|err| format!("create window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("window roundtrip: {err}"))?;

    // A surface only becomes visible (and takes input focus) once a buffer is
    // committed, so present one GL frame before listening for input.
    let gl = GlContext::new(&connection, &window, 1920, 1080)
        .map_err(|err| format!("EGL/GLES: {err}"))?;
    gl.swap_buffers().map_err(|err| format!("swap: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("pointer roundtrip: {err}"))?;

    println!("pointer seat: {}", connection.has_pointer());
    println!("keyboard seat: {}", connection.has_keyboard());
    let has_input_manager = connection.has_global("wl_webos_input_manager");
    let has_starfish = connection.has_global("wl_starfish_pointer");
    println!("wl_webos_input_manager: {has_input_manager}");
    println!("wl_starfish_pointer: {has_starfish}");
    if has_input_manager {
        match connection.set_cursor_visibility(true) {
            Ok(()) => println!("cursor visibility: requested visible"),
            Err(err) => println!("cursor visibility: {err}"),
        }
    }
    if has_starfish {
        match connection.request_mrcu_standby_timer() {
            Ok(()) => println!("mrcu standby timer: requested"),
            Err(err) => println!("mrcu standby timer: {err}"),
        }
    }

    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut closed = false;
    while !closed && Instant::now() < deadline {
        connection
            .dispatch_pending()
            .map_err(|err| format!("dispatch: {err}"))?;
        for event in connection.take_pointer_events() {
            if event != PointerEvent::Frame {
                println!("pointer={event:?}");
            }
        }
        for event in connection.take_key_events() {
            println!(
                "key={:?} raw={} pressed={} t={}",
                event.key,
                event.raw,
                event.state == KeyState::Pressed,
                event.time_ms
            );
        }
        for timer in connection.take_mrcu_timer_values() {
            println!("mrcu standby timer value={timer}");
        }
        while let Some(event) = connection
            .poll_event()
            .map_err(|err| format!("poll events: {err}"))?
        {
            match event {
                WindowEvent::Close => closed = true,
                other => println!("window event: {other:?}"),
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
