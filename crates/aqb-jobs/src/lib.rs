//! Persistent job queue and worker infrastructure.

pub mod dispatcher;
pub mod worker;

pub use dispatcher::JobDispatcher;
pub use worker::{JobWorker, WorkerConfig, WorkerError};
