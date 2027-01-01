use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

#[derive(Debug)]
pub struct TaskError {
    pub message: String,
}

pub struct TaskHandle<T>
where
    T: Send + 'static,
{
    handle: thread::JoinHandle<T>,
    cancellation: Arc<AtomicBool>,
}

impl<T> TaskHandle<T>
where
    T: Send + 'static,
{
    pub fn join(self) -> Result<T, TaskError> {
        self.handle.join().map_err(|_| TaskError {
            message: "task panicked".to_string(),
        })
    }

    pub fn cancel(&self) {
        self.cancellation.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancellation.load(Ordering::Acquire)
    }
}

pub fn spawn_task<T, F>(task: F) -> TaskHandle<T>
where
    T: Send + 'static,
    F: FnOnce(Arc<AtomicBool>) -> T + Send + 'static,
{
    let cancellation = Arc::new(AtomicBool::new(false));
    let task_cancellation = Arc::clone(&cancellation);
    let handle = thread::spawn(move || task(task_cancellation));
    TaskHandle {
        handle,
        cancellation,
    }
}

pub struct TaskGroup<T>
where
    T: Send + 'static,
{
    tasks: Vec<TaskHandle<T>>,
}

impl<T> TaskGroup<T>
where
    T: Send + 'static,
{
    pub fn new() -> Self {
        Self { tasks: Vec::new() }
    }

    pub fn spawn<F>(&mut self, task: F)
    where
        F: FnOnce(Arc<AtomicBool>) -> T + Send + 'static,
    {
        self.tasks.push(spawn_task(task));
    }

    pub fn cancel_all(&self) {
        for task in &self.tasks {
            task.cancel();
        }
    }

    pub fn join_all(self) -> Result<Vec<T>, TaskError> {
        let mut results = Vec::with_capacity(self.tasks.len());
        for task in self.tasks {
            results.push(task.join()?);
        }
        Ok(results)
    }
}

impl<T> Default for TaskGroup<T>
where
    T: Send + 'static,
{
    fn default() -> Self {
        Self::new()
    }
}

pub fn timeout<T>(
    duration: Duration,
    task: impl FnOnce() -> T + Send + 'static,
) -> Result<T, TaskError>
where
    T: Send + 'static,
{
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    thread::spawn(move || {
        let _ = sender.send(task());
    });
    receiver.recv_timeout(duration).map_err(|error| TaskError {
        message: format!("task timed out or channel closed: {error}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_group_runs_and_cancels() {
        let mut group = TaskGroup::new();
        group.spawn(|_| 20);
        group.spawn(|_| 22);
        assert_eq!(group.join_all().unwrap(), vec![20, 22]);

        let task = spawn_task(|cancelled| {
            while !cancelled.load(Ordering::Acquire) {
                thread::yield_now();
            }
            42
        });
        task.cancel();
        assert_eq!(task.join().unwrap(), 42);
    }

    #[test]
    fn timeout_returns_before_slow_task() {
        let result = timeout(Duration::from_millis(10), || {
            thread::sleep(Duration::from_millis(100));
            42
        });
        assert!(result.is_err());
    }
}
