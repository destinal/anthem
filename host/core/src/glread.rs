//! A dma-buf's pixels read with the graphics card, for those who want pixels of a display that gives dma-bufs only:
//! the VNC socket a run serves for a machine on QEMU's D-Bus display, and its screenshots. (QEMU's D-Bus display with
//! GL hands every listener the picture as a dma-buf; Anthem's window draws that as it is, and this reads it back only
//! while a pixel reader wants it.)
//!
//! EGL and OpenGL ES are loaded when first needed (libEGL.so.1, libGLESv2.so.2), so Anthem has no link to them: a
//! context with no surface on the graphics card that has the render node QEMU renders with (EGL_EXT_device_query),
//! or on EGL's surfaceless platform where devices are not listed. The buffer is imported with
//! EGL_EXT_image_dma_buf_import(_modifiers), drawn into nothing, and read with glReadPixels from a framebuffer it backs.
//!
//! A buffer the driver imports but cannot read as a 2D texture (NVIDIA's, with linear ones: the guest's own scanout
//! buffers, Venus device memory a guest scans out directly) is drawn as an external texture
//! (GL_OES_EGL_image_external, which that driver reads) into a framebuffer of this side's, and read from there; where
//! that fails too, a linear one is read through a mapping of it (`read_mapped`: slow on such buffers).

use anyhow::{bail, Result};
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::fd::RawFd;

type EGLDisplay = *mut c_void;
type EGLContext = *mut c_void;
type EGLImage = *mut c_void;
type EGLint = i32;

const EGL_NONE: EGLint = 0x3038;
const EGL_WIDTH: EGLint = 0x3057;
const EGL_HEIGHT: EGLint = 0x3056;
const EGL_EXTENSIONS: EGLint = 0x3055;
const EGL_OPENGL_ES_API: u32 = 0x30A0;
const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;
const EGL_PLATFORM_DEVICE_EXT: u32 = 0x313F;
const EGL_PLATFORM_SURFACELESS_MESA: u32 = 0x31DD;
const EGL_DRM_RENDER_NODE_FILE_EXT: EGLint = 0x3377;
const EGL_DRM_DEVICE_FILE_EXT: EGLint = 0x3233;
const EGL_LINUX_DMA_BUF_EXT: u32 = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: EGLint = 0x3271;
const EGL_DMA_BUF_PLANE0_FD_EXT: EGLint = 0x3272;
const EGL_DMA_BUF_PLANE0_OFFSET_EXT: EGLint = 0x3273;
const EGL_DMA_BUF_PLANE0_PITCH_EXT: EGLint = 0x3274;
const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: EGLint = 0x3443;
const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: EGLint = 0x3444;
const DRM_FORMAT_MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;
const DRM_FORMAT_MOD_LINEAR: u64 = 0;
// linux/dma-buf.h: DMA_BUF_IOCTL_SYNC, _IOW('b', 0, struct dma_buf_sync { __u64 flags; })
const DMA_BUF_IOCTL_SYNC: u64 = 0x4008_6200;
const DMA_BUF_SYNC_READ: u64 = 1;
const DMA_BUF_SYNC_START: u64 = 0;
const DMA_BUF_SYNC_END: u64 = 4;

const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_RGBA: u32 = 0x1908;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_PACK_ALIGNMENT: u32 = 0x0D05;
const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_NEAREST: i32 = 0x2600;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_FLOAT: u32 = 0x1406;
const GL_TRIANGLE_STRIP: u32 = 0x0005;
const GL_NO_ERROR: u32 = 0;

// DRM fourccs of the pictures QEMU gives (little-endian words: the bytes in memory are the name's letters reversed)
const XR24: u32 = u32::from_le_bytes(*b"XR24");
const AR24: u32 = u32::from_le_bytes(*b"AR24");
const XB24: u32 = u32::from_le_bytes(*b"XB24");
const AB24: u32 = u32::from_le_bytes(*b"AB24");

#[allow(non_snake_case, dead_code)]
struct Gl {
    eglGetProcAddress: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    eglInitialize: unsafe extern "C" fn(EGLDisplay, *mut EGLint, *mut EGLint) -> u32,
    eglTerminate: unsafe extern "C" fn(EGLDisplay) -> u32,
    eglQueryString: unsafe extern "C" fn(EGLDisplay, EGLint) -> *const c_char,
    eglBindAPI: unsafe extern "C" fn(u32) -> u32,
    eglCreateContext: unsafe extern "C" fn(EGLDisplay, *mut c_void, EGLContext, *const EGLint) -> EGLContext,
    eglDestroyContext: unsafe extern "C" fn(EGLDisplay, EGLContext) -> u32,
    eglMakeCurrent: unsafe extern "C" fn(EGLDisplay, *mut c_void, *mut c_void, EGLContext) -> u32,
    eglGetError: unsafe extern "C" fn() -> EGLint,
    eglGetPlatformDisplayEXT: unsafe extern "C" fn(u32, *mut c_void, *const EGLint) -> EGLDisplay,
    eglQueryDevicesEXT: Option<unsafe extern "C" fn(EGLint, *mut *mut c_void, *mut EGLint) -> u32>,
    eglQueryDeviceStringEXT: Option<unsafe extern "C" fn(*mut c_void, EGLint) -> *const c_char>,
    eglCreateImageKHR: unsafe extern "C" fn(EGLDisplay, EGLContext, u32, *mut c_void, *const EGLint) -> EGLImage,
    eglDestroyImageKHR: unsafe extern "C" fn(EGLDisplay, EGLImage) -> u32,
    glEGLImageTargetTexture2DOES: unsafe extern "C" fn(u32, EGLImage),
    glGenTextures: unsafe extern "C" fn(i32, *mut u32),
    glDeleteTextures: unsafe extern "C" fn(i32, *const u32),
    glBindTexture: unsafe extern "C" fn(u32, u32),
    glGenFramebuffers: unsafe extern "C" fn(i32, *mut u32),
    glDeleteFramebuffers: unsafe extern "C" fn(i32, *const u32),
    glBindFramebuffer: unsafe extern "C" fn(u32, u32),
    glFramebufferTexture2D: unsafe extern "C" fn(u32, u32, u32, u32, i32),
    glCheckFramebufferStatus: unsafe extern "C" fn(u32) -> u32,
    glPixelStorei: unsafe extern "C" fn(u32, i32),
    glReadPixels: unsafe extern "C" fn(i32, i32, i32, i32, u32, u32, *mut c_void),
    glFinish: unsafe extern "C" fn(),
    glGetError: unsafe extern "C" fn() -> u32,
    glTexImage2D: unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void),
    glTexParameteri: unsafe extern "C" fn(u32, u32, i32),
    glViewport: unsafe extern "C" fn(i32, i32, i32, i32),
    glCreateShader: unsafe extern "C" fn(u32) -> u32,
    glShaderSource: unsafe extern "C" fn(u32, i32, *const *const c_char, *const i32),
    glCompileShader: unsafe extern "C" fn(u32),
    glGetShaderiv: unsafe extern "C" fn(u32, u32, *mut i32),
    glDeleteShader: unsafe extern "C" fn(u32),
    glCreateProgram: unsafe extern "C" fn() -> u32,
    glAttachShader: unsafe extern "C" fn(u32, u32),
    glBindAttribLocation: unsafe extern "C" fn(u32, u32, *const c_char),
    glLinkProgram: unsafe extern "C" fn(u32),
    glGetProgramiv: unsafe extern "C" fn(u32, u32, *mut i32),
    glDeleteProgram: unsafe extern "C" fn(u32),
    glUseProgram: unsafe extern "C" fn(u32),
    glGetUniformLocation: unsafe extern "C" fn(u32, *const c_char) -> i32,
    glUniform1i: unsafe extern "C" fn(i32, i32),
    glVertexAttribPointer: unsafe extern "C" fn(u32, i32, u32, u8, i32, *const c_void),
    glEnableVertexAttribArray: unsafe extern "C" fn(u32),
    glDrawArrays: unsafe extern "C" fn(u32, i32, i32),
}

unsafe fn sym(lib: *mut c_void, name: &str) -> Result<*mut c_void> {
    let n = CString::new(name).unwrap();
    let p = libc::dlsym(lib, n.as_ptr());
    if p.is_null() {
        bail!("{name} is missing");
    }
    Ok(p)
}

impl Gl {
    // (each symbol's type is the field's it goes to)
    #[allow(clippy::missing_transmute_annotations)]
    unsafe fn load() -> Result<Gl> {
        let egl = libc::dlopen(c"libEGL.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if egl.is_null() {
            bail!("no libEGL.so.1 on this computer");
        }
        let gles = libc::dlopen(c"libGLESv2.so.2".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if gles.is_null() {
            bail!("no libGLESv2.so.2 on this computer");
        }
        let gpa: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(sym(egl, "eglGetProcAddress")?);
        let ext = |name: &str| -> Result<*mut c_void> {
            let n = CString::new(name).unwrap();
            let p = gpa(n.as_ptr());
            if p.is_null() {
                bail!("{name} is missing (the graphics driver's EGL lacks its extension)");
            }
            Ok(p)
        };
        let opt = |name: &str| ext(name).ok();
        macro_rules! f {
            ($lib:expr, $n:literal) => {
                std::mem::transmute(sym($lib, $n)?)
            };
        }
        Ok(Gl {
            eglGetProcAddress: gpa,
            eglInitialize: f!(egl, "eglInitialize"),
            eglTerminate: f!(egl, "eglTerminate"),
            eglQueryString: f!(egl, "eglQueryString"),
            eglBindAPI: f!(egl, "eglBindAPI"),
            eglCreateContext: f!(egl, "eglCreateContext"),
            eglDestroyContext: f!(egl, "eglDestroyContext"),
            eglMakeCurrent: f!(egl, "eglMakeCurrent"),
            eglGetError: f!(egl, "eglGetError"),
            eglGetPlatformDisplayEXT: std::mem::transmute(ext("eglGetPlatformDisplayEXT")?),
            eglQueryDevicesEXT: opt("eglQueryDevicesEXT").map(|p| std::mem::transmute(p)),
            eglQueryDeviceStringEXT: opt("eglQueryDeviceStringEXT").map(|p| std::mem::transmute(p)),
            eglCreateImageKHR: std::mem::transmute(ext("eglCreateImageKHR")?),
            eglDestroyImageKHR: std::mem::transmute(ext("eglDestroyImageKHR")?),
            glEGLImageTargetTexture2DOES: std::mem::transmute(ext("glEGLImageTargetTexture2DOES")?),
            glGenTextures: f!(gles, "glGenTextures"),
            glDeleteTextures: f!(gles, "glDeleteTextures"),
            glBindTexture: f!(gles, "glBindTexture"),
            glGenFramebuffers: f!(gles, "glGenFramebuffers"),
            glDeleteFramebuffers: f!(gles, "glDeleteFramebuffers"),
            glBindFramebuffer: f!(gles, "glBindFramebuffer"),
            glFramebufferTexture2D: f!(gles, "glFramebufferTexture2D"),
            glCheckFramebufferStatus: f!(gles, "glCheckFramebufferStatus"),
            glPixelStorei: f!(gles, "glPixelStorei"),
            glReadPixels: f!(gles, "glReadPixels"),
            glFinish: f!(gles, "glFinish"),
            glGetError: f!(gles, "glGetError"),
            glTexImage2D: f!(gles, "glTexImage2D"),
            glTexParameteri: f!(gles, "glTexParameteri"),
            glViewport: f!(gles, "glViewport"),
            glCreateShader: f!(gles, "glCreateShader"),
            glShaderSource: f!(gles, "glShaderSource"),
            glCompileShader: f!(gles, "glCompileShader"),
            glGetShaderiv: f!(gles, "glGetShaderiv"),
            glDeleteShader: f!(gles, "glDeleteShader"),
            glCreateProgram: f!(gles, "glCreateProgram"),
            glAttachShader: f!(gles, "glAttachShader"),
            glBindAttribLocation: f!(gles, "glBindAttribLocation"),
            glLinkProgram: f!(gles, "glLinkProgram"),
            glGetProgramiv: f!(gles, "glGetProgramiv"),
            glDeleteProgram: f!(gles, "glDeleteProgram"),
            glUseProgram: f!(gles, "glUseProgram"),
            glGetUniformLocation: f!(gles, "glGetUniformLocation"),
            glUniform1i: f!(gles, "glUniform1i"),
            glVertexAttribPointer: f!(gles, "glVertexAttribPointer"),
            glEnableVertexAttribArray: f!(gles, "glEnableVertexAttribArray"),
            glDrawArrays: f!(gles, "glDrawArrays"),
        })
    }
}

/// Reads dma-bufs back; its context is current on the thread that made it, which is the one to use it.
pub struct Reader {
    gl: Gl,
    dpy: EGLDisplay,
    ctx: EGLContext,
    /// the buffer imported last, kept while it is the same one (QEMU gives a new one on a new scanout)
    held: Option<Held>,
    /// the program that draws an external texture (made when first needed; 0: none yet, u32::MAX: none here)
    external: u32,
    /// the buffer of this serial was found unreadable with GL: read through its mapping
    mapped: Option<u64>,
}

/// A buffer imported: its image, the texture made of it, and the framebuffer read from. `external`: the texture is
/// an external one, drawn into `target` (backing the framebuffer) before each read.
struct Held {
    serial: u64,
    image: EGLImage,
    tex: u32,
    fb: u32,
    external: bool,
    target: u32,
}

/// The layout of a dma-buf to read (one plane).
pub struct Buf {
    pub fd: RawFd,
    /// the part read: x, y, width, height of the buffer (y in the buffer's row order)
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// the buffer: its first row's place in the dma-buf, its row length, its size in pixels
    pub offset: u32,
    pub stride: u32,
    pub backing_width: u32,
    pub backing_height: u32,
    pub fourcc: u32,
    pub modifier: u64,
    pub y0_top: bool,
    /// the same number for the same buffer: imported once
    pub serial: u64,
}

impl Buf {
    /// The part's first row in the buffer's own order (its y counts from the picture's top: from the buffer's last
    /// row where the buffer is upside down).
    pub fn first_row(&self) -> u32 {
        if self.y0_top {
            self.backing_height.saturating_sub(self.y).saturating_sub(self.height)
        } else {
            self.y
        }
    }
}

impl Reader {
    /// On the graphics card with `render_node` (QEMU's rendernode=), or the first one EGL has.
    pub fn new(render_node: Option<&str>) -> Result<Reader> {
        unsafe {
            let gl = Gl::load()?;
            let dpy = Self::display(&gl, render_node)?;
            let (mut maj, mut min) = (0, 0);
            if (gl.eglInitialize)(dpy, &mut maj, &mut min) == 0 {
                bail!("EGL did not start (error {:#x})", (gl.eglGetError)());
            }
            let exts = CStr::from_ptr((gl.eglQueryString)(dpy, EGL_EXTENSIONS)).to_string_lossy().to_string();
            for need in ["EGL_EXT_image_dma_buf_import", "EGL_KHR_surfaceless_context"] {
                if !exts.split(' ').any(|e| e == need) {
                    (gl.eglTerminate)(dpy);
                    bail!("the graphics driver's EGL has no {need}");
                }
            }
            (gl.eglBindAPI)(EGL_OPENGL_ES_API);
            let attrs = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
            let ctx = (gl.eglCreateContext)(dpy, std::ptr::null_mut(), std::ptr::null_mut(), attrs.as_ptr());
            if ctx.is_null() {
                (gl.eglTerminate)(dpy);
                bail!("no OpenGL ES context (error {:#x})", (gl.eglGetError)());
            }
            if (gl.eglMakeCurrent)(dpy, std::ptr::null_mut(), std::ptr::null_mut(), ctx) == 0 {
                (gl.eglDestroyContext)(dpy, ctx);
                (gl.eglTerminate)(dpy);
                bail!("the context could not be made current (error {:#x})", (gl.eglGetError)());
            }
            Ok(Reader { gl, dpy, ctx, held: None, mapped: None, external: 0 })
        }
    }

    unsafe fn display(gl: &Gl, render_node: Option<&str>) -> Result<EGLDisplay> {
        if let (Some(query), Some(name)) = (gl.eglQueryDevicesEXT, gl.eglQueryDeviceStringEXT) {
            let mut devices = [std::ptr::null_mut(); 16];
            let mut n = 0;
            if query(devices.len() as EGLint, devices.as_mut_ptr(), &mut n) != 0 {
                let file = |d: *mut c_void, what: EGLint| {
                    let p = name(d, what);
                    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().to_string())
                };
                // the device whose render node is QEMU's (a DRM device at all, without one named)
                let pick = devices[..n.max(0) as usize].iter().copied().find(|&d| match render_node {
                    Some(r) => file(d, EGL_DRM_RENDER_NODE_FILE_EXT).as_deref() == Some(r),
                    None => file(d, EGL_DRM_DEVICE_FILE_EXT).is_some(),
                });
                if let Some(d) = pick {
                    let dpy = (gl.eglGetPlatformDisplayEXT)(EGL_PLATFORM_DEVICE_EXT, d, [EGL_NONE].as_ptr());
                    if !dpy.is_null() {
                        return Ok(dpy);
                    }
                }
            }
        }
        let dpy = (gl.eglGetPlatformDisplayEXT)(EGL_PLATFORM_SURFACELESS_MESA, std::ptr::null_mut(), [EGL_NONE].as_ptr());
        if dpy.is_null() {
            bail!("EGL has neither the graphics card of {} nor a surfaceless display", render_node.unwrap_or("QEMU"));
        }
        Ok(dpy)
    }

    /// The buffer's pixels as blue, green, red, nothing (Qt's RGB32, VNC's usual), top row first, into `to`
    /// (resized to width * height * 4).
    pub fn read(&mut self, b: &Buf, to: &mut Vec<u8>) -> Result<()> {
        if ![XR24, AR24, XB24, AB24].contains(&b.fourcc) {
            bail!("pixel format {:#x} is not read here", b.fourcc);
        }
        if self.mapped == Some(b.serial) {
            return read_mapped(b, to);
        }
        match self.read_gl(b, to) {
            Err(_) if b.modifier == DRM_FORMAT_MOD_LINEAR => {
                self.mapped = Some(b.serial);
                read_mapped(b, to)
            }
            r => r,
        }
    }

    fn read_gl(&mut self, b: &Buf, to: &mut Vec<u8>) -> Result<()> {
        unsafe {
            if self.held.as_ref().map(|h| h.serial) != Some(b.serial) {
                self.forget();
                let g = &self.gl;
                let mut a = vec![
                    EGL_WIDTH,
                    b.backing_width as EGLint,
                    EGL_HEIGHT,
                    b.backing_height as EGLint,
                    EGL_LINUX_DRM_FOURCC_EXT,
                    b.fourcc as EGLint,
                    EGL_DMA_BUF_PLANE0_FD_EXT,
                    b.fd,
                    EGL_DMA_BUF_PLANE0_OFFSET_EXT,
                    b.offset as EGLint,
                    EGL_DMA_BUF_PLANE0_PITCH_EXT,
                    b.stride as EGLint,
                ];
                if b.modifier != DRM_FORMAT_MOD_INVALID {
                    a.extend([
                        EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,
                        b.modifier as u32 as EGLint,
                        EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT,
                        (b.modifier >> 32) as u32 as EGLint,
                    ]);
                }
                a.push(EGL_NONE);
                let img = (g.eglCreateImageKHR)(self.dpy, std::ptr::null_mut(), EGL_LINUX_DMA_BUF_EXT, std::ptr::null_mut(), a.as_ptr());
                if img.is_null() {
                    bail!("the dma-buf could not be imported (EGL error {:#x})", (g.eglGetError)());
                }
                let (mut tex, mut fb) = (0, 0);
                (g.glGenTextures)(1, &mut tex);
                (g.glBindTexture)(GL_TEXTURE_2D, tex);
                (g.glEGLImageTargetTexture2DOES)(GL_TEXTURE_2D, img);
                (g.glGenFramebuffers)(1, &mut fb);
                (g.glBindFramebuffer)(GL_FRAMEBUFFER, fb);
                (g.glFramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                self.held = Some(Held { serial: b.serial, image: img, tex, fb, external: false, target: 0 });
                if (g.glCheckFramebufferStatus)(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
                    if let Err(e) = self.read_external(b) {
                        // Do not cache an incomplete framebuffer for this serial.
                        self.forget();
                        return Err(e);
                    }
                }
            }
            let g = &self.gl;
            let (w, h) = (b.width as usize, b.height as usize);
            if self.held.as_ref().is_some_and(|h| h.external) {
                self.draw_external(b);
            }
            to.resize(w * h * 4, 0);
            (g.glPixelStorei)(GL_PACK_ALIGNMENT, 4);
            (g.glReadPixels)(
                b.x as i32,
                b.first_row() as i32,
                w as i32,
                h as i32,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                to.as_mut_ptr() as *mut c_void,
            );
            (g.glFinish)();
            let error = (g.glGetError)();
            if error != GL_NO_ERROR {
                self.forget();
                bail!("the dma-buf read failed (GL error {error:#x})");
            }
            // red, green, blue, alpha in memory to blue, green, red, nothing; rows in the buffer's order (GL's row 0
            // is the buffer's first). Seen on QEMU's virgl scanouts: y0_top set, and the buffer's first row the
            // picture's bottom one (y0_top names the GL texture's sense: its y = 0, at the bottom in GL, is the top)
            for px in to.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 0;
            }
            if b.y0_top {
                let row = w * 4;
                for y in 0..h / 2 {
                    let (top, bottom) = to.split_at_mut((h - 1 - y) * row);
                    top[y * row..(y + 1) * row].swap_with_slice(&mut bottom[..row]);
                }
            }
        }
        Ok(())
    }

    /// The buffer held cannot back a framebuffer: its image as an external texture instead, drawn into a texture
    /// of this side's that does.
    unsafe fn read_external(&mut self, b: &Buf) -> Result<()> {
        let program = self.external_program();
        let g = &self.gl;
        let Some(h) = self.held.as_mut() else { bail!("nothing imported") };
        if program == 0 {
            bail!("the dma-buf cannot be read as a framebuffer, nor drawn as an external texture");
        }
        while (g.glGetError)() != GL_NO_ERROR {}
        (g.glBindTexture)(GL_TEXTURE_2D, 0);
        (g.glDeleteTextures)(1, &h.tex);
        (g.glGenTextures)(1, &mut h.tex);
        (g.glBindTexture)(GL_TEXTURE_EXTERNAL_OES, h.tex);
        (g.glEGLImageTargetTexture2DOES)(GL_TEXTURE_EXTERNAL_OES, h.image);
        (g.glTexParameteri)(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        (g.glTexParameteri)(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        let e = (g.glGetError)();
        (g.glGenTextures)(1, &mut h.target);
        (g.glBindTexture)(GL_TEXTURE_2D, h.target);
        (g.glTexImage2D)(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as i32,
            b.backing_width as i32,
            b.backing_height as i32,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            std::ptr::null(),
        );
        (g.glFramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, h.target, 0);
        h.external = true;
        if e != GL_NO_ERROR || (g.glCheckFramebufferStatus)(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
            self.forget();
            bail!("the dma-buf cannot be read as a framebuffer, nor drawn as an external texture (GL error {e:#x})");
        }
        Ok(())
    }

    /// The held external texture drawn into its framebuffer, row for row (the framebuffer's row 0 the buffer's first).
    unsafe fn draw_external(&self, b: &Buf) {
        let g = &self.gl;
        let Some(h) = self.held.as_ref() else { return };
        // two triangles over the whole framebuffer: x, y, then the texture's s, t
        static QUAD: [f32; 16] = [-1., -1., 0., 0., 1., -1., 1., 0., -1., 1., 0., 1., 1., 1., 1., 1.];
        (g.glViewport)(0, 0, b.backing_width as i32, b.backing_height as i32);
        (g.glUseProgram)(self.external);
        (g.glBindTexture)(GL_TEXTURE_EXTERNAL_OES, h.tex);
        (g.glUniform1i)((g.glGetUniformLocation)(self.external, c"tex".as_ptr()), 0);
        (g.glVertexAttribPointer)(0, 2, GL_FLOAT, 0, 16, QUAD.as_ptr() as *const c_void);
        (g.glVertexAttribPointer)(1, 2, GL_FLOAT, 0, 16, QUAD[2..].as_ptr() as *const c_void);
        (g.glEnableVertexAttribArray)(0);
        (g.glEnableVertexAttribArray)(1);
        (g.glDrawArrays)(GL_TRIANGLE_STRIP, 0, 4);
    }

    /// The program drawing an external texture, made once; 0 where this GL cannot.
    unsafe fn external_program(&mut self) -> u32 {
        if self.external == u32::MAX {
            return 0;
        }
        if self.external != 0 {
            return self.external;
        }
        let g = &self.gl;
        let shader = |kind: u32, text: &CStr| -> u32 {
            let s = (g.glCreateShader)(kind);
            let p = text.as_ptr();
            (g.glShaderSource)(s, 1, &p, std::ptr::null());
            (g.glCompileShader)(s);
            let mut ok = 0;
            (g.glGetShaderiv)(s, GL_COMPILE_STATUS, &mut ok);
            if ok == 0 {
                (g.glDeleteShader)(s);
                return 0;
            }
            s
        };
        let vs = shader(
            GL_VERTEX_SHADER,
            c"attribute vec2 pos; attribute vec2 uv; varying vec2 v;
void main() { v = uv; gl_Position = vec4(pos, 0.0, 1.0); }",
        );
        let fs = shader(
            GL_FRAGMENT_SHADER,
            c"#extension GL_OES_EGL_image_external : require
precision mediump float; uniform samplerExternalOES tex; varying vec2 v;
void main() { gl_FragColor = texture2D(tex, v); }",
        );
        let mut ok = 0;
        let p = (g.glCreateProgram)();
        if vs != 0 && fs != 0 {
            (g.glAttachShader)(p, vs);
            (g.glAttachShader)(p, fs);
            (g.glBindAttribLocation)(p, 0, c"pos".as_ptr());
            (g.glBindAttribLocation)(p, 1, c"uv".as_ptr());
            (g.glLinkProgram)(p);
            (g.glGetProgramiv)(p, GL_LINK_STATUS, &mut ok);
        }
        for s in [vs, fs] {
            if s != 0 {
                (g.glDeleteShader)(s);
            }
        }
        if ok == 0 {
            (g.glDeleteProgram)(p);
            self.external = u32::MAX;
            return 0;
        }
        self.external = p;
        p
    }

    fn forget(&mut self) {
        if let Some(h) = self.held.take() {
            unsafe {
                (self.gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
                (self.gl.glDeleteFramebuffers)(1, &h.fb);
                (self.gl.glDeleteTextures)(1, &h.tex);
                if h.target != 0 {
                    (self.gl.glDeleteTextures)(1, &h.target);
                }
                (self.gl.eglDestroyImageKHR)(self.dpy, h.image);
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.forget();
        unsafe {
            (self.gl.eglMakeCurrent)(self.dpy, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            (self.gl.eglDestroyContext)(self.dpy, self.ctx);
            (self.gl.eglTerminate)(self.dpy);
        }
    }
}

/// A linear one-plane buffer's pixels read with the processor through a mapping of the dma-buf (the kernel told
/// the read begins and ends, for buffers whose memory is cached): as `Reader::read` gives them.
pub fn read_mapped(b: &Buf, to: &mut Vec<u8>) -> Result<()> {
    to.resize(b.width as usize * b.height as usize * 4, 0);
    read_mapped_into(b, to)
}

/// `read_mapped` into `to` (width * height * 4 bytes at least).
pub fn read_mapped_into(b: &Buf, to: &mut [u8]) -> Result<()> {
    if ![XR24, AR24, XB24, AB24].contains(&b.fourcc) || b.modifier != DRM_FORMAT_MOD_LINEAR {
        bail!("only linear 32-bit buffers are read through a mapping");
    }
    let (w, h, stride) = (b.width as usize, b.height as usize, b.stride as usize);
    let (x, first) = (b.x as usize, b.first_row() as usize);
    if stride < (x + w) * 4 {
        bail!("a stride of {stride} for {} pixels", x + w);
    }
    let len = b.offset as usize + stride * (first + h);
    if to.len() < w * h * 4 {
        bail!("no room for the picture");
    }
    unsafe {
        let at = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, b.fd, 0);
        if at == libc::MAP_FAILED {
            bail!("the dma-buf could not be mapped: {}", std::io::Error::last_os_error());
        }
        let sync = |flags: u64| libc::ioctl(b.fd, DMA_BUF_IOCTL_SYNC as _, &flags);
        sync(DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ);
        let src = &std::slice::from_raw_parts(at as *const u8, len)[b.offset as usize..];
        // XR24 and AR24 are blue, green, red, x in memory already; XB24 and AB24 red first
        let swap = b.fourcc == XB24 || b.fourcc == AB24;
        for y in 0..h {
            let from = first + if b.y0_top { h - 1 - y } else { y };
            let row = &src[from * stride + x * 4..from * stride + (x + w) * 4];
            let dst = &mut to[y * w * 4..(y + 1) * w * 4];
            dst.copy_from_slice(row);
            for px in dst.chunks_exact_mut(4) {
                if swap {
                    px.swap(0, 2);
                }
                px[3] = 0;
            }
        }
        sync(DMA_BUF_SYNC_END | DMA_BUF_SYNC_READ);
        libc::munmap(at, len);
    }
    Ok(())
}

pub fn fourcc_name(f: u32) -> String {
    String::from_utf8_lossy(&f.to_le_bytes()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};

    #[test]
    fn linear_readback_respects_offset_crop_and_orientation() {
        let fd = unsafe { libc::memfd_create(c"test".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0);
        let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
        file.write_all(&[0; 4]).unwrap();
        for row in 0..3 {
            file.write_all(&[0, 0, 0, 0, row, 2, 3, 255, 0, 0, 0, 0]).unwrap();
        }
        let mut b = Buf {
            fd: file.as_raw_fd(),
            x: 1,
            y: 0,
            width: 1,
            height: 2,
            offset: 4,
            stride: 12,
            backing_width: 3,
            backing_height: 3,
            fourcc: XR24,
            modifier: DRM_FORMAT_MOD_LINEAR,
            y0_top: false,
            serial: 1,
        };
        let mut pixels = Vec::new();
        read_mapped(&b, &mut pixels).unwrap();
        assert_eq!(pixels, [0, 2, 3, 0, 1, 2, 3, 0]);
        b.y0_top = true;
        b.fourcc = XB24;
        read_mapped(&b, &mut pixels).unwrap();
        assert_eq!(pixels, [3, 2, 2, 0, 3, 2, 1, 0]);
    }
}
