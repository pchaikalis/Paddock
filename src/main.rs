#![windows_subsystem = "windows"]

use paddock::desktop_menu::Action;
use paddock::win::{app, helper, uninstall};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = helper::run(&args).or_else(|| uninstall::run(&args)) {
        // Not a normal return: exit codes above 255 and other companies' threads.
        std::process::exit(code as i32);
    }
    let action = args.first().and_then(|a| Action::from_arg(&a.to_string_lossy()));
    match app::run(action) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
