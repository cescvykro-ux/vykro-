#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn normalized(self) -> Option<Self> {
        let length = self.length();
        if length <= f64::EPSILON {
            None
        } else {
            Some(Self {
                x: self.x / length,
                y: self.y / length,
            })
        }
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;
    fn add(self, right: Self) -> Self {
        Self {
            x: self.x + right.x,
            y: self.y + right.y,
        }
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;
    fn sub(self, right: Self) -> Self {
        Self {
            x: self.x - right.x,
            y: self.y - right.y,
        }
    }
}

impl std::ops::Mul<f64> for Vec2 {
    type Output = Self;
    fn mul(self, scale: f64) -> Self {
        Self {
            x: self.x * scale,
            y: self.y * scale,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D {
    pub translation: Vec2,
    pub scale: Vec2,
    pub rotation_radians: f64,
}

impl Transform2D {
    pub fn identity() -> Self {
        Self {
            translation: Vec2::ZERO,
            scale: Vec2::new(1.0, 1.0),
            rotation_radians: 0.0,
        }
    }

    pub fn transform(self, point: Vec2) -> Vec2 {
        let cosine = self.rotation_radians.cos();
        let sine = self.rotation_radians.sin();
        let scaled = Vec2::new(point.x * self.scale.x, point.y * self.scale.y);
        Vec2::new(
            scaled.x * cosine - scaled.y * sine + self.translation.x,
            scaled.x * sine + scaled.y * cosine + self.translation.y,
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PathCommand {
    MoveTo(Vec2),
    LineTo(Vec2),
    QuadraticTo(Vec2, Vec2),
    CubicTo(Vec2, Vec2, Vec2),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    commands: Vec<PathCommand>,
}

impl Path {
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
        }
    }

    pub fn move_to(mut self, point: Vec2) -> Self {
        self.commands.push(PathCommand::MoveTo(point));
        self
    }

    pub fn line_to(mut self, point: Vec2) -> Self {
        self.commands.push(PathCommand::LineTo(point));
        self
    }

    pub fn quadratic_to(mut self, control: Vec2, point: Vec2) -> Self {
        self.commands.push(PathCommand::QuadraticTo(control, point));
        self
    }

    pub fn cubic_to(mut self, control_a: Vec2, control_b: Vec2, point: Vec2) -> Self {
        self.commands
            .push(PathCommand::CubicTo(control_a, control_b, point));
        self
    }

    pub fn close(mut self) -> Self {
        self.commands.push(PathCommand::Close);
        self
    }

    pub fn commands(&self) -> &[PathCommand] {
        &self.commands
    }

    pub fn transformed(&self, transform: Transform2D) -> Self {
        let commands = self
            .commands
            .iter()
            .map(|command| match command {
                PathCommand::MoveTo(point) => PathCommand::MoveTo(transform.transform(*point)),
                PathCommand::LineTo(point) => PathCommand::LineTo(transform.transform(*point)),
                PathCommand::QuadraticTo(control, point) => PathCommand::QuadraticTo(
                    transform.transform(*control),
                    transform.transform(*point),
                ),
                PathCommand::CubicTo(control_a, control_b, point) => PathCommand::CubicTo(
                    transform.transform(*control_a),
                    transform.transform(*control_b),
                    transform.transform(*point),
                ),
                PathCommand::Close => PathCommand::Close,
            })
            .collect();
        Self { commands }
    }
}

impl Default for Path {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_operations_are_correct() {
        assert_eq!(
            (Vec2::new(1.0, 2.0) + Vec2::new(3.0, 4.0)).length(),
            (Vec2::new(4.0, 6.0)).length()
        );
        assert_eq!(Vec2::new(3.0, 4.0).normalized(), Some(Vec2::new(0.6, 0.8)));
    }

    #[test]
    fn transform_applies_translation_scale_and_rotation() {
        let transform = Transform2D {
            translation: Vec2::new(10.0, 20.0),
            scale: Vec2::new(2.0, 2.0),
            rotation_radians: std::f64::consts::FRAC_PI_2,
        };
        let point = transform.transform(Vec2::new(1.0, 0.0));
        assert!((point.x - 10.0).abs() < 1e-9);
        assert!((point.y - 22.0).abs() < 1e-9);
    }

    #[test]
    fn path_supports_transform() {
        let path = Path::new()
            .move_to(Vec2::new(1.0, 1.0))
            .line_to(Vec2::new(2.0, 2.0))
            .close();
        let transformed = path.transformed(Transform2D {
            translation: Vec2::new(10.0, 0.0),
            scale: Vec2::new(1.0, 1.0),
            rotation_radians: 0.0,
        });
        assert_eq!(
            transformed.commands()[0],
            PathCommand::MoveTo(Vec2::new(11.0, 1.0))
        );
    }
}
