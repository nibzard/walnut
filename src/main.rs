fn main() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    if let Err(e) = walnut::cli::run() {
        eprintln!("Walnut · {e}");
        std::process::exit(1);
    }
}
