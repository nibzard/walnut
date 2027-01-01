use std::ffi::{CStr, CString, c_char, c_int};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn into_c_string(text: &str) -> *mut c_char {
    let sanitized = text.replace('\0', "");
    CString::new(sanitized)
        .unwrap_or_else(|_| CString::new("invalid string").unwrap())
        .into_raw()
}

unsafe fn set_out(slot: *mut *mut c_char, text: &str) {
    if !slot.is_null() {
        unsafe {
            *slot = into_c_string(text);
        }
    }
}

unsafe fn read_path<'a>(ptr: *const c_char) -> Option<&'a Path> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().ok().map(Path::new)
}

fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or(payload.downcast_ref::<&str>().copied())
        .unwrap_or("panic without a message")
        .to_owned()
}

fn run(directory: &Path) -> Result<c_int> {
    let nut = directory.join("probe.nut");
    let copy = directory.join("copy.nut");
    walnut::hatch_nut(&nut)?;
    let first = walnut::inspect_nut(&nut)?;
    let before = fs::read(&nut)?;
    walnut::prefetch_nut(&nut, "pocket")?;
    if fs::read(&nut)? != before || walnut::prefetch_nut(&copy, "pocket").is_ok() || copy.exists() {
        return Err("prefetch changed or created a Nut".into());
    }
    walnut::export_nut(&nut, &copy)?;
    let second = walnut::inspect_nut(&copy)?;
    if first.id != second.id || first.name != second.name {
        return Err("the exported Nut has a different identity".into());
    }
    if first.name != "probe" || first.format != 1 {
        return Err("the Nut has an unexpected identity".into());
    }
    if walnut::hatch_nut(&nut).is_ok() {
        return Err("hatch replaced an existing Nut".into());
    }
    let value = walnut::probe_lua(&copy)?;
    if value != 42 {
        return Err(format!("probe_lua returned {value}").into());
    }
    Ok(value as c_int)
}

fn fail(directory: &Path, message: &str, code: c_int) -> c_int {
    let path = directory.join("diagnostic.txt");
    if let Err(error) = fs::write(&path, format!("{message}\n")) {
        eprintln!("probe: cannot write {}: {error}", path.display());
    }
    code
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_probe(directory: *const c_char) -> c_int {
    let Some(directory) = (unsafe { read_path(directory) }) else {
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| run(directory))) {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => fail(directory, &error.to_string(), -1),
        Err(payload) => fail(directory, &format!("panic: {}", panic_text(payload)), -2),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_hatch(path: *const c_char, error_out: *mut *mut c_char) -> i32 {
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    let Some(path) = (unsafe { read_path(path) }) else {
        unsafe { set_out(error_out, "invalid path") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| walnut::hatch_nut(path))) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_inspect_json(
    path: *const c_char,
    json_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !json_out.is_null() {
        unsafe {
            *json_out = std::ptr::null_mut();
        }
    }
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    if json_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let Some(path) = (unsafe { read_path(path) }) else {
        unsafe { set_out(error_out, "invalid path") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| walnut::nut_overview_json(path))) {
        Ok(Ok(json)) => {
            unsafe { set_out(json_out, &json) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_export(
    source_path: *const c_char,
    target_path: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    unsafe { copy_nut(source_path, target_path, error_out, walnut::export_nut) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_share(
    source_path: *const c_char,
    target_path: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    unsafe {
        copy_nut(source_path, target_path, error_out, |source, target| {
            walnut::share_nut(source, target).map(|_| ())
        })
    }
}

unsafe fn copy_nut(
    source_path: *const c_char,
    target_path: *const c_char,
    error_out: *mut *mut c_char,
    copy: impl FnOnce(&Path, &Path) -> Result<()>,
) -> i32 {
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    let (Some(source), Some(target)) = (unsafe { read_path(source_path) }, unsafe {
        read_path(target_path)
    }) else {
        unsafe { set_out(error_out, "invalid path") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| copy(source, target))) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

unsafe fn read_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().ok()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_chat(
    path: *const c_char,
    message: *const c_char,
    api_key: *const c_char,
    reply_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !reply_out.is_null() {
        unsafe {
            *reply_out = std::ptr::null_mut();
        }
    }
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    if reply_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let (Some(path), Some(message), Some(api_key)) = (
        unsafe { read_path(path) },
        unsafe { read_str(message) },
        unsafe { read_str(api_key) },
    ) else {
        unsafe { set_out(error_out, "invalid argument") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        walnut::chat_nut(path, message, api_key)
    })) {
        Ok(Ok(reply)) => {
            unsafe { set_out(reply_out, &reply) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_inspect_session_json(
    path: *const c_char,
    session: *const c_char,
    json_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !json_out.is_null() {
        unsafe {
            *json_out = std::ptr::null_mut();
        }
    }
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    if json_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let Some(path) = (unsafe { read_path(path) }) else {
        unsafe { set_out(error_out, "invalid path") };
        return -3;
    };
    let session = unsafe { read_str(session) }.filter(|s| !s.is_empty());
    match catch_unwind(AssertUnwindSafe(|| {
        walnut::nut_overview_json_for_session(path, session)
    })) {
        Ok(Ok(json)) => {
            unsafe { set_out(json_out, &json) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_chat_live(
    progress: *const Progress,
    path: *const c_char,
    session: *const c_char,
    message: *const c_char,
    api_key: *const c_char,
    image_paths_json: *const c_char,
    reply_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !reply_out.is_null() {
        unsafe {
            *reply_out = std::ptr::null_mut();
        }
    }
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    if reply_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let (Some(path), Some(message), Some(api_key)) = (
        unsafe { read_path(path) },
        unsafe { read_str(message) },
        unsafe { read_str(api_key) },
    ) else {
        unsafe { set_out(error_out, "invalid argument") };
        return -3;
    };
    let session = unsafe { read_str(session) }.filter(|s| !s.is_empty());
    let images_raw = unsafe { read_str(image_paths_json) }.filter(|s| !s.is_empty());
    match catch_unwind(AssertUnwindSafe(|| {
        unsafe { &*progress }.track(|| {
            walnut::chat_nut_with_images_json(path, session, message, api_key, images_raw)
        })
    })) {
        Ok(Ok(reply)) => {
            unsafe { set_out(reply_out, &reply) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_set_settings(
    path: *const c_char,
    model: *const c_char,
    effort: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    let Some(path) = (unsafe { read_path(path) }) else {
        unsafe { set_out(error_out, "invalid path") };
        return -3;
    };
    let model = unsafe { read_str(model) }.filter(|s| !s.is_empty());
    let effort = unsafe { read_str(effort) }.filter(|s| !s.is_empty());
    match catch_unwind(AssertUnwindSafe(|| {
        walnut::set_nut_settings(path, model, effort)
    })) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_fetch_models_json(
    api_key: *const c_char,
    json_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !json_out.is_null() {
        unsafe {
            *json_out = std::ptr::null_mut();
        }
    }
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    if json_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let Some(api_key) = (unsafe { read_str(api_key) }) else {
        unsafe { set_out(error_out, "invalid key") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        walnut::fetch_latest_models_json(api_key)
    })) {
        Ok(Ok(json)) => {
            unsafe { set_out(json_out, &json) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_read_artifact(
    path: *const c_char,
    artifact_id: i64,
    bytes_out: *mut *mut u8,
    len_out: *mut usize,
    error_out: *mut *mut c_char,
) -> i32 {
    if !bytes_out.is_null() {
        unsafe {
            *bytes_out = std::ptr::null_mut();
        }
    }
    if !len_out.is_null() {
        unsafe {
            *len_out = 0;
        }
    }
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    if bytes_out.is_null() || len_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let Some(path) = (unsafe { read_path(path) }) else {
        unsafe { set_out(error_out, "invalid path") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        walnut::read_nut_artifact(path, artifact_id)
    })) {
        Ok(Ok(bytes)) => {
            let boxed = bytes.into_boxed_slice();
            let len = boxed.len();
            let ptr = Box::into_raw(boxed) as *mut u8;
            unsafe {
                *bytes_out = ptr;
                *len_out = len;
            }
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_bytes_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        unsafe {
            let slice = std::ptr::slice_from_raw_parts_mut(ptr, len);
            drop(Box::from_raw(slice));
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_prefetch(path: *const c_char, session: *const c_char) -> i32 {
    let (Some(path), Some(session)) = (unsafe { read_path(path) }, unsafe { read_str(session) })
    else {
        return 0;
    };
    i32::from(catch_unwind(|| walnut::prefetch_nut(path, session).is_ok()).unwrap_or(false))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_edit(
    path: *const c_char,
    edit: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if !error_out.is_null() {
        unsafe {
            *error_out = std::ptr::null_mut();
        }
    }
    let (Some(path), Some(edit)) = (unsafe { read_path(path) }, unsafe { read_str(edit) }) else {
        unsafe { set_out(error_out, "invalid argument") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| walnut::edit_nut(path, edit))) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

type Progress = std::sync::Arc<walnut::ChatProgress>;

#[unsafe(no_mangle)]
extern "C" fn walnut_progress_new() -> *mut Progress {
    Box::into_raw(Box::default())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_progress_text(handle: *const Progress) -> *mut c_char {
    into_c_string(&unsafe { &*handle }.text())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_progress_stop(handle: *const Progress) {
    unsafe { &*handle }.stop();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_progress_free(handle: *mut Progress) {
    unsafe { drop(Box::from_raw(handle)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_progress_activity(handle: *const Progress) -> *mut c_char {
    into_c_string(unsafe { &*handle }.activity())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_progress_photos(handle: *const Progress) -> *mut c_char {
    into_c_string(&unsafe { &*handle }.photos())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_calculate(
    path: *const c_char,
    skill: *const c_char,
    value: i64,
    json_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    for slot in [json_out, error_out] {
        if !slot.is_null() {
            unsafe {
                *slot = std::ptr::null_mut();
            }
        }
    }
    if json_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let (Some(path), Some(skill)) = (unsafe { read_path(path) }, unsafe { read_str(skill) }) else {
        unsafe { set_out(error_out, "invalid argument") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        walnut::calculate_nut(path, skill, value)
    })) {
        Ok(Ok(json)) => {
            unsafe { set_out(json_out, &json) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn walnut_redraw(
    path: *const c_char,
    view: i64,
    input: *const c_char,
    json_out: *mut *mut c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    for slot in [json_out, error_out] {
        if !slot.is_null() {
            unsafe {
                *slot = std::ptr::null_mut();
            }
        }
    }
    if json_out.is_null() {
        unsafe { set_out(error_out, "missing output buffer") };
        return -3;
    }
    let (Some(path), Some(input)) = (unsafe { read_path(path) }, unsafe { read_str(input) }) else {
        unsafe { set_out(error_out, "invalid argument") };
        return -3;
    };
    match catch_unwind(AssertUnwindSafe(|| walnut::redraw_nut(path, view, input))) {
        Ok(Ok(json)) => {
            unsafe { set_out(json_out, &json) };
            0
        }
        Ok(Err(error)) => {
            unsafe { set_out(error_out, &error.to_string()) };
            -1
        }
        Err(payload) => {
            unsafe { set_out(error_out, &format!("panic: {}", panic_text(payload))) };
            -2
        }
    }
}
