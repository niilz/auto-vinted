use super::{BrowserCommand, CommandOutcome, Duration, Instant, QueuedCommand, Value, json};

// A single form cannot safely run two mutating operations concurrently. A lost
// acknowledgement must never cause a photo upload or a selection to be replayed.
#[derive(Default)]
pub(super) struct CommandQueue {
    tab: Option<String>,
    run: Option<String>,
    sequence: u64,
    deadline: Option<Instant>,
    pending: Option<QueuedCommand>,
    completed: Option<CommandOutcome>,
}
impl CommandQueue {
    // Manual CLI diagnostics can precede an agent, but never interrupt one.
    pub fn accepts_run(&mut self, run: &str) -> bool {
        if run.is_empty() {
            return self.run.is_none();
        }
        if run.len() > 64 || !run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        self.run.get_or_insert_with(|| run.to_owned()) == run
    }
    pub fn accepts_tab(&mut self, tab: &str) -> bool {
        if tab.is_empty() || tab.len() > 64 {
            return false;
        }
        self.tab.get_or_insert_with(|| tab.to_owned()) == tab
    }
    fn expire(&mut self) {
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            self.deadline = None;
            self.pending = None;
        }
    }
    pub fn enqueue(&mut self, command: BrowserCommand, ttl: Duration) -> Option<u64> {
        self.expire();
        if self.deadline.is_some() {
            return None;
        }
        self.sequence += 1;
        self.deadline = Some(Instant::now() + ttl.min(Duration::from_secs(60)));
        self.pending = Some(QueuedCommand {
            id: self.sequence,
            command,
        });
        Some(self.sequence)
    }
    pub fn pop_next(&mut self) -> Option<QueuedCommand> {
        self.expire();
        self.pending.take()
    }
    pub fn record_result(&mut self, result: CommandOutcome) -> Option<&CommandOutcome> {
        self.expire();
        if result.id != self.sequence || self.pending.is_some() {
            return None;
        }
        self.deadline.take()?;
        Some(self.completed.insert(result))
    }
    pub fn lookup(&mut self, id: u64) -> Option<Value> {
        self.expire();
        if let Some(done) = &self.completed
            && done.id == id
        {
            return Some(json!({"id":id,"status":"done","result":done}));
        }
        (id == self.sequence && self.deadline.is_some())
            .then(|| json!({"id":id,"status":"pending"}))
    }
}

#[test]
fn a_second_agent_cannot_join_an_active_form() {
    let mut queue = CommandQueue::default();
    assert!(queue.accepts_run("run-1"));
    assert!(queue.accepts_run("run-1"));
    assert!(!queue.accepts_run("run-2"));
    assert!(!queue.accepts_run(""));
}

#[test]
fn expired_command_is_not_dispatched_or_acknowledged() {
    let mut queue = CommandQueue::default();
    let id = queue
        .enqueue(
            BrowserCommand::InspectDom {
                note: String::new(),
            },
            Duration::ZERO,
        )
        .unwrap();
    assert!(queue.pop_next().is_none());
    assert!(queue.lookup(id).is_none());
    assert!(
        queue
            .record_result(CommandOutcome {
                id,
                ok: true,
                detail: String::new(),
                snapshot: None
            })
            .is_none()
    );
}
