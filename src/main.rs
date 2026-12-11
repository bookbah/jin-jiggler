#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod app;
mod engine;
mod movement;
mod settings;
mod shortcut;
mod windows;

#[cfg(test)]
mod behavior_tests;

slint::include_modules!();

fn main() -> std::process::ExitCode {
    let result = windows::InstanceGuard::acquire()
        .map_err(Into::into)
        .and_then(|instance| {
            if let Some(_instance) = instance {
                app::run()
            } else {
                windows::show_message(
                    "Jin Jiggler is already running. Open it from the system tray.",
                );
                Ok(())
            }
        });

    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            windows::show_message(&format!("Jin Jiggler could not open. {error}"));
            std::process::ExitCode::FAILURE
        }
    }
}
