use std::time::Duration;

use rand::{Rng, SeedableRng, rngs::SmallRng};
use uuid::Uuid;

use crate::session_manager::{SessionError, SessionManager};

#[derive(Debug, Clone)]
struct Mock {
    rng: SmallRng,
}
impl Mock {
    pub(crate) fn new() -> Self {
        Self {
            rng: SmallRng::from_rng(&mut rand::rng()),
        }
    }
    pub(crate) async fn simulate_work(&mut self) {
        let secs = self.rng.random_range(0..=(9 * 60));
        tokio::time::sleep(Duration::from_secs(secs)).await;
    }
}

/// Work-related errors
#[derive(Debug, thiserror::Error)]
pub enum WorkError {
    #[error(transparent)]
    SessionError(#[from] SessionError),
}

#[derive(Debug, Clone)]
pub struct Worker {
    mock: Mock,
    sessions: SessionManager,
}

impl Default for Worker {
    fn default() -> Self {
        Self::new()
    }
}

impl Worker {
    #[must_use]
    pub fn new() -> Self {
        Self {
            mock: Mock::new(),
            sessions: SessionManager::new(),
        }
    }

    pub(crate) async fn new_session(&self) -> Uuid {
        self.sessions.create_session().await
    }

    pub(crate) async fn work(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        // We don't need to check for current stage here since the type system enforces it to be as we defined it
        let _session = self
            .sessions
            .get(session_id)
            .await
            .ok_or(SessionError::SessionNotFound)?;
        self.mock.simulate_work().await;
        self.sessions.advance(session_id).await?;
        Ok(())
    }
}
