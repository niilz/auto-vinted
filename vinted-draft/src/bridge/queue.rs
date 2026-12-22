use super::{BrowserCommand, CommandOutcome, Duration, Instant, QueuedCommand, Value, json};

// A single form cannot safely run two mutating operations concurrently. A lost
// acknowledgement must never cause a photo upload or a selection to be replayed.
#[derive(Default)]
enum TabMode {
    #[default]
    Manual,
    Opening {
        ticket: String,
        claimed: bool,
        expires: Instant,
    },
    Managed(String),
    Parked,
}

#[derive(Default)]
pub(super) struct CommandQueue {
    mode: TabMode,
    tab: Option<String>,
    run: Option<String>,
    sequence: u64,
    deadline: Option<Instant>,
    inspecting: bool,
    pending: Option<QueuedCommand>,
    completed: Option<CommandOutcome>,
}
impl CommandQueue {
    // Manual CLI diagnostics can precede an agent, but never interrupt one.
    pub fn accepts_run(&mut self, run: &str) -> bool {
        if matches!(self.mode, TabMode::Parked) {
            return false;
        }
        if run.is_empty() {
            return self.run.is_none();
        }
        if run.len() > 64 || !run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        self.run.get_or_insert_with(|| run.to_owned()) == run
    }
    // A managed run owns the queue from the opening request until explicit
    // release, even between individual commands. Never steal an interactive run.
    pub fn open_tab(&mut self, run: &str) -> bool {
        self.expire();
        if self.deadline.is_some()
            || self.run.is_some()
            || run.is_empty()
            || run.len() > 64
            || !run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_err() {
            return false;
        }
        self.mode = TabMode::Opening {
            ticket: format!("{:032x}", u128::from_le_bytes(bytes)),
            claimed: false,
            expires: Instant::now() + Duration::from_secs(60),
        };
        self.run = Some(run.to_owned());
        self.completed = None;
        true
    }
    pub fn take_ticket(&mut self) -> Option<String> {
        if let TabMode::Opening {
            ticket,
            claimed,
            expires,
        } = &mut self.mode
            && !*claimed
            && Instant::now() < *expires
        {
            // Lost response: fail closed rather than opening a duplicate tab.
            *claimed = true;
            return Some(ticket.clone());
        }
        None
    }
    pub fn finish_tab(&mut self, run: &str) -> bool {
        self.expire();
        if matches!(self.mode, TabMode::Manual)
            || self.run.as_deref() != Some(run)
            || (self.deadline.is_some() && !self.inspecting)
        {
            return false;
        }
        // A timed-out inspection may still be queued during the TTL grace period.
        // It is safe to cancel a read, never an unacknowledged write.
        self.deadline = None;
        self.pending = None;
        self.mode = TabMode::Parked;
        self.completed = None;
        self.run = None;
        true
    }
    pub fn accepts_tab(&mut self, tab: &str, launch: &str) -> bool {
        if tab.is_empty() || tab.len() > 64 {
            return false;
        }
        match &self.mode {
            TabMode::Manual => {
                launch.is_empty() && self.tab.get_or_insert_with(|| tab.to_owned()) == tab
            }
            TabMode::Opening {
                ticket,
                claimed: true,
                expires,
            } if ticket == launch
                && Instant::now() < *expires
                && self.tab.as_deref() != Some(tab) =>
            {
                self.tab = Some(tab.to_owned());
                self.mode = TabMode::Managed(launch.to_owned());
                true
            }
            TabMode::Managed(ticket) => ticket == launch && self.tab.as_deref() == Some(tab),
            _ => false,
        }
    }
    /// Fixed controls can start a workflow. Category-specific IDs are only valid
    /// in the most recent successful observation; diagnostic text never grants a click.
    pub fn permits_target(&self, command: &BrowserCommand) -> bool {
        if matches!(self.mode, TabMode::Opening { .. }) {
            return matches!(command, BrowserCommand::InspectDom { .. });
        }
        let dom = self
            .completed
            .as_ref()
            .filter(|r| r.ok)
            .and_then(|r| r.snapshot.as_ref())
            .filter(|s| s.is_draft_page());
        let matches = |item: &Value, target: &str| {
            ["id", "data_testid", "handle"]
                .iter()
                .any(|key| item[*key] == target)
        };
        match command {
            BrowserCommand::SetText { target, .. } => {
                matches!(
                    target.as_str(),
                    "title--input"
                        | "description--input"
                        | "price-input--input"
                        | "brand-search--input"
                ) || dom.is_some_and(|s| s.fields.iter().any(|f| matches(f, target)))
            }
            // Non-exact requests are restricted to help and close actions by validate_command.
            BrowserCommand::Click {
                target,
                exact: true,
            } => {
                matches!(
                    target.as_str(),
                    "catalog-select-dropdown-input"
                        | "brand-select-dropdown-input"
                        | "color-select-dropdown-input"
                        | "category-material-multi-list-input"
                        | "category-condition-single-list-input"
                        | "category-size-single-grid-input"
                        | "measurements-guide"
                ) || dom.is_some_and(|s| {
                    s.open_options
                        .iter()
                        .chain(&s.fields)
                        .any(|item| matches(item, target))
                        || s.buttons.iter().any(|item| {
                            matches(item, target)
                                && (target.ends_with("-input")
                                    || target.ends_with("-package-size--cell")
                                    || target.starts_with("catalog-"))
                        })
                })
            }
            _ => true,
        }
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
        self.inspecting = matches!(command, BrowserCommand::InspectDom { .. });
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
        (id == self.sequence && self.deadline.is_some()).then(|| {
            let status = if self.pending.is_some() {
                "queued"
            } else {
                "in_flight"
            };
            json!({"id": id, "status": status})
        })
    }
}

#[test]
fn dynamic_choices_are_limited_to_the_most_recent_live_snapshot() {
    let mut queue = CommandQueue::default();
    let choice = BrowserCommand::Click {
        target: "cut-42".into(),
        exact: true,
    };
    assert!(!queue.permits_target(&choice));
    let inspect = BrowserCommand::InspectDom {
        note: String::new(),
    };
    for (items, expected) in [(json!([{"id":"cut-42"}]), true), (json!([]), false)] {
        let id = queue
            .enqueue(inspect.clone(), Duration::from_secs(3))
            .unwrap();
        queue.pop_next().unwrap();
        let snapshot=serde_json::from_value(json!({"url":"https://www.vinted.de/items/new","title":"Vinted","captured_at":"now","open_options":items,"buttons":[{"id":"remove-account"}]})).unwrap();
        queue
            .record_result(CommandOutcome {
                id,
                ok: true,
                detail: String::new(),
                snapshot: Some(snapshot),
            })
            .unwrap();
        assert_eq!(queue.permits_target(&choice), expected);
        assert!(!queue.permits_target(&BrowserCommand::Click {
            target: "remove-account".into(),
            exact: true
        }));
    }
}

#[test]
fn one_shot_launches_are_exclusive_and_never_reuse_a_tab() {
    let mut q = CommandQueue::default();
    assert!(q.accepts_tab("original", ""));
    assert!(q.open_tab("run-1"));
    assert!(!q.open_tab("run-2"));
    assert!(!q.accepts_tab("original", ""));
    assert!(!q.accepts_tab("unknown", ""));
    let first = q.take_ticket().unwrap();
    assert!(q.take_ticket().is_none());
    assert!(!q.accepts_tab("original", &first));
    assert!(!q.accepts_tab("new", "wrong"));
    assert!(q.accepts_tab("new", &first));
    assert!(!q.accepts_tab("copy", &first));
    assert!(q.accepts_run("run-1"));
    assert!(!q.finish_tab("run-2"));
    assert!(q.finish_tab("run-1"));
    assert!(!q.accepts_tab("new", &first));
    assert!(!q.accepts_run("run-1"));
    assert!(!q.accepts_run(""));
    assert!(q.open_tab("run-2"));
    let second = q.take_ticket().unwrap();
    assert_ne!(first, second);
    assert!(!q.accepts_tab("new", &first));
    assert!(q.accepts_tab("second", &second));
    assert!(!q.accepts_run("run-1"));
}

#[test]
fn cancellation_only_discards_pending_inspections_never_writes() {
    let mut queue = CommandQueue::default();
    let ttl = Duration::from_secs(30);
    assert!(queue.open_tab("cancelled"));
    let stale = queue.take_ticket().unwrap();
    queue
        .enqueue(
            BrowserCommand::InspectDom {
                note: String::new(),
            },
            ttl,
        )
        .unwrap();
    assert!(queue.finish_tab("cancelled"));
    assert!(queue.open_tab("next"));
    let current = queue.take_ticket().unwrap();
    assert!(!queue.accepts_tab("late", &stale));
    assert!(queue.accepts_tab("current", &current));
    assert!(queue.pop_next().is_none());
    queue
        .enqueue(
            BrowserCommand::SetText {
                target: "title--input".into(),
                value: "Test".into(),
            },
            ttl,
        )
        .unwrap();
    queue.pop_next().unwrap();
    assert!(!queue.finish_tab("next"));
    assert!(!queue.open_tab("concurrent"));
}

#[test]
fn no_takeover_of_active_or_busy_sessions_or_after_bridge_restart() {
    let mut q = CommandQueue::default();
    assert!(!q.accepts_tab("stale", "old-ticket"));
    assert!(!q.open_tab(""));
    assert!(q.accepts_run("regular"));
    assert!(!q.open_tab("other"));
    assert!(!q.finish_tab("regular"));
    let mut q = CommandQueue::default();
    q.enqueue(
        BrowserCommand::InspectDom {
            note: String::new(),
        },
        Duration::from_secs(10),
    )
    .unwrap();
    assert!(!q.open_tab("new"));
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
