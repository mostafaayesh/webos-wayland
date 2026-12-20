//! Export a window for the hardware video pipeline (`wl_webos_foreign`).
//!
//! Creates a fullscreen window, exports its surface as a video object and
//! prints the window id that Starfish's `vp_create_window` consumes.
//!
//! Run on a TV:
//!
//! ```sh
//! APPID=com.example.exported ./exported --seconds 5
//! ```

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use webos_wayland::{Connection, ExportedType, GlContext, WindowEvent, WindowOptions};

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
        .unwrap_or_else(|| "com.example.exported".to_string());
    let seconds = match arg_value("--seconds") {
        Some(value) => value
            .parse::<u64>()
            .map_err(|err| format!("invalid --seconds: {err}"))?,
        None => 5,
    };

    let mut connection = Connection::connect().map_err(|err| format!("connect: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("registry roundtrip: {err}"))?;
    let window = connection
        .create_window(WindowOptions::new(app_id).title("webos-wayland exported"))
        .map_err(|err| format!("create window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("window roundtrip: {err}"))?;

    // Presenting one frame commits a buffer on the surface before it is exported.
    let gl = GlContext::new(&connection, &window, 1920, 1080)
        .map_err(|err| format!("EGL/GLES: {err}"))?;
    gl.swap_buffers().map_err(|err| format!("swap: {err}"))?;

    let exported = connection
        .export_window(&window, ExportedType::VideoObject)
        .map_err(|err| format!("export window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("export roundtrip: {err}"))?;

    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut reported = false;
    while Instant::now() < deadline {
        while let Some(event) = connection
            .poll_event()
            .map_err(|err| format!("poll events: {err}"))?
        {
            match event {
                WindowEvent::Close => {
                    println!("  close requested");
                    return Ok(());
                }
                other => println!("  window event: {other:?}"),
            }
        }
        if !reported {
            if let Some(id) = exported.window_id() {
                println!("window id: {id}");
                reported = true;
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    if !reported {
        println!("window id: none (no window_id_assigned event within {seconds}s)");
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
