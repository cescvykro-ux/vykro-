#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier(f64, f64, f64, f64),
}

impl Easing {
    pub fn sample(self, progress: f64) -> f64 {
        let progress = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => progress,
            Self::EaseIn => progress * progress * progress,
            Self::EaseOut => 1.0 - (1.0 - progress).powi(3),
            Self::EaseInOut => {
                if progress < 0.5 {
                    4.0 * progress * progress * progress
                } else {
                    1.0 - (-2.0 * progress + 2.0).powi(3) / 2.0
                }
            }
            Self::CubicBezier(x1, y1, x2, y2) => cubic_bezier(progress, x1, y1, x2, y2),
        }
    }
}

fn cubic_bezier(progress: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let inv = 1.0 - progress;
    let x =
        3.0 * inv * inv * progress * x1 + 3.0 * inv * progress * progress * x2 + progress.powi(3);
    let y =
        3.0 * inv * inv * progress * y1 + 3.0 * inv * progress * progress * y2 + progress.powi(3);
    y / x.max(f64::EPSILON)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Keyframe {
    pub time: f64,
    pub value: f64,
    pub easing: Easing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tween {
    keyframes: Vec<Keyframe>,
}

impl Tween {
    pub fn new(keyframes: Vec<Keyframe>) -> Result<Self, MotionError> {
        if keyframes.is_empty() {
            return Err(MotionError {
                message: "tween requires at least one keyframe".to_string(),
            });
        }
        let mut previous = f64::NEG_INFINITY;
        for keyframe in &keyframes {
            if keyframe.time < previous {
                return Err(MotionError {
                    message: "keyframes must be ordered by time".to_string(),
                });
            }
            previous = keyframe.time;
        }
        Ok(Self { keyframes })
    }

    pub fn sample(&self, time: f64) -> f64 {
        if time <= self.keyframes[0].time {
            return self.keyframes[0].value;
        }
        for pair in self.keyframes.windows(2) {
            let left = &pair[0];
            let right = &pair[1];
            if time <= right.time {
                let duration = right.time - left.time;
                if duration <= f64::EPSILON {
                    return right.value;
                }
                let progress = ((time - left.time) / duration).clamp(0.0, 1.0);
                let eased = left.easing.sample(progress);
                return left.value + (right.value - left.value) * eased;
            }
        }
        self.keyframes
            .last()
            .map(|keyframe| keyframe.value)
            .unwrap_or(0.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotionError {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spring {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
}

impl Spring {
    pub fn default_spring() -> Self {
        Self {
            stiffness: 180.0,
            damping: 18.0,
            mass: 1.0,
        }
    }

    pub fn step(
        &self,
        position: f64,
        velocity: f64,
        target: f64,
        delta_seconds: f64,
    ) -> (f64, f64) {
        let delta_seconds = delta_seconds.max(0.0);
        let acceleration =
            (target - position) * self.stiffness / self.mass - velocity * self.damping / self.mass;
        let velocity = velocity + acceleration * delta_seconds;
        let position = position + velocity * delta_seconds;
        (position, velocity)
    }

    pub fn is_settled(position: f64, velocity: f64, target: f64) -> bool {
        (position - target).abs() < 0.001 && velocity.abs() < 0.001
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    tweens: Vec<(String, Tween)>,
    duration: f64,
}

impl Timeline {
    pub fn new(duration: f64) -> Result<Self, MotionError> {
        if !duration.is_finite() || duration < 0.0 {
            return Err(MotionError {
                message: "timeline duration must be finite and non-negative".to_string(),
            });
        }
        Ok(Self {
            tweens: Vec::new(),
            duration,
        })
    }

    pub fn add(&mut self, name: impl Into<String>, tween: Tween) {
        self.tweens.push((name.into(), tween));
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn sample(&self, time: f64) -> Vec<(String, f64)> {
        let time = time.clamp(0.0, self.duration);
        self.tweens
            .iter()
            .map(|(name, tween)| (name.clone(), tween.sample(time)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tween_interpolates_in_order() {
        let tween = Tween::new(vec![
            Keyframe {
                time: 0.0,
                value: 0.0,
                easing: Easing::Linear,
            },
            Keyframe {
                time: 1.0,
                value: 100.0,
                easing: Easing::Linear,
            },
        ])
        .unwrap();
        assert_eq!(tween.sample(0.5), 50.0);
        assert_eq!(tween.sample(2.0), 100.0);
    }

    #[test]
    fn spring_moves_toward_target_and_settles() {
        let spring = Spring::default_spring();
        let mut position = 0.0;
        let mut velocity = 0.0;
        for _ in 0..600 {
            (position, velocity) = spring.step(position, velocity, 100.0, 1.0 / 60.0);
        }
        assert!(Spring::is_settled(position, velocity, 100.0));
    }

    #[test]
    fn timeline_is_clamped_and_names_values() {
        let mut timeline = Timeline::new(2.0).unwrap();
        timeline.add(
            "x",
            Tween::new(vec![
                Keyframe {
                    time: 0.0,
                    value: 10.0,
                    easing: Easing::Linear,
                },
                Keyframe {
                    time: 2.0,
                    value: 30.0,
                    easing: Easing::Linear,
                },
            ])
            .unwrap(),
        );
        assert_eq!(timeline.sample(-1.0), vec![("x".to_string(), 10.0)]);
        assert_eq!(timeline.sample(3.0), vec![("x".to_string(), 30.0)]);
    }

    #[test]
    fn rejects_bad_timeline_and_keyframes() {
        assert!(Tween::new(vec![]).is_err());
        assert!(
            Tween::new(vec![
                Keyframe {
                    time: 2.0,
                    value: 1.0,
                    easing: Easing::Linear
                },
                Keyframe {
                    time: 1.0,
                    value: 2.0,
                    easing: Easing::Linear
                },
            ])
            .is_err()
        );
        assert!(Timeline::new(-1.0).is_err());
    }
}
