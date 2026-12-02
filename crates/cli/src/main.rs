// Every `unsafe` block says why it's sound in a `SAFETY:` comment; clippy rejects one without.
#![deny(clippy::undocumented_unsafe_blocks)]

mod cli;
mod commands;
mod style;

use std::env;
use std::process::ExitCode;

use cli::Command;

#[cfg(target_os = "macos")]
fn setup_process() {
    // Ctrl-C asks running work to stop cleanly (the encoder is shut down properly and any
    // half-written file is removed) instead of killing it mid-encode.
    unsafe extern "C" {
        fn signal(signum: i32, handler: extern "C" fn(i32)) -> usize;
    }
    const SIGINT: i32 = 2;

    extern "C" fn on_interrupt(_: i32) {
        aks::cancel();
    }

    // Run politely: the teammate's own apps (editing, exporting) always get the machine first,
    // and aks takes what's spare. Lower CPU priority, plus macOS's "utility" quality of service.
    unsafe extern "C" {
        fn setpriority(which: i32, who: u32, priority: i32) -> i32;
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    const PRIO_PROCESS: i32 = 0;
    const QOS_CLASS_UTILITY: u32 = 0x11;

    // SAFETY: C library calls, declared above with their macOS signatures. The interrupt
    // handler only sets an atomic flag (`aks::cancel`), which is safe inside a signal
    // handler. The other two only change this process's scheduling priority.
    unsafe {
        signal(SIGINT, on_interrupt);
        setpriority(PRIO_PROCESS, 0, 10);
        pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0);
    }
}

#[cfg(not(target_os = "macos"))]
fn setup_process() {}

fn main() -> ExitCode {
    setup_process();

    // Skip the first argument: it's the program's own path.
    let args: Vec<String> = env::args().skip(1).collect();

    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("error: {message}");
            eprintln!("Run '{} --help' for usage.", commands::NAME);
            return ExitCode::FAILURE;
        }
    };

    let result = match command {
        Command::Help => {
            commands::help();
            Ok(())
        }
        Command::Version => {
            commands::version();
            Ok(())
        }
        Command::Detect { video, json } => commands::detect(&video, json),
        Command::Remove(args) => commands::remove(*args),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.to_string() == "cancelled" => {
            eprintln!("\ncancelled: run the same command again to pick up where it stopped");
            ExitCode::from(commands::CANCELLED_EXIT)
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
