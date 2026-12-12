//! The pasteboard calls behind `cortex carry --copy` (spec 25 §5): the text goes onto the pasteboard
//! together with the marker type `org.nspasteboard.ConcealedType`, so clipboard managers that honour
//! the convention of nspasteboard.org do not keep it.
//!
//! AppKit is opened with `dlopen` only when a copy is asked for: the background service never
//! links it (spec 20: the service stays small). Every Objective-C message goes through
//! `objc_msgSend` cast to the exact signature of the method (arm64 has no variadic messaging).
//! Like everything unsafe of the service it lives under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "AppKit's pasteboard has no safe wrapper in the dependencies of the service"
)]

/// The plain text type (`NSPasteboardTypeString`).
#[cfg_attr(windows, allow(dead_code, reason = "the macOS pasteboard's types"))]
pub const TYPE_TEXT: &str = "public.utf8-plain-text";
/// The marker of nspasteboard.org: content a clipboard manager must not store.
#[cfg_attr(windows, allow(dead_code, reason = "the macOS pasteboard's types"))]
pub const TYPE_CONCEALED: &str = "org.nspasteboard.ConcealedType";

#[cfg(target_os = "macos")]
mod mac {
    use core_foundation::base::TCFType as _;
    use core_foundation::string::CFString;
    use std::ffi::{c_char, c_void, CStr};

    type Id = *mut c_void;
    type Sel = *mut c_void;

    struct Rt {
        get_class: unsafe extern "C" fn(*const c_char) -> Id,
        sel: unsafe extern "C" fn(*const c_char) -> Sel,
        send: *mut c_void,
        pool_push: unsafe extern "C" fn() -> *mut c_void,
        pool_pop: unsafe extern "C" fn(*mut c_void),
    }

    fn sym(name: &CStr) -> Option<*mut c_void> {
        // SAFETY: a lookup in the images already loaded; the name is a valid C string.
        let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
        (!p.is_null()).then_some(p)
    }

    fn runtime() -> Result<Rt, String> {
        // SAFETY: loading a system framework by its absolute path; the handle is kept for the
        // life of the process (the pasteboard objects belong to it).
        let h = unsafe {
            libc::dlopen(
                c"/System/Library/Frameworks/AppKit.framework/AppKit".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_GLOBAL,
            )
        };
        if h.is_null() {
            return Err("AppKit is not available".into());
        }
        let need = |n: &CStr| sym(n).ok_or_else(|| format!("{} is missing", n.to_string_lossy()));
        let (gc, sr, send, push, pop) = (
            need(c"objc_getClass")?,
            need(c"sel_registerName")?,
            need(c"objc_msgSend")?,
            need(c"objc_autoreleasePoolPush")?,
            need(c"objc_autoreleasePoolPop")?,
        );
        // SAFETY: the symbols are the Objective-C runtime's functions with these C signatures.
        unsafe {
            Ok(Rt {
                get_class: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*const c_char) -> Id,
                >(gc),
                sel: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char) -> Sel>(
                    sr,
                ),
                send,
                pool_push: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> *mut c_void>(
                    push,
                ),
                pool_pop: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void)>(
                    pop,
                ),
            })
        }
    }

    impl Rt {
        fn sel(&self, name: &CStr) -> Sel {
            // SAFETY: registering a selector name is always valid.
            unsafe { (self.sel)(name.as_ptr()) }
        }
        fn class(&self, name: &CStr) -> Result<Id, String> {
            // SAFETY: a class lookup by name.
            let c = unsafe { (self.get_class)(name.as_ptr()) };
            if c.is_null() {
                Err(format!("class {} is missing", name.to_string_lossy()))
            } else {
                Ok(c)
            }
        }
        /// `[obj sel]` returning an object.
        fn obj0(&self, obj: Id, sel: &CStr) -> Id {
            // SAFETY: the method takes no argument and returns an object pointer.
            let f = unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Sel) -> Id>(self.send)
            };
            // SAFETY: `obj` is a live object or class that answers `sel`.
            unsafe { f(obj, self.sel(sel)) }
        }
        /// `[obj sel: a]` returning an object.
        fn obj1(&self, obj: Id, sel: &CStr, a: Id) -> Id {
            // SAFETY: one object argument, object result.
            let f = unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Sel, Id) -> Id>(
                    self.send,
                )
            };
            // SAFETY: as above.
            unsafe { f(obj, self.sel(sel), a) }
        }
        /// `[obj sel: a forType: b]` returning a `BOOL`.
        fn bool2(&self, obj: Id, sel: &CStr, a: Id, b: Id) -> bool {
            // SAFETY: two object arguments, `BOOL` result (one byte).
            let f = unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Sel, Id, Id) -> u8>(
                    self.send,
                )
            };
            // SAFETY: as above.
            unsafe { f(obj, self.sel(sel), a, b) != 0 }
        }
        /// `[obj sel]` returning an integer (`clearContents`, `count`).
        fn int0(&self, obj: Id, sel: &CStr) -> isize {
            // SAFETY: no argument, `NSInteger` result.
            let f = unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Sel) -> isize>(
                    self.send,
                )
            };
            // SAFETY: as above.
            unsafe { f(obj, self.sel(sel)) }
        }
        /// The UTF-8 text of an `NSString` (`nil` → `None`).
        #[cfg_attr(not(test), allow(dead_code, reason = "the read side serves the tests"))]
        fn text(&self, s: Id) -> Option<String> {
            if s.is_null() {
                return None;
            }
            let p = self.obj0(s, c"UTF8String").cast::<c_char>();
            if p.is_null() {
                return None;
            }
            // SAFETY: `UTF8String` returns a NUL-terminated buffer owned by the string, which lives
            // in the surrounding autorelease pool.
            Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
        }
    }

    fn ns(s: &CFString) -> Id {
        // toll-free bridged: a `CFStringRef` is an `NSString *`
        s.as_concrete_TypeRef().cast_mut().cast::<c_void>()
    }

    /// The pasteboard: the general one, or a named one (tests use a private name).
    fn board(rt: &Rt, name: Option<&str>) -> Result<Id, String> {
        let cls = rt.class(c"NSPasteboard")?;
        let pb = match name {
            None => rt.obj0(cls, c"generalPasteboard"),
            Some(n) => rt.obj1(cls, c"pasteboardWithName:", ns(&CFString::new(n))),
        };
        if pb.is_null() {
            Err("no pasteboard".into())
        } else {
            Ok(pb)
        }
    }

    pub fn write(name: Option<&str>, text: &str) -> Result<(), String> {
        let rt = runtime()?;
        // SAFETY: a pool around the autoreleased objects of this call.
        let pool = unsafe { (rt.pool_push)() };
        let r = (|| {
            let pb = board(&rt, name)?;
            rt.int0(pb, c"clearContents");
            let body = CFString::new(text);
            for ty in [super::TYPE_TEXT, super::TYPE_CONCEALED] {
                let t = CFString::new(ty);
                if !rt.bool2(pb, c"setString:forType:", ns(&body), ns(&t)) {
                    return Err(format!("the pasteboard refused {ty}"));
                }
            }
            Ok(())
        })();
        // SAFETY: popping the pool pushed above.
        unsafe { (rt.pool_pop)(pool) };
        r
    }

    #[cfg_attr(not(test), allow(dead_code, reason = "the read side serves the tests"))]
    pub fn read(name: Option<&str>, ty: &str) -> Result<Option<String>, String> {
        let rt = runtime()?;
        // SAFETY: as in `write`.
        let pool = unsafe { (rt.pool_push)() };
        let r = (|| {
            let pb = board(&rt, name)?;
            let t = CFString::new(ty);
            Ok(rt.text(rt.obj1(pb, c"stringForType:", ns(&t))))
        })();
        // SAFETY: as in `write`.
        unsafe { (rt.pool_pop)(pool) };
        r
    }

    #[cfg_attr(not(test), allow(dead_code, reason = "the read side serves the tests"))]
    pub fn release(name: &str) -> Result<(), String> {
        let rt = runtime()?;
        // SAFETY: as in `write`.
        let pool = unsafe { (rt.pool_push)() };
        let r = board(&rt, Some(name)).map(|pb| {
            rt.obj0(pb, c"releaseGlobally");
        });
        // SAFETY: as in `write`.
        unsafe { (rt.pool_pop)(pool) };
        r
    }
}

/// Put `text` on the pasteboard (`None`: the general one) as plain text plus the concealed marker.
pub fn write_concealed(name: Option<&str>, text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::write(name, text)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (name, text);
        Err("the pasteboard is a macOS feature".into())
    }
}

/// The text of one type on a pasteboard (tests and `cortex doctor`).
#[cfg_attr(
    any(not(test), not(target_os = "macos")),
    allow(dead_code, reason = "the read side serves the macOS tests")
)]
pub fn read_type(name: Option<&str>, ty: &str) -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        mac::read(name, ty)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (name, ty);
        Err("the pasteboard is a macOS feature".into())
    }
}

/// Give a named pasteboard back to the system.
#[cfg_attr(
    any(not(test), not(target_os = "macos")),
    allow(dead_code, reason = "the read side serves the macOS tests")
)]
#[cfg_attr(
    not(target_os = "macos"),
    allow(clippy::unnecessary_wraps, reason = "the same answer as on the Mac")
)]
pub fn release_named(name: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::release(name)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        Ok(())
    }
}
