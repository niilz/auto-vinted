//! All CLI commands use this transport. The smaller traits also work with offline fakes.
use super::*;

pub struct LiveWorkflowBridge<'a> {
    client: &'a BridgeClient,
    timeout: Duration,
    paused: bool,
}

impl<'a> LiveWorkflowBridge<'a> {
    pub fn new(client: &'a BridgeClient, timeout: Duration) -> Self {
        Self {
            client,
            timeout,
            paused: false,
        }
    }

    fn exec_checked(&mut self, cmd: &BrowserCommand) -> Result<DomSnapshot, Error> {
        // Missing acknowledgements are not field rejections. Even callers that
        // ignore optional guide failures must never send another mutation.
        if self.paused {
            return Err(WorkflowError::Interrupted.into());
        }
        self.paused = true;
        let outcome = self
            .client
            .exec(cmd, self.timeout)
            .map_err(|_| WorkflowError::Interrupted)?;
        let dom = outcome.snapshot.ok_or(WorkflowError::Interrupted)?;
        dom.ensure_no_vinted_error()
            .map_err(|_| WorkflowError::Interrupted)?;
        self.paused = false;
        if !outcome.ok {
            return Err("Formularaktion nicht bestätigt".into());
        }
        Ok(dom)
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
        if self.paused {
            return Err(WorkflowError::Interrupted.into());
        }
        self.paused = true;
        let outcome = self
            .client
            .attach_photo_file(path, self.timeout)
            .map_err(|_| WorkflowError::Interrupted)?;
        let dom = outcome.snapshot.ok_or(WorkflowError::Interrupted)?;
        dom.ensure_no_vinted_error()
            .map_err(|_| WorkflowError::Interrupted)?;
        self.paused = false;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        Ok(dom)
    }
}

pub struct BridgeAdapter<'a, B: WorkflowBridge + ?Sized>(pub &'a mut B);

impl<B: WorkflowBridge + ?Sized> CategoryBridge for BridgeAdapter<'_, B> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.0.inspect(note)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.0.click_id(target)
    }
}

impl<B: WorkflowBridge + ?Sized> MaterialBridge for BridgeAdapter<'_, B> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.0.inspect(note)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.0.click_id(target)
    }
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.0.press_key(key)
    }
}

impl<B: WorkflowBridge + ?Sized> AttributeBridge for BridgeAdapter<'_, B> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.0.inspect(note)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.0.click_id(target)
    }
    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.0.set_text(target, value)
    }
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.0.press_key(key)
    }
}
