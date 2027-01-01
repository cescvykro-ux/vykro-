use std::mem;

#[derive(Debug)]
pub struct Arena<T> {
    values: Vec<T>,
}

impl<T> Arena<T> {
    pub fn new() -> Self {
        Self { values: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            values: Vec::with_capacity(capacity),
        }
    }

    pub fn allocate(&mut self, value: T) -> usize {
        let index = self.values.len();
        self.values.push(value);
        index
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.values.get(index)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.values.get_mut(index)
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn clear(&mut self) {
        self.values.clear();
    }

    pub fn drain(&mut self) -> Vec<T> {
        mem::take(&mut self.values)
    }
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub struct ResourceGuard<T, F>
where
    F: FnOnce(&mut T),
{
    value: Option<T>,
    cleanup: Option<F>,
}

impl<T, F> ResourceGuard<T, F>
where
    F: FnOnce(&mut T),
{
    pub fn new(value: T, cleanup: F) -> Self {
        Self {
            value: Some(value),
            cleanup: Some(cleanup),
        }
    }

    pub fn get(&self) -> &T {
        self.value
            .as_ref()
            .expect("resource guard value is present while guard is alive")
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.value
            .as_mut()
            .expect("resource guard value is present while guard is alive")
    }

    pub fn release(mut self) {
        if let (Some(value), Some(cleanup)) = (self.value.as_mut(), self.cleanup.take()) {
            cleanup(value);
        }
        self.value = None;
    }
}

impl<T, F> Drop for ResourceGuard<T, F>
where
    F: FnOnce(&mut T),
{
    fn drop(&mut self) {
        if let (Some(value), Some(cleanup)) = (self.value.as_mut(), self.cleanup.take()) {
            cleanup(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn arena_allocates_and_resets_values() {
        let mut arena = Arena::with_capacity(4);
        let first = arena.allocate("one");
        let second = arena.allocate("two");
        assert_eq!(arena.get(first), Some(&"one"));
        *arena.get_mut(second).unwrap() = "changed";
        assert_eq!(arena.get(second), Some(&"changed"));
        arena.clear();
        assert!(arena.is_empty());
    }

    #[test]
    fn resource_guard_runs_deterministic_cleanup() {
        let cleaned = Cell::new(false);
        let guard = ResourceGuard::new(42, |_| cleaned.set(true));
        assert_eq!(guard.get(), &42);
        guard.release();
        assert!(cleaned.get());
    }
}
