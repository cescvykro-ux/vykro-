use crate::runtime::graphics::{Transform2D, Vec2};

#[derive(Debug, Clone, PartialEq)]
pub struct SceneNode {
    pub name: String,
    pub transform: Transform2D,
    pub children: Vec<SceneNode>,
}

impl SceneNode {
    pub fn new(name: impl Into<String>, transform: Transform2D) -> Self {
        Self {
            name: name.into(),
            transform,
            children: Vec::new(),
        }
    }

    pub fn add_child(&mut self, child: SceneNode) {
        self.children.push(child);
    }

    pub fn world_transform(&self) -> Transform2D {
        self.transform
    }

    pub fn find_mut(&mut self, name: &str) -> Option<&mut SceneNode> {
        if self.name == name {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(name) {
                return Some(found);
            }
        }
        None
    }

    pub fn flattened(&self) -> Vec<(String, Transform2D)> {
        let mut result = vec![(self.name.clone(), self.world_transform())];
        for child in &self.children {
            result.extend(child.flattened());
        }
        result
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Camera2D {
    pub position: Vec2,
    pub zoom: f64,
}

impl Camera2D {
    pub fn new(position: Vec2, zoom: f64) -> Result<Self, SceneError> {
        if !zoom.is_finite() || zoom <= 0.0 {
            return Err(SceneError {
                message: "camera zoom must be finite and positive".to_string(),
            });
        }
        Ok(Self { position, zoom })
    }

    pub fn view_transform(&self) -> Transform2D {
        Transform2D {
            translation: Vec2::new(-self.position.x, -self.position.y),
            scale: Vec2::new(self.zoom, self.zoom),
            rotation_radians: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneError {
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_hierarchy_finds_nodes_and_flattens() {
        let mut root = SceneNode::new("world", Transform2D::identity());
        root.add_child(SceneNode::new("camera", Transform2D::identity()));
        root.find_mut("camera").unwrap().transform.translation = Vec2::new(10.0, 0.0);
        assert_eq!(root.flattened().len(), 2);
    }

    #[test]
    fn camera_rejects_invalid_zoom() {
        assert!(Camera2D::new(Vec2::ZERO, 0.0).is_err());
    }
}
