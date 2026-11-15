//! A windowless OpenGL context for tools that only render offscreen (the
//! `capture` example). Normally miniquad creates the GL context together with a
//! window in `miniquad::start`; this creates one with CGL instead, so no window
//! opens, nothing appears in the Dock and focus isn't stolen.
//!
//! macOS only. The default framebuffer of this context is unusable, so render
//! into a texture (`Renderer::new_capture_target` + `set_render_target`) and
//! never begin miniquad's default pass (it asks the window for its size).

use miniquad::{GlContext, RenderingBackend};
use std::ffi::{CString, c_char, c_int, c_void};

type CglPixelFormat = *mut c_void;
type CglContext = *mut c_void;
type CglError = c_int;

// CGLPixelFormatAttribute values from <OpenGL/CGLTypes.h>.
const PFA_ACCELERATED: c_int = 73;
const PFA_OPENGL_PROFILE: c_int = 99;
const OPENGL_PROFILE_3_2_CORE: c_int = 0x3200;
const PFA_COLOR_SIZE: c_int = 8;
const PFA_ALPHA_SIZE: c_int = 11;
const PFA_DEPTH_SIZE: c_int = 12;
const PFA_STENCIL_SIZE: c_int = 13;

const RTLD_LAZY: c_int = 1;
const OPENGL_FRAMEWORK: &str =
    "/System/Library/Frameworks/OpenGL.framework/Versions/Current/OpenGL";

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(
        attribs: *const c_int,
        pix: *mut CglPixelFormat,
        npix: *mut c_int,
    ) -> CglError;
    fn CGLCreateContext(pix: CglPixelFormat, share: CglContext, ctx: *mut CglContext) -> CglError;
    fn CGLDestroyPixelFormat(pix: CglPixelFormat) -> CglError;
    fn CGLSetCurrentContext(ctx: CglContext) -> CglError;
}

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// Creates a windowless OpenGL 3.2 core context (the same profile miniquad uses
/// on macOS), makes it current on this thread and returns a miniquad backend
/// for it. The context lives until the process exits.
pub fn headless_gl_context() -> Result<Box<dyn RenderingBackend>, String> {
    let attribs = [
        PFA_ACCELERATED,
        PFA_OPENGL_PROFILE,
        OPENGL_PROFILE_3_2_CORE,
        PFA_COLOR_SIZE,
        24,
        PFA_ALPHA_SIZE,
        8,
        PFA_DEPTH_SIZE,
        24,
        PFA_STENCIL_SIZE,
        8,
        0,
    ];
    // SAFETY: plain CGL calls with valid out-pointers and a 0-terminated
    // attribute list; every handle is checked before it is used.
    unsafe {
        let mut pix: CglPixelFormat = std::ptr::null_mut();
        let mut npix: c_int = 0;
        let err = CGLChoosePixelFormat(attribs.as_ptr(), &mut pix, &mut npix);
        if err != 0 || pix.is_null() {
            return Err(format!("CGLChoosePixelFormat failed (error {err})"));
        }
        let mut ctx: CglContext = std::ptr::null_mut();
        let err = CGLCreateContext(pix, std::ptr::null_mut(), &mut ctx);
        CGLDestroyPixelFormat(pix);
        if err != 0 || ctx.is_null() {
            return Err(format!("CGLCreateContext failed (error {err})"));
        }
        let err = CGLSetCurrentContext(ctx);
        if err != 0 {
            return Err(format!("CGLSetCurrentContext failed (error {err})"));
        }

        // Look the GL functions up the same way miniquad's macOS backend does.
        let path = CString::new(OPENGL_FRAMEWORK).unwrap();
        let lib = dlopen(path.as_ptr(), RTLD_LAZY);
        if lib.is_null() {
            return Err(format!("could not open {OPENGL_FRAMEWORK}"));
        }
        miniquad::gl::load_gl_funcs(|name| {
            let name = CString::new(name).unwrap();
            let symbol = dlsym(lib, name.as_ptr());
            if symbol.is_null() {
                None
            } else {
                Some(std::mem::transmute::<*mut c_void, unsafe extern "C" fn()>(
                    symbol,
                ))
            }
        });
    }
    Ok(Box::new(GlContext::new()))
}
