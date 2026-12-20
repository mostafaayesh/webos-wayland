//! Print remote key presses received through `wl_seat` / `wl_keyboard`.
//!
//! Creates a fullscreen window so the seat gives it keyboard focus, then prints
//! every remote key event and window event until `--seconds` elapse or the
//! window is closed.
//!
//! Run on a TV:
//!
//! ```sh
//! APPID=com.example.keys ./keys --seconds 30
//! ```

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use webos_wayland::{Connection, GlContext, KeyState, WindowEvent, WindowOptions};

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
        .unwrap_or_else(|| "com.example.keys".to_string());
    let seconds: u64 = arg_value("--seconds")
        .map(|value| value.parse::<u64>())
        .transpose()
        .map_err(|err| format!("invalid --seconds: {err}"))?
        .unwrap_or(10);

    let mut connection = Connection::connect().map_err(|err| format!("connect: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("registry roundtrip: {err}"))?;
    let _window = connection
        .create_window(WindowOptions::new(app_id).title("webos-wayland keys"))
        .map_err(|err| format!("create window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("window roundtrip: {err}"))?;

    // A surface only becomes visible (and takes keyboard focus) once a buffer
    // is committed, so present one GL frame before listening for keys.
    let gl = GlContext::new(&connection, &_window, 1920, 1080)
        .map_err(|err| format!("EGL/GLES: {err}"))?;
    gl.swap_buffers().map_err(|err| format!("swap: {err}"))?;

    println!("keyboard seat: {}", connection.has_keyboard());

    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut closed = false;
    while !closed && Instant::now() < deadline {
        connection
            .dispatch_pending()
            .map_err(|err| format!("dispatch: {err}"))?;
        for event in connection.take_key_events() {
            println!(
                "key={:?} raw={} pressed={} t={}",
                event.key,
                event.raw,
                event.state == KeyState::Pressed,
                event.time_ms
            );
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
