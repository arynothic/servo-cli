//! Choosing and checking the OpenGL implementation Servo renders with.

use std::path::Path;

use dpi::PhysicalSize;
use gleam::gl;
use servo::{RenderingContext, SoftwareRenderingContext};

const MESA_VENDOR_FILES: [&str; 2] =
    ["/usr/share/glvnd/egl_vendor.d/50_mesa.json", "/etc/glvnd/egl_vendor.d/50_mesa.json"];

/// Prefer Mesa's software renderer, which starts faster than a GPU driver and leaves a
/// sleeping GPU alone. Variables the user already set win.
///
/// # Safety
///
/// Changes environment variables, so call it at the start of `main`, before any threads.
pub unsafe fn configure_gl_environment() {
    if !cfg!(target_os = "linux") {
        return;
    }
    // Mesa's warnings about unused GPUs would land in the middle of the user's terminal.
    let mut defaults = vec![("LIBGL_ALWAYS_SOFTWARE", "1"), ("LP_NUM_THREADS", "2"), ("EGL_LOG_LEVEL", "fatal")];
    if let Some(file) = MESA_VENDOR_FILES.iter().find(|f| Path::new(f).exists()) {
        defaults.push(("__EGL_VENDOR_LIBRARY_FILENAMES", file));
    }
    for (name, value) in defaults {
        if std::env::var_os(name).is_none() {
            // SAFETY: the caller guarantees there are no other threads.
            unsafe { std::env::set_var(name, value) };
        }
    }
}

#[derive(Clone, Debug)]
pub struct GlReport {
    pub renderer: String,
    pub version: String,
}

/// Create and drop a rendering context, as Servo will.
pub fn probe_gl() -> Result<GlReport, String> {
    let context = create(64, 64)?;
    let api = context.gleam_gl_api();
    Ok(GlReport { renderer: api.get_string(gl::RENDERER), version: api.get_string(gl::VERSION) })
}

pub(crate) fn create(width: u32, height: u32) -> Result<SoftwareRenderingContext, String> {
    let context = SoftwareRenderingContext::new(PhysicalSize::new(width.max(1), height.max(1)))
        .and_then(|context| context.make_current().map(|()| context));
    context.map_err(|error| {
        format!(
            "Could not start the renderer ({error:?}). Servo needs EGL: install Mesa \
             (Arch: mesa, Debian/Ubuntu: libegl1 libegl-mesa0, Fedora: mesa-libEGL). \
             Run with --doctor for details."
        )
    })
}
