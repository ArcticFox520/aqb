use std::collections::HashMap;
use std::sync::Arc;

use aqb_application::jobs::JobHandler;
use aqb_domain::JobKind;

#[derive(Clone, Default)]
pub struct JobDispatcher {
    handlers: HashMap<JobKind, Arc<dyn JobHandler>>,
}

impl JobDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, kind: JobKind, handler: Arc<dyn JobHandler>) {
        self.handlers.insert(kind, handler);
    }

    pub fn handler(&self, kind: JobKind) -> Option<Arc<dyn JobHandler>> {
        self.handlers.get(&kind).cloned()
    }
}
