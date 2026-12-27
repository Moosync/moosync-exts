use std::sync::Mutex;

pub const DOWNLOAD_ALREADY_ATTEMPTED_ERR: &str =
    "Spotify Soloist binary download already attempted in this session";

pub struct ProvisionState(Mutex<Option<Result<(), String>>>);

impl ProvisionState {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub fn has_failure(&self) -> bool {
        matches!(*self.0.lock().unwrap(), Some(Err(_)))
    }

    pub fn cached_error(&self) -> Option<String> {
        match &*self.0.lock().unwrap() {
            Some(Err(err)) => Some(err.clone()),
            _ => None,
        }
    }

    pub fn record_error(&self, err: impl Into<String>) {
        *self.0.lock().unwrap() = Some(Err(err.into()));
    }

    pub fn can_retry(&self) -> Result<bool, String> {
        let state = self.0.lock().unwrap();
        if let Some(Err(ref err)) = *state {
            return Err(err.clone());
        }
        Ok(state.is_none())
    }

    pub fn run_once<F>(&self, op: F) -> Result<(), String>
    where
        F: FnOnce() -> Result<(), String>,
    {
        let mut state = self.0.lock().unwrap();
        if let Some(Err(ref err)) = *state {
            return Err(err.clone());
        }
        if state.is_some() {
            return Err(DOWNLOAD_ALREADY_ATTEMPTED_ERR.to_string());
        }
        *state = Some(Ok(()));
        drop(state);

        match op() {
            Ok(()) => Ok(()),
            Err(err) => {
                self.record_error(err.clone());
                Err(err)
            }
        }
    }
}
