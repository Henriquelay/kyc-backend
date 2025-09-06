use std::time::Duration;

use rand::{Rng, SeedableRng, rngs::SmallRng};
use uuid::Uuid;

use crate::session_manager::{SessionError, SessionManager, StageKind};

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
#[derive(Debug, thiserror::Error, Clone, Copy)]
pub(crate) enum WorkError {
    /// Error related to session management
    #[error(transparent)]
    SessionError(#[from] SessionError),
    /// Error related to the previous stage being still running
    #[error("Previous stage is still running")]
    PreviousStageRunning,
    /// Error related to no work being available for processing
    #[error("No work to process")]
    NoWorkToProcess,
}

/// Mock worker for simulating session processing
#[derive(Debug, Clone)]
pub(crate) struct Worker {
    mock: Mock,
    sessions: SessionManager,
}

impl Default for Worker {
    fn default() -> Self {
        Self::new()
    }
}

impl Worker {
    /// Creates a new worker instance
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            mock: Mock::new(),
            sessions: SessionManager::new(),
        }
    }

    pub(crate) async fn new_session(&self) -> Uuid {
        self.sessions.create_session().await
    }

    /// Simulates a workload for the current stage on the session
    pub(crate) async fn work(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        // We don't need to check for current stage here since the type system enforces it to be as we defined it
        let session = self
            .sessions
            .get(session_id)
            .await
            .ok_or(SessionError::SessionNotFound)?;
        match session.kind() {
            StageKind::Waiting => Err(WorkError::PreviousStageRunning),
            StageKind::Finished => Err(WorkError::NoWorkToProcess),
            StageKind::Processing => {
                self.mock.simulate_work().await;
                self.sessions.advance(session_id).await?;
                Ok(())
            }
        }
    }

    /// Simulates a workload for the liveness check
    pub(crate) async fn work_liveness(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        // The extra scope ensures we drop the lock before simulating work
        {
            if let Err(err) = self.sessions.advance_liveliness(session_id).await {
                return Err(err)?;
            }
        }
        self.mock.simulate_work().await;
        Ok(self.sessions.advance_liveliness(session_id).await?)
    }

    /// Simulates a workload for the scan check
    pub(crate) async fn work_scan(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        // The extra scope ensures we drop the lock before simulating work
        {
            if let Err(err) = self.sessions.advance_scan(session_id).await {
                return Err(err)?;
            }
        }
        self.mock.simulate_work().await;
        Ok(self.sessions.advance_scan(session_id).await?)
    }
}
