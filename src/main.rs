#![windows_subsystem = "windows"]

use paddock::win::{app, helper};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = helper::run(&args) {
        // Not a normal return: exit codes above 255 and other companies' threads.
        std::process::exit(code as i32);
    }
    match app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
