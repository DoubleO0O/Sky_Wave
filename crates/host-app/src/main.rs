#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(not(windows))]
use std::io;

fn main() -> ExitCode {
    #[cfg(windows)]
    {
        return match host_app::run_windows_ui() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }

    #[cfg(not(windows))]
    run_console()
}

#[cfg(not(windows))]
fn run_console() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    match host_app::run_console(stdin.lock(), stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("控制台 I/O 错误：{error}");
            ExitCode::FAILURE
        }
    }
}
