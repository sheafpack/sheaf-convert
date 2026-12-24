//! Android: what the window needs from `MainActivity`
//! (`android/java/org/sheafpack/convert/MainActivity.java`): the system's
//! file picker, sending a converted file to Barley, saving a copy, the space
//! the system bars and the keyboard take, and the system's dark mode.
//!
//! Calls go to the activity over JNI. Results of pickers come back later, as
//! files `files/inbox/.picked-TIME` the activity writes (see its comment),
//! read here by [`take`]. Whatever was picked has been copied into
//! `files/inbox`: paths outside it are refused.

use std::path::{Path, PathBuf};

use std::sync::OnceLock;

use android_activity::AndroidApp;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Called once, from `android_main`.
pub fn init(app: AndroidApp) {
    let _ = APP.set(app);
}

fn app() -> &'static AndroidApp {
    APP.get().expect("sheaf_convert::android::init wasn't called")
}

/// The app's own files folder.
pub fn files_dir() -> PathBuf {
    app().internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp"))
}

/// Where converted files are written (MainActivity empties it on a new start).
pub fn converted_dir() -> PathBuf {
    files_dir().join("converted")
}

fn inbox() -> PathBuf {
    files_dir().join("inbox")
}

/// Bibles chosen to check verse numbering against, kept across starts.
pub fn references_dir() -> PathBuf {
    files_dir().join("references")
}

pub use crate::picked::Picked;

/// What has come back since the last call, oldest first.
pub fn take() -> Vec<Picked> {
    crate::picked::take(&inbox(), &references_dir())
}

/// Run `f` with the JNI environment and the activity.
fn with_activity<T>(f: impl FnOnce(&mut jni::JNIEnv, &jni::objects::JObject) -> jni::errors::Result<T>) -> Result<T, String> {
    let app = app();
    // SAFETY: android-activity gives a valid JavaVM pointer and a global
    // reference to the activity for the life of the app; JObject doesn't
    // delete references when dropped.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
    f(&mut env, &activity).map_err(|e| {
        // a Java exception left pending would make every later call fail
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        e.to_string()
    })
}

/// Call a method of MainActivity taking nothing or one string and
/// returning nothing or a string.
fn call(method: &str, arg: Option<&str>, returns: bool) -> Result<String, String> {
    with_activity(|env, activity| {
        let sig = match (arg.is_some(), returns) {
            (false, false) => "()V",
            (true, false) => "(Ljava/lang/String;)V",
            (false, true) => "()Ljava/lang/String;",
            (true, true) => "(Ljava/lang/String;)Ljava/lang/String;",
        };
        let s;
        let args: Vec<jni::objects::JValue> = match arg {
            Some(a) => {
                s = env.new_string(a)?;
                vec![jni::objects::JValue::Object(&s)]
            }
            None => vec![],
        };
        let v = env.call_method(activity, method, sig, &args)?;
        if !returns {
            return Ok(String::new());
        }
        let obj = v.l()?;
        if obj.is_null() {
            return Ok(String::new());
        }
        let js = jni::objects::JString::from(obj);
        let text: String = env.get_string(&js)?.into();
        Ok(text)
    })
}

pub fn pick_files() -> Result<(), String> {
    call("pickFiles", None, false).map(drop)
}

pub fn pick_folder() -> Result<(), String> {
    call("pickFolder", None, false).map(drop)
}

/// Choose a Bible to check row `row`'s verse numbering against.
pub fn pick_reference(row: usize) -> Result<(), String> {
    call("pickReference", Some(&row.to_string()), false).map(drop)
}

/// Hand a converted file to Barley.
pub fn send_to_barley(path: &Path) -> Result<(), String> {
    match call("sendToBarley", Some(&path.to_string_lossy()), true)? {
        e if e.is_empty() => Ok(()),
        e => Err(e),
    }
}

/// Let the user choose where to save a copy; the outcome comes through [`take`].
pub fn save_copy(path: &Path) -> Result<(), String> {
    call("saveCopy", Some(&path.to_string_lossy()), false).map(drop)
}

/// The space the system bars, cutouts and the keyboard take: top, right,
/// bottom, left, in points. Zero until the window knows.
pub fn insets() -> [f32; 4] {
    let s = call("insets", None, true).unwrap_or_default();
    let v: Vec<f32> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() == 4 { [v[0], v[1], v[2], v[3]] } else { [0.0; 4] }
}

pub fn dark_mode() -> bool {
    call("nightMode", None, true).is_ok_and(|s| s == "dark")
}

pub fn set_bars_theme(dark: bool) {
    let _ = call("setBarsTheme", Some(if dark { "dark" } else { "light" }), false);
}

/// What the keyboard typed (through `TextInput.java`), not yet given to egui.
static TYPED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static CTX: OnceLock<eframe::egui::Context> = OnceLock::new();

extern "system" fn native_typed(mut env: jni::JNIEnv, _this: jni::objects::JObject, event: jni::objects::JString) {
    let Ok(s) = env.get_string(&event) else { return };
    let s: String = s.into();
    if let Ok(mut t) = TYPED.lock() {
        t.push(s);
    }
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// Let `MainActivity` hand over what the keyboard types (called once the
/// window exists).
pub fn start_typing(ctx: &eframe::egui::Context) -> Result<(), String> {
    let _ = CTX.set(ctx.clone());
    with_activity(|env, activity| {
        let class = env.get_object_class(activity)?;
        let m = jni::NativeMethod { name: "nativeTyped".into(), sig: "(Ljava/lang/String;)V".into(), fn_ptr: native_typed as *mut std::ffi::c_void };
        env.register_native_methods(&class, &[m])
    })
}

/// What was typed since the last frame, as egui events.
pub fn typed() -> Vec<eframe::egui::Event> {
    let got = TYPED.lock().map(|mut t| std::mem::take(&mut *t)).unwrap_or_default();
    crate::picked::typed_events(&got)
}

/// Show the keyboard for a focused text field, or put it away.
pub fn set_typing(on: bool) {
    let _ = call("setTyping", Some(if on { "on" } else { "off" }), false);
}

/// Back with nothing left to close.
pub fn leave() {
    let _ = call("leave", None, false);
}

/// A line in `adb logcat -s sheaf-convert`.
pub fn log(msg: &str) {
    use std::ffi::CString;
    unsafe extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    let tag = CString::new("sheaf-convert").unwrap();
    let text = CString::new(msg.replace('\0', " ")).unwrap();
    // SAFETY: both are valid C strings; 6 is ANDROID_LOG_ERROR
    unsafe {
        __android_log_write(6, tag.as_ptr(), text.as_ptr());
    }
}
