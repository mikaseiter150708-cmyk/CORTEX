//! Touch ID and the keychain of macOS for [`super`] (`lock.rs`): `LocalAuthentication` is an
//! Objective-C framework whose calls are unsafe by signature. Every unsafe call of the shell lives
//! under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "LocalAuthentication is an Objective-C framework: its calls are unsafe by signature"
)]

use super::{Biometrics, Secrets, Verdict, FALLBACK_TITLE, KEYCHAIN_SERVICE};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAPolicy};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::Duration;

/// The last `LAContext` that accepted a finger, handed once to the keychain read (a +1
/// retained pointer, kept as a number so that it may cross threads).
#[derive(Default)]
struct Handoff(Mutex<Option<usize>>);

impl Handoff {
    fn put(&self, ctx: Retained<LAContext>) {
        let raw = Retained::into_raw(ctx) as usize;
        let old = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(raw);
        if let Some(old) = old {
            // SAFETY: `old` came from `Retained::into_raw` above and was not taken
            drop(unsafe { Retained::from_raw(old as *mut LAContext) });
        }
    }
    fn take(&self) -> Option<usize> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl Drop for Handoff {
    fn drop(&mut self) {
        if let Some(old) = self.take() {
            // SAFETY: as in `put`
            drop(unsafe { Retained::from_raw(old as *mut LAContext) });
        }
    }
}

/// `LocalAuthentication` of this Mac.
#[derive(Default, Clone)]
pub struct LocalAuth {
    handoff: Arc<Handoff>,
    /// the context of the last accepted owner check, for the Touch-ID key's next signature
    sign: Arc<Handoff>,
}

impl LocalAuth {
    /// The keychain that reads with the context of the last accepted finger.
    pub fn keychain(&self) -> Keychain {
        Keychain {
            handoff: self.handoff.clone(),
        }
    }
    /// The Secure-Enclave key, signing with the context of this owner check.
    pub fn enclave_key(&self) -> EnclaveKey {
        EnclaveKey {
            ctx: self.sign.clone(),
        }
    }
}

/// The Touch-ID key of a signed build (D-069): a P-256 key in the Secure Enclave, in the app's own
/// data-protection keychain, whose **use** needs the person (`kSecAccessControlUserPresence`) and
/// stays inside the Enclave (`kSecAccessControlPrivateKeyUsage`). A signature right after an
/// accepted owner check reuses that `LAContext` (one prompt); otherwise macOS asks by itself.
#[derive(Default)]
pub struct EnclaveKey {
    ctx: Arc<Handoff>,
}

const LA_LABEL: &str = "app.cortex.la-proof";
/// `kSecAccessControlUserPresence | kSecAccessControlPrivateKeyUsage`.
pub const KEY_ACCESS: usize = (1 << 0) | (1 << 30);

impl EnclaveKey {
    fn find(&self, with_context: bool) -> Option<security_framework::key::SecKey> {
        use security_framework::item::{
            ItemClass, ItemSearchOptions, KeyClass, Reference, SearchResult,
        };
        let mut o = ItemSearchOptions::new();
        o.class(ItemClass::key())
            .key_class(KeyClass::private())
            .label(LA_LABEL)
            .ignore_legacy_keychains()
            .load_refs(true);
        if with_context {
            if let Some(ctx) = self.ctx.take() {
                // SAFETY: `ctx` is a +1 retained LAContext; the options take that reference over
                #[allow(
                    deprecated,
                    reason = "the typed variant needs a core-foundation LAContext type"
                )]
                unsafe {
                    o.authentication_context(ctx as *mut std::ffi::c_void);
                }
            }
        }
        o.search().ok()?.into_iter().find_map(|r| match r {
            SearchResult::Ref(Reference::Key(k)) => Some(k),
            _ => None,
        })
    }

    fn make() -> Option<security_framework::key::SecKey> {
        use security_framework::access_control::SecAccessControl;
        use security_framework::item::Location;
        use security_framework::key::{GenerateKeyOptions, KeyType, SecKey, Token};
        let access = SecAccessControl::create_with_flags(KEY_ACCESS as _).ok()?;
        let mut o = GenerateKeyOptions::default();
        o.set_key_type(KeyType::ec_sec_prime_random())
            .set_size_in_bits(256)
            .set_label(LA_LABEL)
            .set_token(Token::SecureEnclave)
            .set_location(Location::DataProtectionKeychain)
            .set_access_control(access);
        SecKey::new(&o).ok()
    }
}

impl crate::la_key::Signer for EnclaveKey {
    fn public_key(&self) -> Option<Vec<u8>> {
        let k = self.find(false).or_else(Self::make)?;
        Some(k.public_key()?.external_representation()?.to_vec())
    }
    fn sign(&self, msg: &[u8]) -> Option<Vec<u8>> {
        use security_framework::key::Algorithm;
        self.find(true)?
            .create_signature(Algorithm::ECDSASignatureMessageX962SHA256, msg)
            .ok()
    }
    fn silent(&self) -> bool {
        false
    }
}

fn verdict(code: isize) -> Verdict {
    match code {
        // userCancel, userFallback ("Use password"), systemCancel, appCancel, notInteractive
        -2 | -3 | -4 | -9 | -1004 => Verdict::Cancelled,
        // passcodeNotSet, biometryNotAvailable, biometryNotEnrolled
        -7..=-5 => Verdict::NotAvailable,
        // biometryLockout
        -8 => Verdict::Lockout,
        _ => Verdict::NoMatch,
    }
}

impl Biometrics for LocalAuth {
    fn available(&self) -> bool {
        let ctx = unsafe { LAContext::new() };
        unsafe { ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics) }
            .is_ok()
    }
    fn domain(&self) -> Option<Vec<u8>> {
        let ctx = unsafe { LAContext::new() };
        unsafe { ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics) }
            .ok()?;
        #[allow(
            deprecated,
            reason = "domainState needs macOS 15; this works on every version"
        )]
        let d = unsafe { ctx.evaluatedPolicyDomainState() }?;
        Some(d.to_vec())
    }
    fn evaluate(&self, owner: bool, reason: &str) -> Verdict {
        let policy = if owner {
            LAPolicy::DeviceOwnerAuthentication
        } else {
            LAPolicy::DeviceOwnerAuthenticationWithBiometrics
        };
        let ctx = unsafe { LAContext::new() };
        if !owner {
            unsafe { ctx.setLocalizedFallbackTitle(Some(&NSString::from_str(FALLBACK_TITLE))) };
        }
        if let Err(e) = unsafe { ctx.canEvaluatePolicy_error(policy) } {
            return verdict(e.code());
        }
        let (tx, rx) = mpsc::channel::<Verdict>();
        let reply = RcBlock::new(move |ok: Bool, err: *mut NSError| {
            let v = if ok.as_bool() {
                Verdict::Ok
            } else {
                // SAFETY of the read: LocalAuthentication passes a valid NSError or nil
                unsafe { err.as_ref() }.map_or(Verdict::NoMatch, |e| verdict(e.code()))
            };
            let _ = tx.send(v);
        });
        unsafe {
            ctx.evaluatePolicy_localizedReason_reply(
                policy,
                &NSString::from_str(super::REASON_OR(reason)),
                &reply,
            );
        }
        // the sheet waits for the person; after five minutes it is given up
        let v = rx
            .recv_timeout(Duration::from_secs(300))
            .unwrap_or(Verdict::Cancelled);
        if v == Verdict::Ok {
            if owner {
                // for the Touch-ID key's signature right after (D-069): one prompt, not two
                self.sign.put(ctx);
            } else {
                self.handoff.put(ctx);
            }
        }
        v
    }
}

/// Calls `on_lock` when the screen locks, the Mac goes to sleep or the macOS user is switched
/// away (06 §6). Registered once, on the main thread; the observers live as long as the app.
pub fn watch_system(on_lock: impl Fn() + Send + Sync + 'static) {
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceSessionDidResignActiveNotification,
        NSWorkspaceWillSleepNotification,
    };
    use objc2_foundation::{NSDistributedNotificationCenter, NSNotification};
    use std::ptr::NonNull;
    use std::sync::Arc;
    let on_lock = Arc::new(on_lock);
    let block = {
        let f = on_lock.clone();
        RcBlock::new(move |_n: NonNull<NSNotification>| f())
    };
    let screen = NSString::from_str("com.apple.screenIsLocked");
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    let observers = unsafe {
        [
            distributed.addObserverForName_object_queue_usingBlock(
                Some(&screen),
                None,
                None,
                &block,
            ),
            workspace.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceWillSleepNotification),
                None,
                None,
                &block,
            ),
            workspace.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceSessionDidResignActiveNotification),
                None,
                None,
                &block,
            ),
        ]
    };
    // the centres keep calling the block for the life of the app
    std::mem::forget(observers);
}

/// The keychain: the data-protection keychain with a biometric access control in a signed
/// build, a plain item in an unsigned development build.
pub struct Keychain {
    handoff: Arc<Handoff>,
}

impl Secrets for Keychain {
    fn get(&self, account: &str) -> Option<Vec<u8>> {
        use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
        use security_framework::passwords::get_generic_password;
        // the protected item only with the context that just accepted the finger: macOS does
        // not ask again, and without one nothing is read from it (no prompt of its own)
        if let Some(ctx) = self.handoff.take() {
            let mut o = ItemSearchOptions::new();
            o.class(ItemClass::generic_password())
                .service(KEYCHAIN_SERVICE)
                .account(account)
                .load_data(true)
                .ignore_legacy_keychains();
            // SAFETY: `ctx` is a +1 retained LAContext; the options take that reference over
            #[allow(
                deprecated,
                reason = "the typed variant needs a core-foundation LAContext type"
            )]
            unsafe {
                o.authentication_context(ctx as *mut std::ffi::c_void);
            }
            let found = o.search().ok().and_then(|r| {
                r.into_iter().find_map(|x| match x {
                    SearchResult::Data(d) => Some(d),
                    _ => None,
                })
            });
            if found.is_some() {
                return found;
            }
        }
        // an unsigned development build keeps a plain item
        get_generic_password(KEYCHAIN_SERVICE, account).ok()
    }
    fn set(&self, account: &str, value: &[u8], strict: bool) -> bool {
        use security_framework::passwords::{set_generic_password, set_generic_password_options};
        use security_framework::passwords_options::{AccessControlOptions, PasswordOptions};
        self.delete(account);
        let mut o = PasswordOptions::new_generic_password(KEYCHAIN_SERVICE, account);
        o.use_protected_keychain();
        o.set_access_control_options(if strict {
            AccessControlOptions::BIOMETRY_CURRENT_SET
        } else {
            AccessControlOptions::BIOMETRY_ANY
        });
        set_generic_password_options(value, o).is_ok()
            // unsigned development build: no data-protection keychain
            || set_generic_password(KEYCHAIN_SERVICE, account, value).is_ok()
    }
    fn delete(&self, account: &str) {
        use security_framework::passwords::{
            delete_generic_password, delete_generic_password_options,
        };
        use security_framework::passwords_options::PasswordOptions;
        let mut o = PasswordOptions::new_generic_password(KEYCHAIN_SERVICE, account);
        o.use_protected_keychain();
        let _ = delete_generic_password_options(o);
        let _ = delete_generic_password(KEYCHAIN_SERVICE, account);
    }
}
