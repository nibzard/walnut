use std::ffi::{CStr, c_char, c_int};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(directory: &Path) -> Result<c_int> {
    let nut = directory.join("probe.nut");
    let copy = directory.join("copy.nut");
    walnut::hatch_nut(&nut)?;
    let first = walnut::inspect_nut(&nut)?;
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
    if directory.is_null() {
        return -3;
    }
    let Ok(directory) = unsafe { CStr::from_ptr(directory) }.to_str() else {
        return -3;
    };
    let directory = Path::new(directory);
    match catch_unwind(AssertUnwindSafe(|| run(directory))) {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => fail(directory, &error.to_string(), -1),
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or(payload.downcast_ref::<&str>().copied())
                .unwrap_or("panic without a message");
            fail(directory, &format!("panic: {message}"), -2)
        }
    }
}
