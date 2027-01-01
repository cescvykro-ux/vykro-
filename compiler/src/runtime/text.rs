#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextBuffer(String);

impl TextBuffer {
    pub fn new() -> Self {
        Self(String::new())
    }

    pub fn from_text(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn push(&mut self, text: &str) {
        self.0.push_str(text);
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.0.contains(needle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_buffer_builds_and_searches_utf8_text() {
        let mut text = TextBuffer::from_text("Vykro ");
        text.push("🚀");
        assert_eq!(text.len(), text.as_str().len());
        assert!(text.contains("🚀"));
    }
}
