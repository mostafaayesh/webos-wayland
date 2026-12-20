//! EGL + GLES window context over a `wl_egl_window`.
//!
//! Libraries are loaded at runtime with `dlopen`, so this crate has no
//! link-time EGL or `libwayland-egl` dependency. On a webOS TV, the Mali
//! driver is reached through `libEGL.so.1` / `libwayland-egl.so.1`.

use std::ffi::{c_char, c_void, CStr, CString};
use std::marker::PhantomData;
use std::ptr;

use wayland_client::{Connection as WaylandConnection, Proxy};

use crate::connection::Connection;
use crate::error::Error;
use crate::window::Window;

type EglDisplay = *mut c_void;
type EglSurface = *mut c_void;
type EglContext = *mut c_void;
type EglConfig = *mut c_void;

const EGL_FALSE: u32 = 0;
const EGL_OPENGL_ES_API: u32 = 0x30a0;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_WINDOW_BIT: i32 = 0x0004;
const EGL_RENDERABLE_TYPE: i32 = 0x3040;
const EGL_OPENGL_ES2_BIT: i32 = 0x0004;
const EGL_RED_SIZE: i32 = 0x3024;
const EGL_GREEN_SIZE: i32 = 0x3023;
const EGL_BLUE_SIZE: i32 = 0x3022;
const EGL_ALPHA_SIZE: i32 = 0x3021;
const EGL_NONE: i32 = 0x3038;
const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
const EGL_VERSION_1_2: i32 = 2;
const EGL_VENDOR: i32 = 0x3053;
const EGL_VERSION: i32 = 0x3054;
const EGL_EXTENSIONS: i32 = 0x3055;
const EGL_HEIGHT: i32 = 0x3056;
const EGL_WIDTH: i32 = 0x3057;

type FnGetDisplay = unsafe extern "C" fn(*mut c_void) -> EglDisplay;
type FnInitialize = unsafe extern "C" fn(EglDisplay, *mut i32, *mut i32) -> u32;
type FnGetError = unsafe extern "C" fn() -> i32;
type FnBindApi = unsafe extern "C" fn(u32) -> u32;
type FnChooseConfig =
    unsafe extern "C" fn(EglDisplay, *const i32, *mut EglConfig, i32, *mut i32) -> u32;
type FnCreateWindowSurface =
    unsafe extern "C" fn(EglDisplay, EglConfig, *mut c_void, *const i32) -> EglSurface;
type FnCreateContext =
    unsafe extern "C" fn(EglDisplay, EglConfig, EglContext, *const i32) -> EglContext;
type FnMakeCurrent = unsafe extern "C" fn(EglDisplay, EglSurface, EglSurface, EglContext) -> u32;
type FnSwapBuffers = unsafe extern "C" fn(EglDisplay, EglSurface) -> u32;
type FnSwapInterval = unsafe extern "C" fn(EglDisplay, i32) -> u32;
type FnGetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnDestroySurface = unsafe extern "C" fn(EglDisplay, EglSurface) -> u32;
type FnDestroyContext = unsafe extern "C" fn(EglDisplay, EglContext) -> u32;
type FnTerminate = unsafe extern "C" fn(EglDisplay) -> u32;
type FnQueryString = unsafe extern "C" fn(EglDisplay, i32) -> *const c_char;
type FnQuerySurface = unsafe extern "C" fn(EglDisplay, EglSurface, i32, *mut i32) -> u32;

struct SharedLib {
    handle: *mut c_void,
}

impl SharedLib {
    fn open(names: &[&str]) -> Result<Self, Error> {
        let mut failures = Vec::new();
        for name in names {
            let c_name = CString::new(*name)
                .map_err(|_| Error::InvalidInput("library name must not contain NUL"))?;
            // SAFETY: `c_name` is a valid NUL-terminated string.
            let handle =
                unsafe { libc::dlopen(c_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if !handle.is_null() {
                return Ok(Self { handle });
            }
            // SAFETY: `dlerror` returns a valid C string or null.
            let message = unsafe { last_dl_error() };
            failures.push(format!("{name}: {message}"));
        }
        Err(Error::Egl(format!(
            "failed to load shared library ({})",
            failures.join("; ")
        )))
    }

    unsafe fn sym<T: Copy>(&self, name: &str) -> Result<T, Error> {
        if std::mem::size_of::<T>() != std::mem::size_of::<*mut c_void>() {
            return Err(Error::Egl(format!(
                "symbol {name} has an unexpected function-pointer size"
            )));
        }
        let c_name = CString::new(name)
            .map_err(|_| Error::InvalidInput("symbol name must not contain NUL"))?;
        // SAFETY: handle came from dlopen and name is NUL-terminated.
        let symbol = unsafe { libc::dlsym(self.handle, c_name.as_ptr()) };
        if symbol.is_null() {
            // SAFETY: `dlerror` returns a valid C string or null.
            let message = unsafe { last_dl_error() };
            return Err(Error::Egl(format!("missing symbol {name}: {message}")));
        }
        // SAFETY: size checked above; all loaded symbols are function pointers.
        Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&symbol) })
    }
}

impl Drop for SharedLib {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: handle came from dlopen and is not used after this.
            unsafe {
                libc::dlclose(self.handle);
            }
        }
    }
}

unsafe fn last_dl_error() -> String {
    // SAFETY: `dlerror` returns a pointer owned by libdl or null.
    let err = unsafe { libc::dlerror() };
    if err.is_null() {
        return "unknown dynamic loader error".to_string();
    }
    // SAFETY: non-null dlerror result is a NUL-terminated string valid until next dlerror call.
    unsafe { CStr::from_ptr(err) }
        .to_string_lossy()
        .into_owned()
}

struct EglLibrary {
    _lib: SharedLib,
    get_display: FnGetDisplay,
    initialize: FnInitialize,
    get_error: FnGetError,
    bind_api: FnBindApi,
    choose_config: FnChooseConfig,
    create_window_surface: FnCreateWindowSurface,
    create_context: FnCreateContext,
    make_current: FnMakeCurrent,
    swap_buffers: FnSwapBuffers,
    swap_interval: FnSwapInterval,
    get_proc_address: FnGetProcAddress,
    destroy_surface: FnDestroySurface,
    destroy_context: FnDestroyContext,
    terminate: FnTerminate,
    query_string: FnQueryString,
    query_surface: FnQuerySurface,
}

impl EglLibrary {
    fn load() -> Result<Self, Error> {
        let lib = SharedLib::open(&["libEGL.so.1", "libEGL.so"])?;
        // SAFETY: symbol names match the EGL 1.4/1.5 ABI.
        unsafe {
            Ok(Self {
                get_display: lib.sym("eglGetDisplay")?,
                initialize: lib.sym("eglInitialize")?,
                get_error: lib.sym("eglGetError")?,
                bind_api: lib.sym("eglBindAPI")?,
                choose_config: lib.sym("eglChooseConfig")?,
                create_window_surface: lib.sym("eglCreateWindowSurface")?,
                create_context: lib.sym("eglCreateContext")?,
                make_current: lib.sym("eglMakeCurrent")?,
                swap_buffers: lib.sym("eglSwapBuffers")?,
                swap_interval: lib.sym("eglSwapInterval")?,
                get_proc_address: lib.sym("eglGetProcAddress")?,
                destroy_surface: lib.sym("eglDestroySurface")?,
                destroy_context: lib.sym("eglDestroyContext")?,
                terminate: lib.sym("eglTerminate")?,
                query_string: lib.sym("eglQueryString")?,
                query_surface: lib.sym("eglQuerySurface")?,
                _lib: lib,
            })
        }
    }

    fn error(&self, context: &str) -> Error {
        // SAFETY: function pointer loaded from a live EGL library.
        let code = unsafe { (self.get_error)() };
        Error::Egl(format!("{context} (EGL error 0x{code:04x})"))
    }
}

type FnWlEglCreate = unsafe extern "C" fn(*mut c_void, i32, i32) -> *mut c_void;
type FnWlEglResize = unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32);
type FnWlEglDestroy = unsafe extern "C" fn(*mut c_void);

struct WlEglLibrary {
    _lib: SharedLib,
    create: FnWlEglCreate,
    resize: FnWlEglResize,
    destroy: FnWlEglDestroy,
}

impl WlEglLibrary {
    fn load() -> Result<Self, Error> {
        let lib = SharedLib::open(&["libwayland-egl.so.1", "libwayland-egl.so"])?;
        // SAFETY: symbol names match the libwayland-egl ABI.
        unsafe {
            Ok(Self {
                create: lib.sym("wl_egl_window_create")?,
                resize: lib.sym("wl_egl_window_resize")?,
                destroy: lib.sym("wl_egl_window_destroy")?,
                _lib: lib,
            })
        }
    }
}

/// An EGL OpenGL ES context rendering into a [`Window`].
///
/// The context borrows the window: drop the `GlContext` before the window is
/// dropped. The Wayland display connection is kept alive internally.
pub struct GlContext<'a> {
    egl: EglLibrary,
    wl_egl: WlEglLibrary,
    _conn: WaylandConnection,
    display: EglDisplay,
    surface: EglSurface,
    context: EglContext,
    egl_window: *mut c_void,
    width: i32,
    height: i32,
    _window: PhantomData<&'a Window>,
}

impl<'a> GlContext<'a> {
    /// Create an EGL ES2 window surface and context of the given surface size.
    ///
    /// The context is made current on the calling thread. `width` and `height`
    /// are in surface coordinates (1920x1080 on a fullscreen webOS TV).
    pub fn new(
        connection: &Connection,
        window: &'a Window,
        width: i32,
        height: i32,
    ) -> Result<Self, Error> {
        if width <= 0 || height <= 0 {
            return Err(Error::InvalidInput("GL surface size must be positive"));
        }

        let egl = EglLibrary::load()?;
        let wl_egl = WlEglLibrary::load()?;
        let conn = connection.backend_connection();
        let display_proxy = conn.display();
        // SAFETY: the proxy is a wl_display; `as_ptr` returns its libwayland pointer.
        let native_display = display_proxy.id().as_ptr().cast::<c_void>();

        let egl_window = window.surface_ptr();
        // SAFETY: surface pointer is valid for the lifetime of `window`, which this context borrows.
        let egl_window = unsafe { (wl_egl.create)(egl_window, width, height) };
        if egl_window.is_null() {
            return Err(Error::Egl("wl_egl_window_create returned null".into()));
        }

        let resources = create_resources(&egl, native_display, egl_window);
        let (display, surface, context) = match resources {
            Ok(resources) => resources,
            Err(err) => {
                // SAFETY: egl_window was just created and is not owned elsewhere.
                unsafe { (wl_egl.destroy)(egl_window) };
                return Err(err);
            }
        };

        Ok(Self {
            egl,
            wl_egl,
            _conn: conn,
            display,
            surface,
            context,
            egl_window,
            width,
            height,
            _window: PhantomData,
        })
    }

    /// Current surface width in pixels.
    pub fn width(&self) -> i32 {
        self.width
    }

    /// Current surface height in pixels.
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Resize the EGL window (call after the surface size changes).
    pub fn resize(&mut self, width: i32, height: i32) -> Result<(), Error> {
        if width <= 0 || height <= 0 {
            return Err(Error::InvalidInput("GL surface size must be positive"));
        }
        // SAFETY: egl_window is live and owned by this context.
        unsafe { (self.wl_egl.resize)(self.egl_window, width, height, 0, 0) };
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Make this context current on the calling thread.
    pub fn make_current(&self) -> Result<(), Error> {
        // SAFETY: display, surface and context are live and belong to this context.
        let ok = unsafe {
            (self.egl.make_current)(self.display, self.surface, self.surface, self.context)
        };
        if ok == EGL_FALSE {
            return Err(self.egl.error("eglMakeCurrent failed"));
        }
        Ok(())
    }

    /// Present the rendered frame.
    pub fn swap_buffers(&self) -> Result<(), Error> {
        // SAFETY: display and surface are live and belong to this context.
        let ok = unsafe { (self.egl.swap_buffers)(self.display, self.surface) };
        if ok == EGL_FALSE {
            return Err(self.egl.error("eglSwapBuffers failed"));
        }
        Ok(())
    }

    /// Set the swap interval (0 = no vsync wait, 1 = wait for vblank).
    pub fn set_swap_interval(&self, interval: i32) -> Result<(), Error> {
        if interval < 0 {
            return Err(Error::InvalidInput("swap interval must not be negative"));
        }
        // SAFETY: display is live; the context is expected to be current.
        let ok = unsafe { (self.egl.swap_interval)(self.display, interval) };
        if ok == EGL_FALSE {
            return Err(self.egl.error("eglSwapInterval failed"));
        }
        Ok(())
    }

    fn query_string(&self, name: i32) -> String {
        // SAFETY: display is live and `name` is one of the EGL string enums.
        let pointer = unsafe { (self.egl.query_string)(self.display, name) };
        if pointer.is_null() {
            return String::new();
        }
        // SAFETY: EGL returns a NUL-terminated string owned by the display.
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }

    /// The `EGL_VENDOR` string.
    pub fn vendor(&self) -> String {
        self.query_string(EGL_VENDOR)
    }

    /// The `EGL_VERSION` string.
    pub fn version(&self) -> String {
        self.query_string(EGL_VERSION)
    }

    /// Space-separated EGL display extensions (`EGL_EXTENSIONS`).
    ///
    /// This is where HDR colorspace support would show up, for example
    /// `EGL_EXT_gl_colorspace_bt2020_pq`.
    pub fn extensions(&self) -> String {
        self.query_string(EGL_EXTENSIONS)
    }

    /// The pixel size of the EGL window surface (`eglQuerySurface`).
    ///
    /// This is the buffer size the compositor will scale, not necessarily the
    /// compositor's own output size.
    pub fn surface_size(&self) -> Result<(i32, i32), Error> {
        let mut width = 0;
        // SAFETY: display and surface are live; width is a valid out pointer.
        let ok =
            unsafe { (self.egl.query_surface)(self.display, self.surface, EGL_WIDTH, &mut width) };
        if ok == EGL_FALSE {
            return Err(self.egl.error("eglQuerySurface(EGL_WIDTH) failed"));
        }
        let mut height = 0;
        // SAFETY: display and surface are live; height is a valid out pointer.
        let ok = unsafe {
            (self.egl.query_surface)(self.display, self.surface, EGL_HEIGHT, &mut height)
        };
        if ok == EGL_FALSE {
            return Err(self.egl.error("eglQuerySurface(EGL_HEIGHT) failed"));
        }
        Ok((width, height))
    }

    /// Resolve a GL/GLES entry point through `eglGetProcAddress`.
    ///
    /// Requires the context to be current on the calling thread.
    pub fn proc_address(&self, name: &str) -> Result<*mut c_void, Error> {
        if name.is_empty() {
            return Err(Error::InvalidInput("procedure name must not be empty"));
        }
        if name.contains('\0') {
            return Err(Error::InvalidInput("procedure name must not contain NUL"));
        }
        let c_name =
            CString::new(name).map_err(|_| Error::InvalidInput("invalid procedure name"))?;
        // SAFETY: function pointer loaded from live EGL; c_name is NUL-terminated.
        let pointer = unsafe { (self.egl.get_proc_address)(c_name.as_ptr()) };
        if pointer.is_null() {
            return Err(Error::Egl(format!(
                "eglGetProcAddress({name}) returned null"
            )));
        }
        Ok(pointer)
    }

    /// The raw `EGLDisplay` handle.
    pub fn raw_display(&self) -> *mut c_void {
        self.display
    }

    /// The raw `EGLSurface` handle.
    pub fn raw_surface(&self) -> *mut c_void {
        self.surface
    }

    /// The raw `EGLContext` handle.
    pub fn raw_context(&self) -> *mut c_void {
        self.context
    }
}

fn create_resources(
    egl: &EglLibrary,
    native_display: *mut c_void,
    egl_window: *mut c_void,
) -> Result<(EglDisplay, EglSurface, EglContext), Error> {
    // SAFETY: function pointers come from the live EGL library and arguments are valid.
    let display = unsafe { (egl.get_display)(native_display) };
    if display.is_null() {
        return Err(egl.error("eglGetDisplay returned EGL_NO_DISPLAY"));
    }

    let mut major = 0;
    let mut minor = 0;
    // SAFETY: display is valid; major/minor are valid out pointers.
    let ok = unsafe { (egl.initialize)(display, &mut major, &mut minor) };
    if ok == EGL_FALSE {
        return Err(egl.error("eglInitialize failed"));
    }

    // SAFETY: function pointers come from the live EGL library.
    let ok = unsafe { (egl.bind_api)(EGL_OPENGL_ES_API) };
    if ok == EGL_FALSE {
        // SAFETY: display was initialized by this function.
        unsafe { (egl.terminate)(display) };
        return Err(egl.error("eglBindAPI(EGL_OPENGL_ES_API) failed"));
    }

    let config_attribs = [
        EGL_SURFACE_TYPE,
        EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE,
        EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE,
        8,
        EGL_GREEN_SIZE,
        8,
        EGL_BLUE_SIZE,
        8,
        EGL_ALPHA_SIZE,
        8,
        EGL_NONE,
    ];
    let mut config: EglConfig = ptr::null_mut();
    let mut num_configs = 0;
    // SAFETY: display/config_attribs/config out pointer are valid for this call.
    let ok = unsafe {
        (egl.choose_config)(
            display,
            config_attribs.as_ptr(),
            &mut config,
            1,
            &mut num_configs,
        )
    };
    if ok == EGL_FALSE || num_configs == 0 {
        // SAFETY: display was initialized by this function.
        unsafe { (egl.terminate)(display) };
        return Err(egl.error("eglChooseConfig found no window config"));
    }

    // SAFETY: display and config are valid; egl_window is a wl_egl_window pointer.
    let surface = unsafe { (egl.create_window_surface)(display, config, egl_window, ptr::null()) };
    if surface.is_null() {
        // SAFETY: display was initialized by this function.
        unsafe { (egl.terminate)(display) };
        return Err(egl.error("eglCreateWindowSurface failed"));
    }

    let context_attribs = [EGL_CONTEXT_CLIENT_VERSION, EGL_VERSION_1_2, EGL_NONE];
    // SAFETY: display, config, attribs are valid; null share context.
    let context =
        unsafe { (egl.create_context)(display, config, ptr::null_mut(), context_attribs.as_ptr()) };
    if context.is_null() {
        // SAFETY: surface was created by this function.
        unsafe {
            (egl.destroy_surface)(display, surface);
            (egl.terminate)(display);
        }
        return Err(egl.error("eglCreateContext failed"));
    }

    // SAFETY: all handles are valid and were created by this function.
    let ok = unsafe { (egl.make_current)(display, surface, surface, context) };
    if ok == EGL_FALSE {
        // SAFETY: context and surface were created by this function.
        unsafe {
            (egl.destroy_context)(display, context);
            (egl.destroy_surface)(display, surface);
            (egl.terminate)(display);
        }
        return Err(egl.error("eglMakeCurrent failed"));
    }

    Ok((display, surface, context))
}

impl Drop for GlContext<'_> {
    fn drop(&mut self) {
        // SAFETY: all handles are live and owned by this context; no EGL call is
        // made after the context is dropped.
        unsafe {
            let _ = (self.egl.make_current)(
                self.display,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            );
            let _ = (self.egl.destroy_surface)(self.display, self.surface);
            let _ = (self.egl.destroy_context)(self.display, self.context);
            (self.wl_egl.destroy)(self.egl_window);
        }
    }
}
