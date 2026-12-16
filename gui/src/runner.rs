//! Device calls run one at a time off the GUI thread, since a sleeping mouse takes seconds to fail. Each job runs with
//! the device and returns what to do with the page once it's done; the page applies those on its own thread.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

/// What a finished job does to the page that asked for it.
pub type Apply<P> = Box<dyn FnOnce(&mut P) + Send>;
type Job<D, P> = Box<dyn FnOnce(&mut D) -> Apply<P> + Send>;

pub struct Runner<D, P> {
    mode: Mode<D, P>,
}

enum Mode<D, P> {
    Thread { jobs: Sender<Job<D, P>>, done: Receiver<Apply<P>> },
    Inline { device: D, done: VecDeque<Apply<P>> },
}

impl<D: Send + 'static, P: 'static> Runner<D, P> {
    /// Jobs run on a thread of their own; `wake` is called after each, so the window draws the result.
    pub fn thread(mut device: D, wake: impl Fn() + Send + 'static) -> Runner<D, P> {
        let (jobs, queue) = channel::<Job<D, P>>();
        let (finished, done) = channel();
        thread::spawn(move || {
            for job in queue {
                if finished.send(job(&mut device)).is_err() {
                    break;
                }
                wake();
            }
        });
        Runner { mode: Mode::Thread { jobs, done } }
    }

    /// Jobs run straight away, on the caller's thread: for tests.
    pub fn inline(device: D) -> Runner<D, P> {
        Runner { mode: Mode::Inline { device, done: VecDeque::new() } }
    }

    pub fn submit(&mut self, job: impl FnOnce(&mut D) -> Apply<P> + Send + 'static) {
        match &mut self.mode {
            Mode::Thread { jobs, .. } => {
                // The thread only stops when this runner is dropped, so a send can't fail while it's here.
                jobs.send(Box::new(job)).expect("the device thread is gone");
            }
            Mode::Inline { device, done } => done.push_back(job(device)),
        }
    }

    /// The finished jobs, oldest first.
    pub fn finished(&mut self) -> Vec<Apply<P>> {
        match &mut self.mode {
            Mode::Thread { done, .. } => done.try_iter().collect(),
            Mode::Inline { done, .. } => done.drain(..).collect(),
        }
    }
}
