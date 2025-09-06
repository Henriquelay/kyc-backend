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
    #[tracing::instrument(skip(self))]
    pub(crate) async fn simulate_work(&mut self) {
        let secs = self.rng.random_range(0..=(9 * 60));
        tracing::debug!(duration_secs = secs, "Starting simulated work");
        tokio::time::sleep(Duration::from_secs(secs)).await;
        tracing::debug!(duration_secs = secs, "Simulated work completed");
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

    /// Gets a reference to the session manager
    #[must_use]
    pub(crate) fn session_manager(&self) -> &SessionManager {
        &self.sessions
    }

    #[tracing::instrument(skip(self))]
    pub(crate) async fn new_session(&self) -> Uuid {
        let session_id = self.sessions.create_session().await;
        tracing::info!(session_id = %session_id, "New session created in worker");
        session_id
    }

    /// Simulates a workload for the current stage on the session
    #[tracing::instrument(skip(self), fields(session_id = %session_id), err)]
    pub(crate) async fn work(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        // We don't need to check for current stage here since the type system enforces it to be as we defined it
        let session = self
            .sessions
            .get(session_id)
            .await
            .ok_or(SessionError::SessionNotFound)?;

        let stage_kind = session.kind();
        tracing::debug!(session_id = %session_id, stage_kind = ?stage_kind, "Processing work for session");

        match stage_kind {
            StageKind::Waiting => {
                tracing::info!(session_id = %session_id, "Starting work simulation");
                self.mock.simulate_work().await;

                tracing::debug!(session_id = %session_id, "Work simulation completed, advancing session");
                self.sessions.advance(session_id).await?;

                tracing::info!(session_id = %session_id, "Work completed and session advanced");
                Ok(())
            }
            StageKind::Finished => {
                tracing::warn!(session_id = %session_id, "Cannot process work: session is already finished");
                Err(WorkError::NoWorkToProcess)
            }
            StageKind::Processing => {
                tracing::warn!(session_id = %session_id, "Cannot process work: session is in waiting state");
                Err(WorkError::PreviousStageRunning)
            }
        }
    }

    /// Simulates a workload for the liveness check
    #[tracing::instrument(skip(self), fields(session_id = %session_id), err)]
    pub(crate) async fn work_liveness(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        tracing::debug!(session_id = %session_id, "Starting liveness check work");

        // The extra scope ensures we drop the lock before simulating work
        {
            if let Err(err) = self.sessions.advance_liveliness(session_id).await {
                tracing::warn!(session_id = %session_id, error = %err, "Failed to advance liveness stage");
                return Err(err)?;
            }
        }

        tracing::debug!(session_id = %session_id, "Simulating liveness check work");
        self.mock.simulate_work().await;

        tracing::debug!(session_id = %session_id, "Completing liveness check");
        self.sessions.advance_liveliness(session_id).await?;

        tracing::info!(session_id = %session_id, "Liveness check work completed");
        Ok(())
    }

    /// Simulates a workload for the scan check
    #[tracing::instrument(skip(self), fields(session_id = %session_id), err)]
    pub(crate) async fn work_scan(&mut self, session_id: &Uuid) -> Result<(), WorkError> {
        tracing::debug!(session_id = %session_id, "Starting scan check work");

        // The extra scope ensures we drop the lock before simulating work
        {
            if let Err(err) = self.sessions.advance_scan(session_id).await {
                tracing::warn!(session_id = %session_id, error = %err, "Failed to advance scan stage");
                return Err(err)?;
            }
        }

        tracing::debug!(session_id = %session_id, "Simulating scan check work");
        self.mock.simulate_work().await;

        tracing::debug!(session_id = %session_id, "Completing scan check");
        self.sessions.advance_scan(session_id).await?;

        tracing::info!(session_id = %session_id, "Scan check work completed");
        Ok(())
    }
}
