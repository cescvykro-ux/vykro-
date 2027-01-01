use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

pub fn channel_pair<T>() -> (Sender<T>, Receiver<T>) {
    channel()
}

pub fn spawn_task<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
) -> thread::JoinHandle<T> {
    thread::spawn(task)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_and_task_execute() {
        let (sender, receiver) = channel_pair();
        let task = spawn_task(move || {
            sender.send(42).expect("channel should receive");
            42
        });
        assert_eq!(receiver.recv(), Ok(42));
        assert_eq!(task.join().expect("task should not panic"), 42);
    }
}
