use crate::{
    engine::{ActivityStamp, Engine, EngineEvent as Event, MoveStep, Phase},
    movement::{CursorContext, Motion, ScreenBounds, ScreenPoint},
    settings::{self, MovementMode, Settings},
    shortcut::Shortcut,
};
use std::time::{Duration, Instant};

fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

#[test]
fn waits_for_full_idle_window_after_new_activity() {
    let start = Instant::now();
    let mut engine = Engine::new(Settings::default());
    assert_eq!(engine.snapshot(start).phase, Phase::Stopped);

    engine.apply(Event::Toggle, start);
    assert_eq!(engine.snapshot(start).remaining_seconds, Some(60));

    let activity = ActivityStamp {
        at: at(start, 59),
        sequence: 1,
    };
    engine.apply(Event::Activity(activity), activity.at);
    assert_eq!(engine.next_deadline(), Some(at(start, 119)));
    assert_eq!(
        engine.apply(Event::Timer(Some(activity)), at(start, 118)),
        None
    );
    assert_eq!(
        engine.apply(Event::Timer(Some(activity)), at(start, 119)),
        Some(MoveStep::Pulse)
    );
    assert_eq!(engine.snapshot(at(start, 119)).phase, Phase::Running);
}

#[test]
fn changing_idle_delay_reschedules_from_last_activity() {
    let start = Instant::now();
    let settings = Settings {
        idle_delay_s: 10,
        ..Settings::default()
    };
    let mut engine = Engine::new(settings);
    engine.apply(Event::Toggle, start);
    assert_eq!(engine.next_deadline(), Some(at(start, 10)));

    let activity = ActivityStamp {
        at: at(start, 3),
        sequence: 1,
    };
    engine.apply(Event::Activity(activity), activity.at);
    assert_eq!(engine.next_deadline(), Some(at(start, 13)));

    let longer = Settings {
        idle_delay_s: 20,
        ..settings
    };
    engine.apply(Event::SettingsChanged(longer), at(start, 5));
    assert_eq!(engine.snapshot(at(start, 5)).remaining_seconds, Some(18));
    assert_eq!(engine.next_deadline(), Some(at(start, 23)));
    assert_eq!(engine.apply(Event::Timer(None), at(start, 13)), None);

    let shorter = Settings {
        idle_delay_s: 5,
        ..settings
    };
    engine.apply(Event::SettingsChanged(shorter), at(start, 14));
    assert_eq!(engine.next_deadline(), Some(at(start, 8)));
    assert_eq!(
        engine.apply(Event::Timer(None), at(start, 14)),
        Some(MoveStep::Pulse)
    );
    assert_eq!(engine.next_deadline(), Some(at(start, 44)));
}

#[test]
fn timer_honors_external_activity_before_the_notification_is_delivered() {
    let start = Instant::now();
    let mut engine = Engine::new(Settings::default());
    engine.apply(Event::Toggle, start);
    assert_eq!(
        engine.apply(Event::Timer(None), at(start, 60)),
        Some(MoveStep::Pulse)
    );

    let activity = ActivityStamp {
        at: at(start, 89),
        sequence: 1,
    };
    assert_eq!(
        engine.apply(Event::Timer(Some(activity)), at(start, 90)),
        None
    );
    assert_eq!(engine.snapshot(at(start, 90)).phase, Phase::Waiting);
    assert_eq!(engine.next_deadline(), Some(at(start, 149)));
}

#[test]
fn manual_pause_cancels_pending_return_and_stays_paused() {
    let start = Instant::now();
    let mut engine = Engine::new(Settings::default());
    engine.apply(Event::Toggle, start);
    assert_eq!(
        engine.apply(Event::Timer(None), at(start, 60)),
        Some(MoveStep::Pulse)
    );
    engine.apply(Event::MicroSent, at(start, 60));
    engine.apply(Event::Toggle, at(start, 60) + Duration::from_millis(40));

    assert_eq!(engine.apply(Event::Timer(None), at(start, 180)), None);
    assert_eq!(engine.next_deadline(), None);
    assert_eq!(engine.snapshot(at(start, 180)).phase, Phase::Paused);
}

#[test]
fn late_timer_drops_expired_return_and_skips_backlog() {
    let start = Instant::now();
    let mut engine = Engine::new(Settings {
        pause_on_activity: false,
        interval_s: 5,
        ..Settings::default()
    });
    engine.apply(Event::Toggle, start);
    let first = at(start, 5);
    assert_eq!(
        engine.apply(Event::Timer(None), first),
        Some(MoveStep::Pulse)
    );
    engine.apply(Event::MicroSent, first);

    let late = at(start, 60);
    assert_eq!(
        engine.apply(Event::Timer(None), late),
        Some(MoveStep::Pulse)
    );
    assert_eq!(engine.apply(Event::Timer(None), late), None);
    assert_eq!(engine.next_deadline(), Some(at(start, 65)));
}

#[test]
fn settings_changes_reschedule_and_session_lock_pauses() {
    let start = Instant::now();
    let mut engine = Engine::new(Settings {
        pause_on_activity: false,
        ..Settings::default()
    });
    engine.apply(Event::Toggle, start);
    assert_eq!(engine.next_deadline(), Some(at(start, 30)));
    engine.apply(
        Event::SettingsChanged(Settings {
            pause_on_activity: false,
            interval_s: 15,
            ..Settings::default()
        }),
        at(start, 2),
    );
    assert_eq!(engine.next_deadline(), Some(at(start, 17)));
    assert_eq!(engine.snapshot(at(start, 2)).settings.interval_s, 15);
    engine.apply(Event::SessionLocked, at(start, 3));
    assert_eq!(engine.next_deadline(), None);
    assert_eq!(engine.snapshot(at(start, 3)).phase, Phase::Paused);
}

fn cursor(x: i32, y: i32) -> CursorContext {
    let monitor = ScreenBounds {
        left: -100,
        top: -50,
        right: 0,
        bottom: 50,
    };
    CursorContext {
        point: ScreenPoint { x, y },
        monitor,
        desktop: ScreenBounds {
            right: 100,
            ..monitor
        },
    }
}

#[test]
fn back_and_forth_stays_within_monitor_and_returns_to_anchor() {
    let mut motion = Motion::default();
    assert_eq!(
        motion.pulse(MovementMode::BackAndForth, 8, cursor(-1, -50), 0),
        Some(ScreenPoint { x: -9, y: -50 })
    );
    assert_eq!(
        motion.pulse(MovementMode::BackAndForth, 8, cursor(-9, -50), 0),
        Some(ScreenPoint { x: -1, y: -50 })
    );
}

#[test]
fn circle_walks_eight_points_and_reuses_its_anchor() {
    let mut motion = Motion::default();
    let mut current = cursor(-50, 0);
    for (x, y) in [
        (-42, 0),
        (-44, 6),
        (-50, 8),
        (-56, 6),
        (-58, 0),
        (-56, -6),
        (-50, -8),
        (-44, -6),
    ] {
        let point = motion.pulse(MovementMode::Circle, 8, current, 0);
        assert_eq!(point, Some(ScreenPoint { x, y }));
        current.point = point.unwrap();
    }
}

#[test]
fn micro_return_requires_same_cursor_position_and_external_activity_stamp() {
    let mut motion = Motion::default();
    let anchor = cursor(-20, 1);
    let target = ScreenPoint { x: -18, y: 1 };
    assert_eq!(
        motion.pulse(MovementMode::Micro, 2, anchor, 7),
        Some(target)
    );
    assert_eq!(motion.return_to_anchor(cursor(-18, 1), 8), None);

    assert_eq!(
        motion.pulse(MovementMode::Micro, 2, anchor, 9),
        Some(target)
    );
    assert_eq!(motion.return_to_anchor(cursor(-19, 1), 9), None);

    assert_eq!(
        motion.pulse(MovementMode::Micro, 2, anchor, 9),
        Some(target)
    );
    assert_eq!(
        motion.return_to_anchor(cursor(-18, 1), 9),
        Some(ScreenPoint { x: -20, y: 1 })
    );
}

#[test]
fn settings_load_partial_and_clamp_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "interval_s = 117\ndistance_px = -2\n").unwrap();
    assert_eq!(
        settings::load(&path).unwrap(),
        Settings {
            interval_s: 115,
            distance_px: 1,
            ..Settings::default()
        }
    );
    std::fs::write(&path, "idle_delay_s = 999\n").unwrap();
    assert_eq!(settings::load(&path).unwrap().idle_delay_s, 300);
    std::fs::write(&path, "idle_delay_s = 45\nshortcut = 'Shift+F12'\n").unwrap();
    let fallback = settings::load(&path).unwrap();
    assert_eq!(fallback.idle_delay_s, 45);
    assert_eq!(fallback.shortcut, Shortcut::default());
    std::fs::write(&path, "interval_s = not valid TOML").unwrap();
    assert_eq!(settings::load(&path).unwrap(), Settings::default());
}

#[test]
fn settings_round_trip_replaces_previous_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("settings.toml");
    let chosen = Settings {
        mode: MovementMode::Circle,
        interval_s: 45,
        distance_px: 8,
        pause_on_activity: false,
        idle_delay_s: 95,
        show_tray_notice: false,
        shortcut: Shortcut::parse("Ctrl+Alt+F9").unwrap(),
    };
    settings::save(&path, Settings::default()).unwrap();
    settings::save(&path, chosen).unwrap();
    assert_eq!(settings::load(&path).unwrap(), chosen);
}

#[test]
fn shortcuts_validate_and_normalize_supported_keys() {
    assert_eq!(Shortcut::default().to_string(), "Ctrl+Shift+J");
    let function_key = Shortcut::parse(" shift + alt + control + f11 ").unwrap();
    assert_eq!(function_key.to_string(), "Ctrl+Alt+Shift+F11");
    assert_eq!(function_key.virtual_key(), 0x7a);
    assert_eq!(
        Shortcut::from_virtual_key(u32::from(b'K'), true, true, false),
        Shortcut::parse("Ctrl+Alt+K")
    );
    assert!(Shortcut::from_virtual_key(0x7b, true, false, false).is_none());
    assert!(Shortcut::from_virtual_key(u32::from(b'K'), false, false, true).is_none());
    assert_eq!(
        Shortcut::parse("CTRL+4").unwrap().virtual_key(),
        u32::from(b'4')
    );
    for invalid in [
        "J",
        "Shift+K",
        "Ctrl+Ctrl+J",
        "Win+J",
        "Ctrl+F12",
        "Alt+Tab",
        "Ctrl+",
    ] {
        assert_eq!(Shortcut::parse(invalid), None, "{invalid}");
    }
}

#[cfg(windows)]
#[test]
fn settings_keep_previous_file_when_replacement_fails() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "interval_s = 45\n").unwrap();
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(settings::save(&path, Settings::default()).is_err());
    drop(lock);
    assert_eq!(settings::load(&path).unwrap().interval_s, 45);
}
