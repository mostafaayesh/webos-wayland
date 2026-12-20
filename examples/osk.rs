//! Show the on-screen keyboard and print the text it produces.
//!
//! Creates a fullscreen window, attaches a `text_model` to it, shows the input
//! panel and prints text events and remote key presses until `--seconds`
//! (default 15) elapse or the window is closed. Type on the on-screen keyboard
//! to see its commits. The panel is hidden again at the end.
//!
//! Run on a TV:
//!
//! ```sh
//! APPID=com.example.osk ./osk --seconds 30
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
        .unwrap_or_else(|| "com.example.osk".to_string());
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
        .create_window(WindowOptions::new(app_id).title("webos-wayland osk"))
        .map_err(|err| format!("create window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("window roundtrip: {err}"))?;

    // The text model only takes input once the surface is mapped, so present
    // one GL frame first.
    let gl = GlContext::new(&connection, &window, 1920, 1080)
        .map_err(|err| format!("EGL/GLES: {err}"))?;
    gl.swap_buffers().map_err(|err| format!("swap: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("frame roundtrip: {err}"))?;

    let text = connection
        .create_text_input(&window)
        .map_err(|err| format!("text input: {err}"))?;
    text.activate().map_err(|err| format!("activate: {err}"))?;
    text.show()
        .map_err(|err| format!("show input panel: {err}"))?;
    println!("input panel requested for {seconds}s");

    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut closed = false;
    while !closed && Instant::now() < deadline {
        connection
            .dispatch_pending()
            .map_err(|err| format!("dispatch: {err}"))?;
        for event in connection.take_text_events() {
            println!("text: {event:?}");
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

    text.hide()
        .map_err(|err| format!("hide input panel: {err}"))?;
    text.deactivate()
        .map_err(|err| format!("deactivate: {err}"))?;
    connection.flush().map_err(|err| format!("flush: {err}"))?;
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
