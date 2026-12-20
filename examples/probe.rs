//! Probe the TV display and GL stack.
//!
//! Prints the compositor's `wl_output` modes (resolution and refresh), the
//! EGL/GL strings, whether HDR colorspace extensions are offered, the real
//! EGL surface size and the presentation pacing measured from frame callbacks.
//!
//! Run on a TV:
//!
//! ```sh
//! APPID=com.example.probe ./probe --seconds 5
//! APPID=com.example.probe ./probe --width 3840 --height 2160 --seconds 5
//! APPID=com.example.probe ./probe --free-run --seconds 5
//! ```

use std::env;
use std::ffi::{c_void, CStr};
use std::mem;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use webos_wayland::{Connection, GlContext, WindowEvent, WindowOptions};

#[path = "common/compat.rs"]
mod compat;

type GlGetString = unsafe extern "C" fn(u32) -> *const u8;
type GlClearColor = unsafe extern "C" fn(f32, f32, f32, f32);
type GlClear = unsafe extern "C" fn(u32);
type GlViewport = unsafe extern "C" fn(i32, i32, i32, i32);

const GL_COLOR_BUFFER_BIT: u32 = 0x0000_4000;
const GL_VENDOR: u32 = 0x1F00;
const GL_RENDERER: u32 = 0x1F01;
const GL_VERSION: u32 = 0x1F02;
const GL_SHADING_LANGUAGE_VERSION: u32 = 0x8B8C;

const HDR_EXTENSIONS: [&str; 6] = [
    "EGL_EXT_gl_colorspace_bt2020_pq",
    "EGL_EXT_gl_colorspace_bt2020_linear",
    "EGL_EXT_gl_colorspace_display_p3",
    "EGL_EXT_surface_CTA861_3_metadata",
    "EGL_EXT_surface_SMPTE2086_metadata",
    "EGL_KHR_gl_colorspace",
];

struct Draw {
    clear_color: GlClearColor,
    clear: GlClear,
    viewport: GlViewport,
    width: i32,
    height: i32,
}

impl Draw {
    fn frame(&self, gl: &GlContext<'_>, tick: u32) -> Result<(), String> {
        let phase = (tick % 120) as f32 / 120.0;
        // SAFETY: the loaded GL entry points are valid and the context is current.
        unsafe {
            (self.viewport)(0, 0, self.width, self.height);
            (self.clear_color)(0.05 + phase * 0.2, 0.09, 0.16, 1.0);
            (self.clear)(GL_COLOR_BUFFER_BIT);
        }
        gl.swap_buffers().map_err(|err| format!("swap: {err}"))
    }
}

fn load<T: Copy>(gl: &GlContext<'_>, name: &str) -> Result<T, String> {
    let pointer = gl
        .proc_address(name)
        .map_err(|err| format!("{name}: {err}"))?;
    if mem::size_of::<T>() != mem::size_of::<*mut c_void>() {
        return Err(format!("{name}: unexpected function pointer size"));
    }
    // SAFETY: EGL returned a valid GL entry point for a function of type T.
    Ok(unsafe { mem::transmute_copy::<*mut c_void, T>(&pointer) })
}

fn gl_string(get: GlGetString, name: u32) -> String {
    // SAFETY: `get` is glGetString and `name` is a GL_* string enum.
    let pointer = unsafe { get(name) };
    if pointer.is_null() {
        return "<null>".to_string();
    }
    // SAFETY: GL returns a NUL-terminated string owned by the current context.
    unsafe { CStr::from_ptr(pointer.cast()) }
        .to_string_lossy()
        .into_owned()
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

fn parse_arg(name: &str) -> Result<Option<i32>, String> {
    arg_value(name)
        .map(|value| {
            value
                .parse::<i32>()
                .map_err(|err| format!("invalid {name}: {err}"))
        })
        .transpose()
}

fn drain_events(connection: &mut Connection) -> Result<bool, String> {
    let mut closed = false;
    while let Some(event) = connection
        .poll_event()
        .map_err(|err| format!("poll events: {err}"))?
    {
        match event {
            WindowEvent::Close => closed = true,
            other => println!("  window event: {other:?}"),
        }
    }
    Ok(closed)
}

fn report_pacing(label: &str, intervals: &[f64], presented: u32) {
    if intervals.is_empty() {
        println!("  {label}: {presented} presents (no interval samples)");
        return;
    }
    let mut sorted = intervals.to_vec();
    sorted.sort_by(f64::total_cmp);
    let average = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let median = sorted[sorted.len() / 2];
    let p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
    let under_ten = sorted.iter().filter(|ms| **ms < 10.0).count();
    let ten_to_twenty = sorted
        .iter()
        .filter(|ms| **ms >= 10.0 && **ms < 20.0)
        .count();
    let over_twenty = sorted.len() - under_ten - ten_to_twenty;
    println!(
        "  {label}: {presented} presents, interval avg {average:.2} ms (min {min:.2}, median {median:.2}, p95 {p95:.2}, max {max:.2}) -> {:.2} fps",
        1000.0 / average
    );
    println!(
        "    interval buckets: <10ms {under_ten}, 10-20ms {ten_to_twenty}, >=20ms {over_twenty}"
    );
}

fn run() -> Result<(), String> {
    let app_id = arg_value("--app-id")
        .or_else(|| env::var("APPID").ok())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "com.example.probe".to_string());
    let width = parse_arg("--width")?.unwrap_or(1920);
    let height = parse_arg("--height")?.unwrap_or(1080);
    let seconds = parse_arg("--seconds")?.unwrap_or(5).max(1);
    let free_run = env::args().any(|arg| arg == "--free-run");

    let mut connection = Connection::connect().map_err(|err| format!("connect: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("registry roundtrip: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("output roundtrip: {err}"))?;

    println!("== compositor outputs ==");
    if connection.outputs().is_empty() {
        println!("  (none advertised)");
    }
    for output in connection.outputs() {
        println!(
            "  global={} name={:?} description={:?} make={:?} model={:?} scale={}",
            output.registry_name,
            output.name,
            output.description,
            output.make,
            output.model,
            output.scale
        );
        if output.modes.is_empty() {
            println!("    (no modes)");
        }
        for mode in &output.modes {
            println!(
                "    mode {}x{} @ {:.3} Hz ({} mHz) current={} preferred={}",
                mode.width,
                mode.height,
                mode.refresh_hz(),
                mode.refresh_mhz,
                mode.current,
                mode.preferred
            );
        }
    }

    let window = connection
        .create_window(WindowOptions::new(app_id).title("webos-wayland probe"))
        .map_err(|err| format!("create window: {err}"))?;
    connection
        .roundtrip()
        .map_err(|err| format!("window roundtrip: {err}"))?;

    let gl = GlContext::new(&connection, &window, width, height)
        .map_err(|err| format!("EGL/GLES: {err}"))?;
    let extensions = gl.extensions();
    let surface = gl
        .surface_size()
        .map_err(|err| format!("surface size: {err}"))?;
    println!("== gl ==");
    println!("  requested surface: {width}x{height}");
    println!("  egl surface: {}x{}", surface.0, surface.1);
    println!("  egl vendor: {}", gl.vendor());
    println!("  egl version: {}", gl.version());
    println!("  egl extensions: {extensions}");
    let get_string: GlGetString = load(&gl, "glGetString")?;
    println!("  gl vendor: {}", gl_string(get_string, GL_VENDOR));
    println!("  gl renderer: {}", gl_string(get_string, GL_RENDERER));
    println!("  gl version: {}", gl_string(get_string, GL_VERSION));
    println!(
        "  glsl version: {}",
        gl_string(get_string, GL_SHADING_LANGUAGE_VERSION)
    );
    for extension in HDR_EXTENSIONS {
        let offered = extensions
            .split_whitespace()
            .any(|candidate| candidate == extension);
        println!("  extension {extension}: {offered}");
    }

    gl.set_swap_interval(1)
        .map_err(|err| format!("swap interval: {err}"))?;
    let draw = Draw {
        clear_color: load(&gl, "glClearColor")?,
        clear: load(&gl, "glClear")?,
        viewport: load(&gl, "glViewport")?,
        width,
        height,
    };

    let deadline = Instant::now() + Duration::from_secs(seconds as u64);
    let mut presented = 0u32;
    let mut intervals: Vec<f64> = Vec::new();

    if free_run {
        println!("== free-run (no frame callbacks) ==");
        let mut last = Instant::now();
        while Instant::now() < deadline {
            draw.frame(&gl, presented)?;
            let now = Instant::now();
            intervals.push(now.duration_since(last).as_secs_f64() * 1000.0);
            last = now;
            presented += 1;
            if drain_events(&mut connection)? {
                break;
            }
        }
        report_pacing("free-run", &intervals, presented);
        return Ok(());
    }

    println!("== frame-callback paced ==");
    // The frame callback is part of the next commit: request it, then draw and
    // swap (the swap commits the surface) so the compositor arms the callback.
    connection
        .request_frame(&window)
        .map_err(|err| format!("frame request: {err}"))?;
    draw.frame(&gl, presented)?;
    presented += 1;
    let mut last_frame: Option<Instant> = None;
    let mut heartbeat = Instant::now();
    let mut warned = false;
    let mut closed = false;
    while !closed && Instant::now() < deadline {
        connection
            .dispatch_pending()
            .map_err(|err| format!("dispatch: {err}"))?;
        closed = drain_events(&mut connection)?;
        let done = connection.take_frames_done();
        if done == 0 {
            if !warned && heartbeat.elapsed() >= Duration::from_secs(2) {
                println!("  no frame callback after 2s (screen off or compositor not presenting)");
                warned = true;
            }
            if heartbeat.elapsed() >= Duration::from_secs(5) {
                println!("  giving up waiting for frame callbacks");
                break;
            }
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        heartbeat = Instant::now();
        warned = false;
        let now = Instant::now();
        if let Some(previous) = last_frame {
            intervals.push(now.duration_since(previous).as_secs_f64() * 1000.0);
        }
        last_frame = Some(now);
        if now >= deadline {
            break;
        }
        connection
            .request_frame(&window)
            .map_err(|err| format!("frame request: {err}"))?;
        draw.frame(&gl, presented)?;
        presented += 1;
    }
    report_pacing("frame-callback", &intervals, presented);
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
