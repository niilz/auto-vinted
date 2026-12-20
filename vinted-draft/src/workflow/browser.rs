//! Live `WorkflowBridge` implementation backed by `BridgeClient`.
use super::*;
use crate::bridge::{BridgeExecError, CommandOutcome};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BridgeState {
    /// Ready to accept and dispatch the next browser command.
    Ready,
    /// A dispatched command lost transport/acknowledgement or hit a Vinted error
    /// banner; no further mutations may be sent in this process.
    Interrupted,
}

pub struct LiveWorkflowBridge<'a> {
    client: &'a BridgeClient,
    timeout: Duration,
    state: BridgeState,
}

impl<'a> LiveWorkflowBridge<'a> {
    pub fn new(client: &'a BridgeClient, timeout: Duration) -> Self {
        Self {
            client,
            timeout,
            state: BridgeState::Ready,
        }
    }

    fn run_checked(
        &mut self,
        call: impl FnOnce(&BridgeClient, Duration) -> Result<CommandOutcome, Error>,
        unconfirmed_err: impl FnOnce(String) -> Error,
    ) -> Result<DomSnapshot, Error> {
        if self.state != BridgeState::Ready {
            return Err(WorkflowError::Interrupted.into());
        }
        // Fail closed by default; only return to Ready if the command was
        // rejected before enqueueing (browser untouched) or completed cleanly.
        self.state = BridgeState::Interrupted;
        let outcome = match call(self.client, self.timeout) {
            Ok(outcome) => outcome,
            Err(err)
                if matches!(
                    err.downcast_ref::<BridgeExecError>(),
                    Some(BridgeExecError::RejectedBeforeEnqueue(_))
                ) =>
            {
                self.state = BridgeState::Ready;
                return Err(err);
            }
            Err(_) => return Err(WorkflowError::Interrupted.into()),
        };
        let Some(dom) = outcome.snapshot else {
            return Err(WorkflowError::Interrupted.into());
        };
        dom.ensure_no_vinted_error()
            .map_err(|_| WorkflowError::Interrupted)?;
        self.state = BridgeState::Ready;
        if !outcome.ok {
            return Err(unconfirmed_err(outcome.detail));
        }
        Ok(dom)
    }

    fn exec_checked(&mut self, cmd: &BrowserCommand) -> Result<DomSnapshot, Error> {
        self.run_checked(
            |client, timeout| client.exec(cmd, timeout),
            |_| "Formularaktion nicht bestätigt".into(),
        )
    }
}

impl WorkflowBridge for LiveWorkflowBridge<'_> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::InspectDom {
            note: note.to_owned(),
        })
    }

    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::Click {
            target: target.to_owned(),
            exact: true,
        })
    }

    fn try_click_text(&mut self, target: &str) -> Option<DomSnapshot> {
        self.exec_checked(&BrowserCommand::Click {
            target: target.to_owned(),
            exact: false,
        })
        .ok()
    }

    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::SetText {
            target: target.to_owned(),
            value: value.to_owned(),
        })
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::PressKey {
            key: key.to_owned(),
        })
    }

    fn attach_photo(&mut self, path: &Path) -> Result<DomSnapshot, Error> {
        self.run_checked(
            |client, timeout| client.attach_photo_file(path, timeout),
            |detail| detail.into(),
        )
    }
}
