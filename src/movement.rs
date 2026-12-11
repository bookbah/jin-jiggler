use crate::settings::MovementMode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScreenPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScreenBounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct CursorContext {
    pub point: ScreenPoint,
    pub monitor: ScreenBounds,
    pub desktop: ScreenBounds,
}

#[derive(Default)]
pub struct Motion {
    pattern: Option<Pattern>,
    micro: Option<MicroMove>,
}

struct Pattern {
    anchor: ScreenPoint,
    expected: ScreenPoint,
    monitor: ScreenBounds,
    mode: MovementMode,
    distance: i32,
    index: usize,
}

struct MicroMove {
    anchor: ScreenPoint,
    target: ScreenPoint,
    monitor: ScreenBounds,
    sequence: u64,
}

impl Motion {
    pub fn pulse(
        &mut self,
        mode: MovementMode,
        distance: i32,
        cursor: CursorContext,
        sequence: u64,
    ) -> Option<ScreenPoint> {
        self.micro = None;
        if mode == MovementMode::Micro {
            self.pattern = None;
            let target = cursor.monitor.inward_offset(cursor.point, distance);
            if target == cursor.point {
                return None;
            }
            self.micro = Some(MicroMove {
                anchor: cursor.point,
                target,
                monitor: cursor.monitor,
                sequence,
            });
            return Some(target);
        }

        if self.pattern.as_ref().is_none_or(|pattern| {
            pattern.expected != cursor.point
                || pattern.monitor != cursor.monitor
                || pattern.mode != mode
                || pattern.distance != distance
        }) {
            self.pattern = Some(Pattern {
                anchor: cursor.point,
                expected: cursor.point,
                monitor: cursor.monitor,
                mode,
                distance,
                index: 0,
            });
        }
        self.pattern.as_mut()?.next()
    }

    pub fn return_to_anchor(
        &mut self,
        cursor: CursorContext,
        sequence: u64,
    ) -> Option<ScreenPoint> {
        let micro = self.micro.take()?;
        (micro.sequence == sequence
            && cursor.point == micro.target
            && cursor.monitor == micro.monitor)
            .then_some(micro.anchor)
    }
}

impl ScreenBounds {
    fn clamp(self, x: i32, y: i32) -> ScreenPoint {
        ScreenPoint {
            x: x.clamp(self.left, self.right - 1),
            y: y.clamp(self.top, self.bottom - 1),
        }
    }

    fn inward_offset(self, from: ScreenPoint, distance: i32) -> ScreenPoint {
        let right = self.right - 1 - from.x;
        let left = from.x - self.left;
        let dx = if right >= distance || right >= left {
            distance
        } else {
            -distance
        };
        let target = self.clamp(from.x + dx, from.y);
        if target == from {
            let down = self.bottom - 1 - from.y;
            let up = from.y - self.top;
            let dy = if down >= distance || down >= up {
                distance
            } else {
                -distance
            };
            return self.clamp(from.x, from.y + dy);
        }
        target
    }
}

impl Pattern {
    fn next(&mut self) -> Option<ScreenPoint> {
        let target = match self.mode {
            MovementMode::BackAndForth => {
                let target = if self.index == 0 {
                    self.monitor.inward_offset(self.anchor, self.distance)
                } else {
                    self.anchor
                };
                self.index = 1 - self.index;
                target
            }
            MovementMode::Circle => {
                let diagonal =
                    (f64::from(self.distance) * std::f64::consts::FRAC_1_SQRT_2).round() as i32;
                let d = self.distance;
                let offsets = [
                    (d, 0),
                    (diagonal, diagonal),
                    (0, d),
                    (-diagonal, diagonal),
                    (-d, 0),
                    (-diagonal, -diagonal),
                    (0, -d),
                    (diagonal, -diagonal),
                ];
                let mut target = self.expected;
                for _ in 0..offsets.len() {
                    let (x, y) = offsets[self.index];
                    self.index = (self.index + 1) % offsets.len();
                    target = self.monitor.clamp(self.anchor.x + x, self.anchor.y + y);
                    if target != self.expected {
                        break;
                    }
                }
                target
            }
            MovementMode::Micro => return None,
        };

        if target == self.expected {
            return None;
        }
        self.expected = target;
        Some(target)
    }
}
