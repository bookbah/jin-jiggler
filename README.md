# Jin Jiggler

Jin Jiggler is a portable mouse mover for Windows x64, built with Rust and Slint. It runs from a single `.exe` file.

![Jin Jiggler main window on Windows with File, Settings, and Help menus](assets/screenshots/dashboard.png)

## Getting started

1. Download and open `Jin-Jiggler.exe` from [GitHub Releases](https://github.com/bookbah/jin-jiggler/releases). Follow the build steps below if you are starting from source.
2. Select `Micro`, `Back & forth`, or `Circle`, set `Interval` and `Distance`, then select `Start`.
3. Use the main button or `Ctrl+Shift+J` to start, pause, or resume. With `Pause on activity` enabled, the default is to wait for 60 seconds without mouse or keyboard input before moving.
4. Select **×** to hide the window in the system tray. To quit, choose **File → Exit** or **Exit** from the tray menu.

## Settings

Choose **Settings → Open Settings…** in the main window or **Settings** in the tray menu.

- **Idle delay** sets how long to wait when `Pause on activity` is enabled. The range is 5–300 seconds in 5-second increments.
- **Global shortcut** lets you select **Record** and press a combination such as `Ctrl+Alt+K`. If the combination is already in use, the app shows a message and keeps the current shortcut. Press `Esc` to cancel.
- **Show tray notification** controls whether Windows displays a notification when the window moves to the tray.
- **Restore defaults** restores the app's default settings. The app saves preferences automatically in `%LOCALAPPDATA%\JinJiggler\settings.toml`.

![Jin Jiggler Settings window with the global shortcut controls](assets/screenshots/settings.png)

## Build and test

Use Rust stable 1.95 or later in Developer PowerShell with the Visual C++ Build Tools and Windows SDK installed.

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
New-Item -ItemType Directory -Path dist -Force | Out-Null
Copy-Item -LiteralPath 'target\x86_64-pc-windows-msvc\release\jin-jiggler.exe' -Destination 'dist\Jin-Jiggler.exe'
```

The portable executable is at `dist\Jin-Jiggler.exe`.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --target x86_64-pc-windows-msvc
```

The following Win32 test uses an interactive Windows desktop. It moves the cursor by two pixels and returns it to its original position.

```powershell
cargo test --locked --target x86_64-pc-windows-msvc sendinput_moves_and_only_external_input_counts_as_activity -- --ignored
```

## License

The Jin Jiggler source code is available under the [MIT License](LICENSE). Dependencies are subject to their respective licenses.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev/)

Display the attribution badge on the public distribution page under the [Slint Royalty-free License terms](https://slint.dev/terms-and-conditions).
