use crate::{
    AboutWindow, JinTray, MainWindow, SettingsWindow,
    engine::{ActivityStamp, Engine, EngineEvent, MoveStep, Phase},
    movement::Motion,
    settings::{self, MovementMode, Settings},
    shortcut::Shortcut,
    windows::{self, InputMonitor, NativeEvent, OWN_MOVE_TAG, ShortcutInput, ShortcutModifiers},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::{
    EventResult, WinitWindowAccessor,
    winit::{
        event::{ElementState, KeyEvent, WindowEvent},
        keyboard::ModifiersState,
        platform::scancode::PhysicalKeyExtScancode,
    },
};
use slint::{CloseRequestResponse, Color, ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    io,
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;

thread_local! {
    static APP: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) };
}

#[derive(Clone, Copy)]
struct ShortcutRecording {
    id: u64,
    last_pressed_modifiers: ModifiersState,
}

struct App {
    window: MainWindow,
    tray: Option<JinTray>,
    about: Option<AboutWindow>,
    settings_window: Option<SettingsWindow>,
    shortcut_capture: Option<ShortcutRecording>,
    next_capture_id: u64,
    settings_modifiers: ModifiersState,
    engine: Engine,
    motion: Motion,
    input: Option<InputMonitor>,
    movement_timer: Timer,
    scheduled_at: Option<Instant>,
    display_timer: Timer,
    save_timer: Timer,
    settings_path: PathBuf,
    settings_dirty: bool,
    settings_notice: Option<&'static str>,
    hidden_in_tray: bool,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Windows could not find the local app data folder"))?
        .join("JinJiggler")
        .join("settings.toml");
    let window = MainWindow::new()?;
    let tray = JinTray::new()
        .and_then(|tray| {
            tray.show()?;
            Ok(tray)
        })
        .ok();

    let (settings, settings_notice) = match settings::load(&path) {
        Ok(settings) => (settings, None),
        Err(_) => (Settings::default(), Some("Could not load settings")),
    };
    let input = start_monitor(settings.shortcut).ok();
    let mut engine = Engine::new(settings);
    if input.is_none() {
        engine.apply(EngineEvent::InputFailed, Instant::now());
    }

    let app = Rc::new(RefCell::new(App {
        window,
        tray,
        about: None,
        settings_window: None,
        shortcut_capture: None,
        next_capture_id: 0,
        settings_modifiers: ModifiersState::empty(),
        engine,
        motion: Motion::default(),
        input,
        movement_timer: Timer::default(),
        scheduled_at: None,
        display_timer: Timer::default(),
        save_timer: Timer::default(),
        settings_path: path,
        settings_dirty: false,
        settings_notice,
        hidden_in_tray: false,
    }));
    APP.with(|slot| *slot.borrow_mut() = Rc::downgrade(&app));

    {
        let mut state = app.borrow_mut();
        state.bind();
        state.show_shortcut_keys(settings.shortcut);
        state.refresh();
        state.window.show()?;
    }
    slint::invoke_from_event_loop(|| with_app(|app| app.style_window()))?;

    let result = slint::run_event_loop();
    app.borrow_mut().stop();
    result?;
    Ok(())
}

fn with_app(action: impl FnOnce(&mut App)) {
    APP.with(|state| {
        if let Some(app) = state.borrow().upgrade() {
            action(&mut app.borrow_mut());
        }
    });
}

fn start_monitor(shortcut: Shortcut) -> io::Result<InputMonitor> {
    InputMonitor::start(shortcut, |event| {
        let _ = slint::invoke_from_event_loop(move || {
            with_app(|app| app.native_event(event));
        });
    })
}

impl App {
    fn bind(&self) {
        observe_window_input(self.window.window(), false);
        self.window.on_primary_action(|| with_app(Self::toggle));
        self.window
            .on_settings_requested(|| with_app(Self::show_settings));
        self.window
            .on_about_requested(|| with_app(Self::show_about));
        self.window.on_exit_requested(|| with_app(Self::exit));
        self.window.on_mode_chosen(|mode| {
            with_app(|app| {
                app.edit_settings(|settings| settings.mode = MovementMode::from_ui(mode))
            });
        });
        self.window.on_interval_chosen(|interval| {
            with_app(|app| app.edit_settings(|settings| settings.interval_s = interval));
        });
        self.window.on_distance_chosen(|distance| {
            with_app(|app| app.edit_settings(|settings| settings.distance_px = distance));
        });
        self.window.on_activity_toggled(|| {
            with_app(|app| {
                app.edit_settings(|settings| {
                    settings.pause_on_activity = !settings.pause_on_activity
                })
            });
        });
        self.window.window().on_close_requested(|| {
            with_app(Self::close_window);
            CloseRequestResponse::HideWindow
        });
        if let Some(tray) = &self.tray {
            tray.on_open_window(|| with_app(Self::show_window));
            tray.on_toggle_engine(|| with_app(Self::toggle));
            tray.on_show_settings(|| with_app(Self::show_settings));
            tray.on_show_about(|| with_app(Self::show_about));
            tray.on_exit_app(|| with_app(Self::exit));
        }
    }

    fn close_window(&mut self) {
        if self.tray.is_none() {
            self.exit();
            return;
        }
        self.hidden_in_tray = true;
        self.display_timer.stop();
        self.window.set_pulse_status(false);
        let settings = self.engine.snapshot(Instant::now()).settings;
        if settings.show_tray_notice {
            windows::notify_in_tray(self.engine.is_armed());
        }
    }

    fn show_window(&mut self) {
        if self.window.show().is_ok() {
            self.hidden_in_tray = false;
            self.window.window().set_minimized(false);
            activate(self.window.window());
            self.observe(self.input_stamp());
            self.refresh();
        }
    }

    fn style_window(&self) {
        if let Some(handle) = native_handle(self.window.window()) {
            windows::style_window(handle);
        }
    }

    fn show_settings(&mut self) {
        if self.settings_window.is_none() {
            self.settings_window = SettingsWindow::new()
                .inspect(|window| {
                    window.set_idle_default(settings::DEFAULT_IDLE_DELAY);
                    window.set_idle_minimum(settings::MIN_IDLE_DELAY);
                    window.set_idle_maximum(settings::MAX_IDLE_DELAY);
                    window.set_idle_step(settings::IDLE_DELAY_STEP);
                    observe_window_input(window.window(), true);
                    window.on_idle_delay_chosen(|seconds| {
                        with_app(|app| {
                            app.edit_settings(|settings| settings.idle_delay_s = seconds)
                        });
                    });
                    window.on_tray_notice_toggled(|| {
                        with_app(|app| {
                            app.edit_settings(|settings| {
                                settings.show_tray_notice = !settings.show_tray_notice;
                            });
                        });
                    });
                    window
                        .on_shortcut_recording_toggled(|| with_app(Self::toggle_shortcut_capture));
                    window.on_defaults_restored(|| with_app(Self::restore_defaults));
                    window.on_dismissed(|| with_app(Self::dismiss_settings));
                    window.window().on_close_requested(|| {
                        with_app(Self::cancel_shortcut_capture);
                        CloseRequestResponse::HideWindow
                    });
                })
                .ok();
        }
        self.refresh();
        if let Some(window) = &self.settings_window {
            if !window.window().is_visible() {
                let settings = self.engine.snapshot(Instant::now()).settings;
                window.set_shortcut_text(settings.shortcut.to_string().into());
                window.set_shortcut_feedback("".into());
                window.set_shortcut_feedback_error(false);
            }
            if window.show().is_ok() {
                present_popup(window.window());
            }
        }
    }

    fn dismiss_settings(&mut self) {
        self.cancel_shortcut_capture();
        if let Some(window) = &self.settings_window {
            let _ = window.hide();
        }
    }

    fn toggle_shortcut_capture(&mut self) {
        if self.shortcut_capture.is_some() {
            self.cancel_shortcut_capture();
            return;
        }
        self.ensure_input_monitor();
        let window = self
            .settings_window
            .as_ref()
            .and_then(|window| native_handle(window.window()));
        self.next_capture_id = self.next_capture_id.wrapping_add(1);
        let id = self.next_capture_id;
        let started = self
            .input
            .as_ref()
            .zip(window)
            .is_some_and(|(input, window)| input.begin_shortcut_capture(window, id));
        if started {
            self.shortcut_capture = Some(ShortcutRecording {
                id,
                last_pressed_modifiers: self.settings_modifiers,
            });
            self.shortcut_feedback("", false);
            if let Some(window) = &self.settings_window {
                window.set_shortcut_recording(true);
            }
        } else {
            self.shortcut_feedback("Windows couldn't start shortcut recording.", true);
        }
    }

    fn cancel_shortcut_capture(&mut self) {
        if self.shortcut_capture.take().is_some() {
            if let Some(input) = &self.input {
                input.cancel_shortcut_capture();
            }
            if let Some(window) = &self.settings_window {
                window.set_shortcut_recording(false);
            }
        }
    }

    fn shortcut_input(&mut self, id: u64, input: ShortcutInput) {
        if self
            .shortcut_capture
            .is_none_or(|recording| recording.id != id)
        {
            return;
        }
        self.cancel_shortcut_capture();
        match input {
            ShortcutInput::Candidate(shortcut) => self.apply_shortcut(shortcut),
            ShortcutInput::Unsupported => {
                self.shortcut_feedback("Use Ctrl or Alt with A–Z, 0–9, or F1–F11.", true)
            }
            ShortcutInput::Cancel => {}
        }
    }

    fn settings_modifiers_changed(&mut self, modifiers: ModifiersState) {
        if let Some(recording) = &mut self.shortcut_capture
            && !(modifiers & !self.settings_modifiers).is_empty()
        {
            recording.last_pressed_modifiers = modifiers;
        }
        self.settings_modifiers = modifiers;
    }

    fn focused_shortcut_key(&mut self, event: &KeyEvent) -> bool {
        let Some(recording) = self.shortcut_capture else {
            return false;
        };
        // Windows can flag a hotkey release as a repeat when it withheld the press.
        if event.repeat && event.state == ElementState::Pressed {
            return false;
        }
        let Some(scancode) = event.physical_key.to_scancode() else {
            return false;
        };
        let released = event.state == ElementState::Released;
        let modifiers = if released {
            recording.last_pressed_modifiers
        } else {
            self.settings_modifiers
        };
        let modifiers = ShortcutModifiers {
            ctrl: modifiers.control_key(),
            alt: modifiers.alt_key(),
            shift: modifiers.shift_key(),
            logo: modifiers.super_key(),
        };
        let result = self.input.as_ref().and_then(|input| {
            input.record_focused_key(recording.id, scancode, released, modifiers)
        });
        if let Some((input, consume)) = result {
            self.shortcut_input(recording.id, input);
            return consume;
        }
        false
    }

    fn apply_shortcut(&mut self, shortcut: Shortcut) {
        match self.register_shortcut(shortcut) {
            Ok(()) => {
                self.edit_settings(|settings| settings.shortcut = shortcut);
                self.set_shortcut_text(shortcut);
                self.shortcut_feedback("Shortcut updated.", false);
            }
            Err(error) => {
                self.shortcut_feedback(
                    if shortcut_is_taken(&error) {
                        "That shortcut is in use. Choose another."
                    } else {
                        "Windows couldn't register that shortcut."
                    },
                    true,
                );
            }
        }
        self.refresh();
    }

    fn restore_defaults(&mut self) {
        self.cancel_shortcut_capture();
        let mut defaults = Settings::default();
        let shortcut_result = self.register_shortcut(defaults.shortcut);
        if shortcut_result.is_err() {
            defaults.shortcut = self.engine.snapshot(Instant::now()).settings.shortcut;
        }
        self.edit_settings(|settings| *settings = defaults);
        self.set_shortcut_text(defaults.shortcut);
        match shortcut_result {
            Ok(()) => self.shortcut_feedback("Defaults restored.", false),
            Err(error) if shortcut_is_taken(&error) => self.shortcut_feedback(
                "Defaults restored. The default shortcut is in use. Current shortcut kept.",
                true,
            ),
            Err(_) => self.shortcut_feedback(
                "Defaults restored. Windows couldn't reset the shortcut.",
                true,
            ),
        }
        self.refresh();
    }

    fn set_shortcut_text(&self, shortcut: Shortcut) {
        if let Some(window) = &self.settings_window {
            window.set_shortcut_text(shortcut.to_string().into());
        }
    }

    fn shortcut_feedback(&self, message: &str, error: bool) {
        if let Some(window) = &self.settings_window {
            window.set_shortcut_feedback(message.into());
            window.set_shortcut_feedback_error(error);
        }
    }

    fn register_shortcut(&mut self, shortcut: Shortcut) -> io::Result<()> {
        self.ensure_input_monitor();
        self.input
            .as_mut()
            .ok_or_else(|| io::Error::other("Windows input monitor is unavailable"))?
            .replace_shortcut(shortcut)
    }

    fn show_shortcut_keys(&self, shortcut: Shortcut) {
        let keys = shortcut
            .to_string()
            .split('+')
            .map(slint::SharedString::from)
            .collect::<Vec<_>>();
        self.window
            .set_shortcut_keys(slint::ModelRc::new(slint::VecModel::from(keys)));
    }

    fn show_about(&mut self) {
        if self.about.is_none() {
            self.about = AboutWindow::new()
                .inspect(|about| {
                    about.set_version(env!("CARGO_PKG_VERSION").into());
                    about.set_description(env!("CARGO_PKG_DESCRIPTION").into());
                    about.set_developer(env!("CARGO_PKG_AUTHORS").into());
                    about.set_repository_url(env!("CARGO_PKG_REPOSITORY").into());
                    observe_window_input(about.window(), false);
                })
                .ok();
        }
        if let Some(about) = &self.about
            && about.show().is_ok()
        {
            present_popup(about.window());
        }
    }

    fn toggle(&mut self) {
        if !self.engine.is_armed() {
            self.ensure_input_monitor();
            if self.input.as_ref().is_some_and(InputMonitor::is_locked) {
                return;
            }
            if self.input.is_none() || windows::cursor_context().is_err() {
                self.engine.apply(EngineEvent::InputFailed, Instant::now());
                self.refresh();
                return;
            }
        }

        self.observe(self.input_stamp());
        self.motion = Motion::default();
        self.engine.apply(EngineEvent::Toggle, Instant::now());
        self.refresh();
    }

    fn ensure_input_monitor(&mut self) {
        if self.input.as_ref().is_none_or(|input| !input.is_running()) {
            self.input.take();
            let settings = self.engine.snapshot(Instant::now()).settings;
            self.input = start_monitor(settings.shortcut).ok();
        }
    }

    fn native_event(&mut self, event: NativeEvent) {
        match event {
            NativeEvent::Activity => {
                if let Some(input) = &self.input {
                    input.acknowledge_activity();
                }
                self.observe(self.input_stamp());
            }
            NativeEvent::Toggle(shortcut) => {
                if self.shortcut_capture.is_some()
                    || shortcut != self.engine.snapshot(Instant::now()).settings.shortcut
                {
                    return;
                }
                self.toggle();
                return;
            }
            NativeEvent::ShortcutInput(id, input) => {
                self.shortcut_input(id, input);
                return;
            }
            NativeEvent::Locked => {
                self.cancel_shortcut_capture();
                self.engine
                    .apply(EngineEvent::SessionLocked, Instant::now());
            }
            NativeEvent::Unavailable => {
                self.cancel_shortcut_capture();
                self.engine.apply(EngineEvent::InputFailed, Instant::now());
            }
        }
        self.refresh();
    }

    fn input_stamp(&self) -> Option<ActivityStamp> {
        self.input.as_ref().and_then(InputMonitor::latest_activity)
    }

    fn window_activity(&mut self) {
        if let Some(input) = &self.input {
            input.record_window_activity();
            self.observe(self.input_stamp());
            self.refresh();
        }
    }

    fn observe(&mut self, stamp: Option<ActivityStamp>) {
        if let Some(stamp) = stamp {
            self.engine
                .apply(EngineEvent::Activity(stamp), Instant::now());
        }
    }

    fn on_movement_deadline(&mut self) {
        self.scheduled_at = None;
        let now = Instant::now();
        let stamp = self.input_stamp();
        if let Some(step) = self.engine.apply(EngineEvent::Timer(stamp), now)
            && self.send_step(step).is_err()
        {
            self.engine.apply(EngineEvent::InputFailed, Instant::now());
        }
        self.refresh();
    }

    fn send_step(&mut self, step: MoveStep) -> io::Result<()> {
        let input = self
            .input
            .as_ref()
            .filter(|input| input.is_running())
            .ok_or_else(|| io::Error::other("The input monitor is unavailable"))?;
        if input.is_locked() {
            self.engine
                .apply(EngineEvent::SessionLocked, Instant::now());
            return Ok(());
        }

        let stamp = self.input_stamp();
        let cursor = windows::cursor_context()?;
        self.observe(stamp);
        let snapshot = self.engine.snapshot(Instant::now());
        if snapshot.phase != Phase::Running {
            return Ok(());
        }

        let sequence = stamp.map_or(0, |stamp| stamp.sequence);
        let target = match step {
            MoveStep::Pulse => self.motion.pulse(
                snapshot.settings.mode,
                snapshot.settings.distance_px,
                cursor,
                sequence,
            ),
            MoveStep::Return => self.motion.return_to_anchor(cursor, sequence),
        };
        if let Some(target) = target {
            // A newer activity event gets priority over this step.
            let latest = self.input_stamp();
            if latest != stamp {
                self.observe(latest);
                self.motion = Motion::default();
                return Ok(());
            }
            windows::move_cursor_to(target, cursor.desktop, OWN_MOVE_TAG)?;
            if step == MoveStep::Pulse && snapshot.settings.mode == MovementMode::Micro {
                self.engine.apply(EngineEvent::MicroSent, Instant::now());
            }
        }
        Ok(())
    }

    fn edit_settings(&mut self, edit: impl FnOnce(&mut Settings)) {
        let now = Instant::now();
        let previous = self.engine.snapshot(now).settings;
        let mut settings = previous;
        edit(&mut settings);
        let settings = settings.normalized();
        if previous == settings {
            return;
        }
        if previous.mode != settings.mode || previous.distance_px != settings.distance_px {
            self.motion = Motion::default();
        }
        if previous.shortcut != settings.shortcut {
            self.show_shortcut_keys(settings.shortcut);
        }
        self.engine
            .apply(EngineEvent::SettingsChanged(settings), now);
        self.settings_dirty = true;
        self.save_timer
            .start(TimerMode::SingleShot, Duration::from_millis(300), || {
                with_app(|app| {
                    app.flush_settings();
                    app.refresh();
                });
            });
        self.refresh();
    }

    fn flush_settings(&mut self) {
        if self.settings_dirty {
            let settings = self.engine.snapshot(Instant::now()).settings;
            if settings::save(&self.settings_path, settings).is_ok() {
                self.settings_dirty = false;
                self.settings_notice = None;
            } else {
                self.settings_notice = Some("Could not save settings");
            }
        }
    }

    fn refresh(&mut self) {
        let now = Instant::now();
        let snapshot = self.engine.snapshot(now);
        let (status, detail, color, action) = match snapshot.phase {
            Phase::Stopped => ("Stopped", String::new(), (129, 119, 110), "Start"),
            Phase::Waiting => (
                "Waiting for idle",
                format!(
                    "Moves in {} s",
                    snapshot.remaining_seconds.unwrap_or_default()
                ),
                (145, 100, 48),
                "Pause",
            ),
            Phase::Running => (
                "Running",
                format!(
                    "Next move in {} s",
                    snapshot.remaining_seconds.unwrap_or_default()
                ),
                (73, 128, 38),
                "Pause",
            ),
            Phase::Paused => ("Paused", String::new(), (145, 100, 48), "Resume"),
            Phase::Unavailable => (
                "Input unavailable",
                "Check the Windows desktop".to_owned(),
                (151, 64, 32),
                "Retry",
            ),
        };
        self.window.set_status(status.into());
        self.window
            .set_status_color(Color::from_rgb_u8(color.0, color.1, color.2));
        self.window.set_detail(detail.into());
        self.window
            .set_notice(self.settings_notice.unwrap_or_default().into());
        self.window.set_action(action.into());
        self.window.set_pausing(self.engine.is_armed());
        self.window.set_mode(snapshot.settings.mode.ui_index());
        self.window.set_interval(snapshot.settings.interval_s);
        self.window.set_distance(snapshot.settings.distance_px);
        self.window
            .set_pause_on_activity(snapshot.settings.pause_on_activity);
        self.window.set_idle_delay(snapshot.settings.idle_delay_s);
        let shortcut_available = self
            .input
            .as_ref()
            .is_some_and(|input| input.shortcut_available && input.is_running());
        self.window.set_hotkey_available(shortcut_available);
        if let Some(tray) = &self.tray {
            tray.set_action_label(action.into());
            tray.set_status_label(status.into());
        }
        if let Some(window) = &self.settings_window {
            window.set_idle_delay(snapshot.settings.idle_delay_s);
            window.set_show_tray_notice(snapshot.settings.show_tray_notice);
            window.set_shortcut_available(shortcut_available);
            window.set_notice(self.settings_notice.unwrap_or_default().into());
        }

        let running = snapshot.phase == Phase::Running;
        self.window.set_pulse_status(
            running && !self.hidden_in_tray && !self.window.window().is_minimized(),
        );
        if !running {
            self.motion = Motion::default();
        }
        if let Some(input) = &self.input {
            input.wake_for_activity(running && snapshot.settings.pause_on_activity);
        }
        self.schedule_movement(now);
        self.update_display_timer(snapshot.remaining_seconds.is_some());
    }

    fn schedule_movement(&mut self, now: Instant) {
        let next = self.engine.next_deadline();
        if next == self.scheduled_at {
            return;
        }
        self.scheduled_at = next;
        if let Some(deadline) = next {
            let delay = deadline
                .saturating_duration_since(now)
                .max(Duration::from_millis(1));
            self.movement_timer.start(TimerMode::SingleShot, delay, || {
                with_app(Self::on_movement_deadline);
            });
        } else {
            self.movement_timer.stop();
        }
    }

    fn update_display_timer(&self, countdown: bool) {
        if !countdown || self.hidden_in_tray {
            self.display_timer.stop();
        } else if !self.display_timer.running() {
            self.display_timer
                .start(TimerMode::Repeated, Duration::from_secs(1), || {
                    with_app(|app| {
                        if app.window.window().is_minimized() {
                            app.window.set_pulse_status(false);
                        } else {
                            app.observe(app.input_stamp());
                            app.refresh();
                        }
                    });
                });
        }
    }

    fn stop(&mut self) {
        self.movement_timer.stop();
        self.display_timer.stop();
        self.save_timer.stop();
        self.flush_settings();
        self.input.take();
    }

    fn exit(&mut self) {
        self.cancel_shortcut_capture();
        self.movement_timer.stop();
        self.display_timer.stop();
        let _ = slint::quit_event_loop();
    }
}

fn shortcut_is_taken(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32)
}

fn observe_window_input(window: &slint::Window, settings: bool) {
    window.on_winit_window_event(move |_, event| {
        // Windows can deliver focused input directly. Cursor motion stays on the tagged Win32 path.
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let mut consumed = false;
                with_app(|app| {
                    app.window_activity();
                    if settings {
                        consumed = app.focused_shortcut_key(event);
                    }
                });
                if consumed {
                    return EventResult::PreventDefault;
                }
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => {
                with_app(App::window_activity)
            }
            WindowEvent::ModifiersChanged(modifiers) if settings => {
                with_app(|app| app.settings_modifiers_changed(modifiers.state()));
            }
            WindowEvent::Focused(false) if settings => with_app(|app| {
                app.settings_modifiers = ModifiersState::empty();
                app.cancel_shortcut_capture();
            }),
            _ => {}
        }
        EventResult::Propagate
    });
}

fn present_popup(window: &slint::Window) {
    window.set_minimized(false);
    if let Some(handle) = native_handle(window) {
        windows::style_window(handle);
        windows::bring_to_front(handle);
    }
}

fn activate(window: &slint::Window) {
    if let Some(handle) = native_handle(window) {
        windows::bring_to_front(handle);
    }
}

fn native_handle(window: &slint::Window) -> Option<isize> {
    let handle = window.window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}
