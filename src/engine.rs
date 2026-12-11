use crate::settings::Settings;
use std::time::{Duration, Instant};

const RETURN_DELAY: Duration = Duration::from_millis(80);
const RETURN_LIFETIME: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Stopped,
    Waiting,
    Running,
    Paused,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActivityStamp {
    pub at: Instant,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveStep {
    Pulse,
    Return,
}

pub enum EngineEvent {
    Toggle,
    Activity(ActivityStamp),
    Timer(Option<ActivityStamp>),
    SettingsChanged(Settings),
    MicroSent,
    SessionLocked,
    InputFailed,
}

#[derive(Debug)]
pub struct Snapshot {
    pub phase: Phase,
    pub remaining_seconds: Option<u64>,
    pub settings: Settings,
}

pub struct Engine {
    settings: Settings,
    schedule: Schedule,
    latest_activity: Option<ActivityStamp>,
}

enum Schedule {
    Stopped,
    Waiting {
        quiet_since: Instant,
    },
    Running {
        next: Instant,
        return_since: Option<Instant>,
    },
    Paused,
    Unavailable,
}

impl Engine {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings: settings.normalized(),
            schedule: Schedule::Stopped,
            latest_activity: None,
        }
    }

    pub fn apply(&mut self, event: EngineEvent, now: Instant) -> Option<MoveStep> {
        match event {
            EngineEvent::Toggle if self.is_armed() => self.schedule = Schedule::Paused,
            EngineEvent::Toggle => self.arm(now),
            EngineEvent::Activity(activity) => self.observe(activity),
            EngineEvent::Timer(activity) => {
                if let Some(activity) = activity {
                    self.observe(activity);
                }
                return self.on_timer(now);
            }
            EngineEvent::SettingsChanged(settings) => self.update_settings(settings, now),
            EngineEvent::MicroSent => {
                if let Schedule::Running { return_since, .. } = &mut self.schedule {
                    *return_since = Some(now);
                }
            }
            EngineEvent::SessionLocked if self.is_armed() => self.schedule = Schedule::Paused,
            EngineEvent::SessionLocked => {}
            EngineEvent::InputFailed => self.schedule = Schedule::Unavailable,
        }
        None
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        match self.schedule {
            Schedule::Waiting { quiet_since } => Some(quiet_since + self.settings.idle_delay()),
            Schedule::Running { next, return_since } => {
                Some(return_since.map_or(next, |at| next.min(at + RETURN_DELAY)))
            }
            _ => None,
        }
    }

    pub fn snapshot(&self, now: Instant) -> Snapshot {
        let (phase, countdown) = match self.schedule {
            Schedule::Stopped => (Phase::Stopped, None),
            Schedule::Waiting { quiet_since } => (
                Phase::Waiting,
                Some(quiet_since + self.settings.idle_delay()),
            ),
            Schedule::Running { next, .. } => (Phase::Running, Some(next)),
            Schedule::Paused => (Phase::Paused, None),
            Schedule::Unavailable => (Phase::Unavailable, None),
        };
        Snapshot {
            phase,
            remaining_seconds: countdown.map(|deadline| {
                let wait = deadline.saturating_duration_since(now);
                wait.as_secs() + u64::from(wait.subsec_nanos() > 0)
            }),
            settings: self.settings,
        }
    }

    pub fn is_armed(&self) -> bool {
        matches!(
            self.schedule,
            Schedule::Waiting { .. } | Schedule::Running { .. }
        )
    }

    fn arm(&mut self, now: Instant) {
        self.schedule = if self.settings.pause_on_activity {
            Schedule::Waiting { quiet_since: now }
        } else {
            self.running_after(now)
        };
    }

    fn running_after(&self, now: Instant) -> Schedule {
        Schedule::Running {
            next: now + self.settings.interval(),
            return_since: None,
        }
    }

    fn update_settings(&mut self, settings: Settings, now: Instant) {
        let previous = self.settings;
        self.settings = settings.normalized();
        if self.is_armed() && previous.pause_on_activity != self.settings.pause_on_activity {
            self.arm(now);
        } else if let Schedule::Running { next, return_since } = &mut self.schedule {
            if previous.interval_s != self.settings.interval_s {
                *next = now + self.settings.interval();
            }
            if previous.mode != self.settings.mode
                || previous.distance_px != self.settings.distance_px
            {
                *return_since = None;
            }
        }
    }

    fn observe(&mut self, activity: ActivityStamp) {
        if self
            .latest_activity
            .is_some_and(|seen| seen.at >= activity.at)
        {
            return;
        }
        self.latest_activity = Some(activity);

        if self.settings.pause_on_activity {
            match &mut self.schedule {
                Schedule::Waiting { quiet_since } => *quiet_since = (*quiet_since).max(activity.at),
                Schedule::Running { .. } => {
                    self.schedule = Schedule::Waiting {
                        quiet_since: activity.at,
                    }
                }
                _ => {}
            }
        }
    }

    fn on_timer(&mut self, now: Instant) -> Option<MoveStep> {
        match &mut self.schedule {
            Schedule::Waiting { quiet_since }
                if now >= *quiet_since + self.settings.idle_delay() =>
            {
                self.schedule = self.running_after(now);
                Some(MoveStep::Pulse)
            }
            Schedule::Running { next, return_since } => {
                if let Some(sent) = *return_since
                    && now >= sent + RETURN_DELAY
                {
                    *return_since = None;
                    if now <= sent + RETURN_LIFETIME {
                        return Some(MoveStep::Return);
                    }
                }
                if now >= *next {
                    *next = now + self.settings.interval();
                    return Some(MoveStep::Pulse);
                }
                None
            }
            _ => None,
        }
    }
}
