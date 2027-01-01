#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Video,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaClip {
    pub kind: MediaKind,
    pub source: String,
    pub duration_seconds: f64,
    pub start_seconds: f64,
}

impl MediaClip {
    pub fn new(
        kind: MediaKind,
        source: impl Into<String>,
        duration_seconds: f64,
        start_seconds: f64,
    ) -> Result<Self, MediaError> {
        if !duration_seconds.is_finite()
            || duration_seconds < 0.0
            || !start_seconds.is_finite()
            || start_seconds < 0.0
        {
            return Err(MediaError {
                message: "media duration and start time must be finite and non-negative"
                    .to_string(),
            });
        }
        let source = source.into();
        if source.is_empty() {
            return Err(MediaError {
                message: "media source cannot be empty".to_string(),
            });
        }
        Ok(Self {
            kind,
            source,
            duration_seconds,
            start_seconds,
        })
    }

    pub fn end_seconds(&self) -> f64 {
        self.start_seconds + self.duration_seconds
    }

    pub fn contains_time(&self, time_seconds: f64) -> bool {
        time_seconds >= self.start_seconds && time_seconds <= self.end_seconds()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaError {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaTimeline {
    clips: Vec<MediaClip>,
}

impl MediaTimeline {
    pub fn new() -> Self {
        Self { clips: Vec::new() }
    }

    pub fn add(&mut self, clip: MediaClip) {
        self.clips.push(clip);
        self.clips.sort_by(|left, right| {
            left.start_seconds
                .partial_cmp(&right.start_seconds)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    pub fn clips(&self) -> &[MediaClip] {
        &self.clips
    }

    pub fn clips_at(&self, time_seconds: f64) -> Vec<&MediaClip> {
        self.clips
            .iter()
            .filter(|clip| clip.contains_time(time_seconds))
            .collect()
    }

    pub fn duration(&self) -> f64 {
        self.clips
            .iter()
            .map(MediaClip::end_seconds)
            .fold(0.0_f64, f64::max)
    }
}

impl Default for MediaTimeline {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_orders_and_finds_active_clips() {
        let mut timeline = MediaTimeline::new();
        timeline.add(MediaClip::new(MediaKind::Video, "scene.mp4", 5.0, 1.0).unwrap());
        timeline.add(MediaClip::new(MediaKind::Audio, "music.wav", 8.0, 0.0).unwrap());
        assert_eq!(timeline.duration(), 8.0);
        assert_eq!(timeline.clips_at(2.0).len(), 2);
        assert_eq!(timeline.clips()[0].kind, MediaKind::Audio);
    }

    #[test]
    fn rejects_invalid_media_metadata() {
        assert!(MediaClip::new(MediaKind::Audio, "", 1.0, 0.0).is_err());
        assert!(MediaClip::new(MediaKind::Video, "video.mp4", -1.0, 0.0).is_err());
    }
}
