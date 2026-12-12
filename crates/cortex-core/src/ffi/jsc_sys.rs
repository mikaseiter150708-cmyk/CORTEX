//! System calls of the plugin sandbox (02 §10.3, 07 §8.8; D-079): `JavaScriptCore`'s C API (a bare
//! ECMAScript context: no `fetch`, no files, no timers — only what the host adds), the macOS
//! sandbox profile `pure-computation` (no network, no file access, no new processes; already open
//! pipes stay usable) and the CPU time and memory footprint of a child process. Each function is a
//! safe wrapper around the calls it names.
#![allow(
    unsafe_code,
    reason = "JavaScriptCore, sandbox_init and proc_pid_rusage have no safe wrapper in the dependencies"
)]

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void, CStr, CString};

    type Ctx = *mut c_void;
    type Val = *const c_void;
    type Str = *mut c_void;
    type Obj = *mut c_void;
    type Callback = unsafe extern "C" fn(Ctx, Obj, Obj, usize, *const Val, *mut Val) -> Val;

    #[link(name = "JavaScriptCore", kind = "framework")]
    unsafe extern "C" {
        fn JSGlobalContextCreate(class: *mut c_void) -> Ctx;
        fn JSGlobalContextRelease(ctx: Ctx);
        fn JSContextGetGlobalObject(ctx: Ctx) -> Obj;
        fn JSStringCreateWithUTF8CString(s: *const c_char) -> Str;
        fn JSStringRelease(s: Str);
        fn JSStringGetMaximumUTF8CStringSize(s: Str) -> usize;
        fn JSStringGetUTF8CString(s: Str, buf: *mut c_char, size: usize) -> usize;
        fn JSEvaluateScript(
            ctx: Ctx,
            script: Str,
            this: Obj,
            url: Str,
            line: i32,
            exc: *mut Val,
        ) -> Val;
        fn JSValueToStringCopy(ctx: Ctx, v: Val, exc: *mut Val) -> Str;
        fn JSValueMakeString(ctx: Ctx, s: Str) -> Val;
        fn JSObjectMakeFunctionWithCallback(ctx: Ctx, name: Str, cb: Callback) -> Obj;
        fn JSObjectSetProperty(
            ctx: Ctx,
            obj: Obj,
            name: Str,
            value: Val,
            attrs: u32,
            exc: *mut Val,
        );
    }

    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, err: *mut *mut c_char) -> i32;
        fn sandbox_free_error(err: *mut c_char);
    }

    /// The host function a context calls.
    pub type HostFn = Box<dyn FnMut(String) -> String>;

    thread_local! {
        static HOST: RefCell<Option<HostFn>> = RefCell::new(None);
    }

    fn js_string(s: &str) -> Option<Str> {
        let c = CString::new(s.replace('\0', "")).ok()?;
        // SAFETY: a valid NUL-terminated string; the caller releases the result.
        Some(unsafe { JSStringCreateWithUTF8CString(c.as_ptr()) })
    }

    fn to_rust(ctx: Ctx, v: Val) -> String {
        // SAFETY: `v` belongs to `ctx`; the copy is released after reading it into the buffer.
        unsafe {
            let js = JSValueToStringCopy(ctx, v, std::ptr::null_mut());
            if js.is_null() {
                return String::new();
            }
            let n = JSStringGetMaximumUTF8CStringSize(js);
            let mut buf = vec![0_u8; n.max(1)];
            JSStringGetUTF8CString(js, buf.as_mut_ptr().cast::<c_char>(), buf.len());
            JSStringRelease(js);
            CStr::from_bytes_until_nul(&buf)
                .map_or_else(|_| String::new(), |c| c.to_string_lossy().into_owned())
        }
    }

    unsafe extern "C" fn host_cb(
        ctx: Ctx,
        _f: Obj,
        _this: Obj,
        count: usize,
        values: *const Val,
        _exc: *mut Val,
    ) -> Val {
        let arg = if count > 0 && !values.is_null() {
            // SAFETY: JavaScriptCore passes `count` valid values.
            to_rust(ctx, unsafe { *values })
        } else {
            String::new()
        };
        let reply = HOST.with(|h| h.borrow_mut().as_mut().map_or_else(String::new, |f| f(arg)));
        match js_string(&reply) {
            Some(s) => {
                // SAFETY: a fresh string for `ctx`, released after the value is made.
                unsafe {
                    let v = JSValueMakeString(ctx, s);
                    JSStringRelease(s);
                    v
                }
            }
            None => std::ptr::null(),
        }
    }

    /// One JavaScript context (one per plugin process).
    pub struct Context(Ctx);

    impl Context {
        /// A fresh global context with no host objects.
        #[must_use]
        pub fn new() -> Self {
            // SAFETY: a null class gives the default global object.
            Context(unsafe { JSGlobalContextCreate(std::ptr::null_mut()) })
        }

        /// Run a script; `Ok(result as string)` or `Err(exception as string)`. Promise jobs queued
        /// by it have run when this returns.
        pub fn eval(&self, code: &str) -> Result<String, String> {
            let script = js_string(code).ok_or_else(|| "script holds NUL".to_string())?;
            let mut exc: Val = std::ptr::null();
            // SAFETY: valid context and script; `exc` receives an exception value or stays null.
            let v = unsafe {
                let v = JSEvaluateScript(
                    self.0,
                    script,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    1,
                    &raw mut exc,
                );
                JSStringRelease(script);
                v
            };
            if exc.is_null() {
                Ok(if v.is_null() {
                    String::new()
                } else {
                    to_rust(self.0, v)
                })
            } else {
                Err(to_rust(self.0, exc))
            }
        }

        /// Make `globalThis[name](string) → string` call `f` (the only door out of the context).
        pub fn set_host(&self, name: &str, f: HostFn) {
            HOST.with(|h| *h.borrow_mut() = Some(f));
            if let Some(n) = js_string(name) {
                // SAFETY: valid context, name and callback; the name is released after use.
                unsafe {
                    let func = JSObjectMakeFunctionWithCallback(self.0, n, host_cb);
                    JSObjectSetProperty(
                        self.0,
                        JSContextGetGlobalObject(self.0),
                        n,
                        func.cast_const(),
                        0,
                        std::ptr::null_mut(),
                    );
                    JSStringRelease(n);
                }
            }
        }
    }

    impl Default for Context {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for Context {
        fn drop(&mut self) {
            // SAFETY: the context was created by `new` and is released once.
            unsafe { JSGlobalContextRelease(self.0) }
        }
    }

    /// Enter the `pure-computation` sandbox for the rest of this process: no network, no file
    /// access, no new processes. Irreversible. `Err` with the system's message.
    pub fn sandbox_pure_computation() -> Result<(), String> {
        let profile = CString::new("pure-computation").map_err(|e| e.to_string())?;
        let mut err: *mut c_char = std::ptr::null_mut();
        // SAFETY: a named profile (flag 1 = SANDBOX_NAMED) and an error pointer the call may fill.
        let rc = unsafe { sandbox_init(profile.as_ptr(), 1, &raw mut err) };
        if rc == 0 {
            return Ok(());
        }
        let msg = if err.is_null() {
            "sandbox_init failed".to_string()
        } else {
            // SAFETY: the call returned a C string that we free after copying it.
            unsafe {
                let m = CStr::from_ptr(err).to_string_lossy().into_owned();
                sandbox_free_error(err);
                m
            }
        };
        Err(msg)
    }

    /// `(cpu_ns, phys_footprint_bytes)` of a process of this user.
    #[must_use]
    #[allow(
        deprecated,
        reason = "mach_timebase_info is the documented way to scale mach ticks; no mach2 crate here"
    )]
    pub fn usage(pid: i32) -> Option<(u64, u64)> {
        let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
        // SAFETY: the buffer is a `rusage_info_v2` and flavor 2 asks for exactly that layout.
        let rc = unsafe {
            libc::proc_pid_rusage(
                pid,
                libc::RUSAGE_INFO_V2,
                info.as_mut_ptr().cast::<libc::rusage_info_t>(),
            )
        };
        if rc != 0 {
            return None;
        }
        // SAFETY: filled by the call (zeroed before).
        let i = unsafe { info.assume_init() };
        let mut tb = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: a struct the call fills.
        unsafe {
            libc::mach_timebase_info(&raw mut tb);
        }
        let ticks = i.ri_user_time.saturating_add(i.ri_system_time);
        let ns = if tb.denom == 0 {
            ticks
        } else {
            ticks.saturating_mul(u64::from(tb.numer)) / u64::from(tb.denom)
        };
        Some((ns, i.ri_phys_footprint))
    }
}

#[cfg(target_os = "macos")]
pub use mac::{sandbox_pure_computation, usage, Context, HostFn};

/// Without macOS there is no sandbox: plugins do not run (D-079).
#[cfg(not(target_os = "macos"))]
pub fn sandbox_pure_computation() -> Result<(), String> {
    Err("plugins run only on macOS".into())
}

/// Not measured without macOS.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn usage(_pid: i32) -> Option<(u64, u64)> {
    None
}
