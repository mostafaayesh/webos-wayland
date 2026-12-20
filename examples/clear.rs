//! Open a fullscreen webOS window, clear it with GLES2 and present it.
//!
//! Run on a TV with:
//!
//! ```sh
//! APPID=com.example.clear ./clear
//! ```
//!
//! Or with arguments:
//!
//! ```sh
//! cargo run --example clear -- --app-id com.example.clear --seconds 10
//! ```

use std::env;
use std::ffi::c_void;
use std::mem;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use webos_wayland::{Connection, GlContext, WindowEvent, WindowOptions};

#[path = "common/compat.rs"]
mod compat;

type GlClearColor = unsafe extern "C" fn(f32, f32, f32, f32);
type GlClear = unsafe extern "C" fn(u32);
type GlViewport = unsafe extern "C" fn(i32, i32, i32, i32);

const GL_COLOR_BUFFER_BIT: u32 = 0x0000_4000;
const WIDTH: i32 = 1920;
const HEIGHT: i32 = 1080;
const FRAME_DELAY: Duration = Duration::from_millis(16);

fn load<T: Copy>(gl: &GlContext<'_>, name: &str) -> Result<T, String> {
    let pointer = gl
        .proc_address(name)
        .map_err(|err| format!("{name}: {err}"))?;
    if mem::size_of::<T>() != mem::size_of::<*mut c_void>() {
        return Err(format!("{name}: unexpected function pointer size"));
    }
    // SAFETY: EGL returned a valid GL entry point and T is a function pointer type.
    Ok(unsafe { mem::transmute_copy::<*mut c_void, T>(&pointer) })
}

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
        .unwrap_or_else(|| "com.example.clear".to_string());
    let seconds: u64 = arg_value("--seconds")
        .map(|value| value.parse::<u64>())
        .transpose()
        .map_err(|err| format!("invalid --seconds: {err}"))?
        .unwrap_or(10)
        .max(1);

    let mut connection = Connection::connect().map_err(|err| format!("connect: {err}"))?;
    let window = connection
        .create_window(WindowOptions::new(app_id).title("webos-wayland clear"))
        .map_err(|err| format!("create window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("initial roundtrip: {err}"))?;

    let gl = GlContext::new(&connection, &window, WIDTH, HEIGHT)
        .map_err(|err| format!("EGL/GLES: {err}"))?;
    gl.set_swap_interval(1)
        .map_err(|err| format!("swap interval: {err}"))?;

    let clear_color: GlClearColor = load(&gl, "glClearColor")?;
    let clear: GlClear = load(&gl, "glClear")?;
    let viewport: GlViewport = load(&gl, "glViewport")?;

    // SAFETY: GLES2 entry points are loaded and the EGL context is current.
    unsafe {
        viewport(0, 0, WIDTH, HEIGHT);
        clear_color(0.05, 0.09, 0.16, 1.0);
        clear(GL_COLOR_BUFFER_BIT);
    }
    gl.swap_buffers()
        .map_err(|err| format!("present first frame: {err}"))?;

    let start = Instant::now();
    let mut frames = 0u32;
    while start.elapsed() < Duration::from_secs(seconds) {
        while let Some(event) = connection
            .poll_event()
            .map_err(|err| format!("poll events: {err}"))?
        {
            match event {
                WindowEvent::Close => return Ok(()),
                WindowEvent::StateChanged(state) => eprintln!("window state: {state}"),
                WindowEvent::StateAboutToChange(state) => {
                    eprintln!("window state about to change: {state}")
                }
                WindowEvent::PositionChanged { x, y } => eprintln!("window position: {x},{y}"),
                WindowEvent::Exposed(rects) => eprintln!("exposed: {rects:?}"),
            }
        }
        thread::sleep(FRAME_DELAY);
        frames = frames.wrapping_add(1);
    }
    eprintln!("clear example finished after {frames} loop iterations");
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
