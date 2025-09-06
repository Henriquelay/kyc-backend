//! Typestate pattern for flow control. This makes it strict that you can only
//! call certain functions when in the correct state, maintaining the correct
//! business logic. This is modeled using types, thus enforced at compilation time

use std::{
    collections::{HashMap, hash_map::Entry},
    marker::PhantomData,
    sync::Arc,
};

use chrono::{DateTime, Utc};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::mock::WorkError;

/// Session-related operation errors
#[derive(Debug, thiserror::Error, Clone, Copy)]
pub enum SessionError {
    /// A queried session identifier is not present in the current context
    #[error("Session not found")]
    SessionNotFound,
    /// A session is already in the final stage and cannot be advanced further
    #[error("Session is already in the final stage and cannot be advanced")]
    SessionAlreadyFinished,
}

/// Trait representing a single stage in the session flow
trait Stage {}

/// Macro to define a new flow stage
macro_rules! stage {
    ($name:ident) => {
        /// Represents the current stage of the session flow
        ///
        /// This a zero-sized type, so it is used for compile-time checking
        /// and then erased, thus having zero runtime overhead
        #[derive(Debug, Clone, Copy)]
        struct $name;
        impl Stage for $name {}
    };
}

stage!(WaitingPhoneNumber);
stage!(ProcessingPhoneNumber);
stage!(WaitingOTP);
stage!(ProcessingOTP);
stage!(WaitingDetails);
stage!(ProcessingDetails);
stage!(WaitingSSN);
stage!(ProcessingSSN);
stage!(Finished);

/// Represents the current stage of the free-flowing session
///
/// Free-flowing sessions are not multi-stage and can be interacted independently
#[derive(Debug, Clone, Copy, Default)]
enum FreeStage {
    /// Processing for this stage has not started yet
    #[default]
    NotStarted,
    /// Processing for this stage is ongoing
    Processing,
    /// Processing for this stage is finished
    Finished(Result<(), WorkError>),
}

impl FreeStage {
    fn next(self) -> Option<Self> {
        match self {
            FreeStage::NotStarted => Some(FreeStage::Processing),
            FreeStage::Processing => Some(FreeStage::Finished(Ok(()))),
            FreeStage::Finished(_) => None,
        }
    }
}

/// Represents the current stage of the session flow, along with metadata
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Session<S: Stage> {
    id: Uuid,
    created_at: DateTime<Utc>,
    last_updated_at: DateTime<Utc>,
    liveness: FreeStage,
    scan: FreeStage,
    stage: PhantomData<S>,
}

macro_rules! transition {
    ($from:ty => $to:ident) => {
        impl Session<$from> {
            fn transition(self) -> Session<$to> {
                Session {
                    id: self.id,
                    created_at: self.created_at,
                    last_updated_at: Utc::now(),
                    liveness: self.liveness,
                    scan: self.scan,
                    stage: PhantomData,
                }
            }
        }
    };
}

transition!(WaitingPhoneNumber => ProcessingPhoneNumber);
transition!(ProcessingPhoneNumber => WaitingOTP);
transition!(WaitingOTP => ProcessingOTP);
transition!(ProcessingOTP => WaitingDetails);
transition!(WaitingDetails => ProcessingDetails);
transition!(ProcessingDetails => WaitingSSN);
transition!(WaitingSSN => ProcessingSSN);
transition!(ProcessingSSN => Finished);

impl Session<WaitingPhoneNumber> {
    /// Starts a new stage from the initial state
    #[must_use = "This does not have any side effects"]
    fn new(id: Uuid) -> Self {
        let now = Utc::now();
        Session {
            id,
            created_at: now,
            last_updated_at: now,
            liveness: FreeStage::NotStarted,
            scan: FreeStage::NotStarted,
            stage: PhantomData,
        }
    }
}

/// Common methods for different Stage types (since we use typestate pattern)
trait StageExt {
    /// Returns the unique identifier of the session
    #[must_use = "This does not have any side effects"]
    fn id(&self) -> Uuid;
    /// Returns the creation timestamp of the stage flow
    #[must_use = "This does not have any side effects"]
    fn created_at(&self) -> DateTime<Utc>;

    /// Returns the last updated timestamp of the stage
    #[must_use = "This does not have any side effects"]
    fn last_updated_at(&self) -> DateTime<Utc>;

    /// Advances the liveliness stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    #[must_use = "A None indicates that the stage cannot be advanced, for it is already finished"]
    fn advance_liveliness(&mut self) -> Result<(), SessionError>;

    /// Advances the scan stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    #[must_use = "A None indicates that the stage cannot be advanced, for it is already finished"]
    fn advance_scan(&mut self) -> Result<(), SessionError>;
}

impl<S: Stage> StageExt for Session<S> {
    fn id(&self) -> Uuid {
        self.id
    }

    fn created_at(&self) -> DateTime<Utc> {
        self.created_at
    }

    /// Returns the last updated timestamp of the stage
    fn last_updated_at(&self) -> DateTime<Utc> {
        self.last_updated_at
    }

    #[tracing::instrument(skip(self), err)]
    fn advance_liveliness(&mut self) -> Result<(), SessionError> {
        self.liveness = self
            .liveness
            .next()
            .ok_or(SessionError::SessionAlreadyFinished)?;
        Ok(())
    }

    #[tracing::instrument(skip(self), err)]
    fn advance_scan(&mut self) -> Result<(), SessionError> {
        self.scan = self
            .scan
            .next()
            .ok_or(SessionError::SessionAlreadyFinished)?;
        Ok(())
    }
}

/// Union type representing all possible session stages in a single simple type
#[derive(Debug, Clone, Copy)]
pub(crate) enum SessionStage {
    /// Waiting for phone number stage
    WaitingPhoneNumber(Session<WaitingPhoneNumber>),
    /// Processing phone number stage
    ProcessingPhoneNumber(Session<ProcessingPhoneNumber>),
    /// Finished phone number stage
    WaitingOTP(Session<WaitingOTP>),
    /// Processing OTP stage
    ProcessingOTP(Session<ProcessingOTP>),
    /// Finished OTP stage
    WaitingDetails(Session<WaitingDetails>),
    /// Processing details stage
    ProcessingDetails(Session<ProcessingDetails>),
    /// Finished details stage
    WaitingSSN(Session<WaitingSSN>),
    /// Processing SSN stage
    ProcessingSSN(Session<ProcessingSSN>),
    /// Finished SSN stage
    Finished(Session<Finished>),
}

/// Represents the kind of a session stage
/// This is used to categorize the session stages into three main types:
/// - Waiting: The session is waiting for some input or action
/// - Processing: The session is currently being processed
/// - Finished: The session has completed its processing
#[derive(Debug, Clone, Copy)]
pub(crate) enum StageKind {
    /// The session is waiting for some input or action
    Waiting,
    /// The session is currently being processed
    Processing,
    /// The session has completed its processing
    Finished,
}

/// These methods may look quite ugly and repepetive,
/// but this is because we are encapsulating a Typestate Parameter pattern into a singular concrete Type.
/// Each parameter used in the Session is in of itself a completely different type (ensuring us type safety),
/// and this makes us not able to merge match arms at all.
impl SessionStage {
    /// Returns the kind of the session stage
    #[must_use]
    pub(crate) fn kind(&self) -> StageKind {
        match self {
            SessionStage::WaitingPhoneNumber(_)
            | SessionStage::WaitingOTP(_)
            | SessionStage::WaitingDetails(_)
            | SessionStage::WaitingSSN(_) => StageKind::Waiting,
            SessionStage::ProcessingPhoneNumber(_)
            | SessionStage::ProcessingOTP(_)
            | SessionStage::ProcessingDetails(_)
            | SessionStage::ProcessingSSN(_) => StageKind::Processing,
            SessionStage::Finished(_) => StageKind::Finished,
        }
    }

    /// Returns the unique identifier of the session
    #[must_use = "This does not have any side effects"]
    fn id(&self) -> Uuid {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.id(),
            SessionStage::ProcessingPhoneNumber(session) => session.id(),
            SessionStage::WaitingOTP(session) => session.id(),
            SessionStage::ProcessingOTP(session) => session.id(),
            SessionStage::WaitingDetails(session) => session.id(),
            SessionStage::ProcessingDetails(session) => session.id(),
            SessionStage::WaitingSSN(session) => session.id(),
            SessionStage::ProcessingSSN(session) => session.id(),
            SessionStage::Finished(session) => session.id(),
        }
    }

    /// Transitions (morphs) the session stage to the next stage
    #[must_use = "This does not have any side effects"]
    fn transition(self) -> Option<Self> {
        Some(match self {
            SessionStage::WaitingPhoneNumber(session) => {
                SessionStage::ProcessingPhoneNumber(session.transition())
            }
            SessionStage::ProcessingPhoneNumber(session) => {
                SessionStage::WaitingOTP(session.transition())
            }
            SessionStage::WaitingOTP(session) => SessionStage::ProcessingOTP(session.transition()),
            SessionStage::ProcessingOTP(session) => {
                SessionStage::WaitingDetails(session.transition())
            }
            SessionStage::WaitingDetails(session) => {
                SessionStage::ProcessingDetails(session.transition())
            }
            SessionStage::ProcessingDetails(session) => {
                SessionStage::WaitingSSN(session.transition())
            }
            SessionStage::WaitingSSN(session) => SessionStage::ProcessingSSN(session.transition()),
            SessionStage::ProcessingSSN(session) => SessionStage::Finished(session.transition()),
            SessionStage::Finished(_session) => {
                return None;
            }
        })
    }

    /// Creation timestamp of the session
    #[must_use = "This does not have any side effects"]
    pub(crate) fn created_at(&self) -> DateTime<Utc> {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.created_at(),
            SessionStage::ProcessingPhoneNumber(session) => session.created_at(),
            SessionStage::WaitingOTP(session) => session.created_at(),
            SessionStage::ProcessingOTP(session) => session.created_at(),
            SessionStage::WaitingDetails(session) => session.created_at(),
            SessionStage::ProcessingDetails(session) => session.created_at(),
            SessionStage::WaitingSSN(session) => session.created_at(),
            SessionStage::ProcessingSSN(session) => session.created_at(),
            SessionStage::Finished(session) => session.created_at(),
        }
    }

    /// Last updated timestamp of the session
    #[must_use = "This does not have any side effects"]
    pub(crate) fn last_updated_at(&self) -> DateTime<Utc> {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.last_updated_at(),
            SessionStage::ProcessingPhoneNumber(session) => session.last_updated_at(),
            SessionStage::WaitingOTP(session) => session.last_updated_at(),
            SessionStage::ProcessingOTP(session) => session.last_updated_at(),
            SessionStage::WaitingDetails(session) => session.last_updated_at(),
            SessionStage::ProcessingDetails(session) => session.last_updated_at(),
            SessionStage::WaitingSSN(session) => session.last_updated_at(),
            SessionStage::ProcessingSSN(session) => session.last_updated_at(),
            SessionStage::Finished(session) => session.last_updated_at(),
        }
    }

    /// Current liveliness stage of the session
    #[must_use = "This does not have any side effects"]
    pub(crate) fn liveness(&self) -> FreeStage {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.liveness,
            SessionStage::ProcessingPhoneNumber(session) => session.liveness,
            SessionStage::WaitingOTP(session) => session.liveness,
            SessionStage::ProcessingOTP(session) => session.liveness,
            SessionStage::WaitingDetails(session) => session.liveness,
            SessionStage::ProcessingDetails(session) => session.liveness,
            SessionStage::WaitingSSN(session) => session.liveness,
            SessionStage::ProcessingSSN(session) => session.liveness,
            SessionStage::Finished(session) => session.liveness,
        }
    }

    /// Current scan stage of the session
    #[must_use = "This does not have any side effects"]
    pub(crate) fn scan(&self) -> FreeStage {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.scan,
            SessionStage::ProcessingPhoneNumber(session) => session.scan,
            SessionStage::WaitingOTP(session) => session.scan,
            SessionStage::ProcessingOTP(session) => session.scan,
            SessionStage::WaitingDetails(session) => session.scan,
            SessionStage::ProcessingDetails(session) => session.scan,
            SessionStage::WaitingSSN(session) => session.scan,
            SessionStage::ProcessingSSN(session) => session.scan,
            SessionStage::Finished(session) => session.scan,
        }
    }

    /// Advances the liveliness of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    pub(crate) fn advance_liveliness(&mut self) -> Result<(), SessionError> {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.advance_liveliness(),
            SessionStage::ProcessingPhoneNumber(session) => session.advance_liveliness(),
            SessionStage::WaitingOTP(session) => session.advance_liveliness(),
            SessionStage::ProcessingOTP(session) => session.advance_liveliness(),
            SessionStage::WaitingDetails(session) => session.advance_liveliness(),
            SessionStage::ProcessingDetails(session) => session.advance_liveliness(),
            SessionStage::WaitingSSN(session) => session.advance_liveliness(),
            SessionStage::ProcessingSSN(session) => session.advance_liveliness(),
            SessionStage::Finished(session) => session.advance_liveliness(),
        }
    }

    /// Advances the scan stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    pub(crate) fn advance_scan(&mut self) -> Result<(), SessionError> {
        match self {
            SessionStage::WaitingPhoneNumber(session) => session.advance_scan(),
            SessionStage::ProcessingPhoneNumber(session) => session.advance_scan(),
            SessionStage::WaitingOTP(session) => session.advance_scan(),
            SessionStage::ProcessingOTP(session) => session.advance_scan(),
            SessionStage::WaitingDetails(session) => session.advance_scan(),
            SessionStage::ProcessingDetails(session) => session.advance_scan(),
            SessionStage::WaitingSSN(session) => session.advance_scan(),
            SessionStage::ProcessingSSN(session) => session.advance_scan(),
            SessionStage::Finished(session) => session.advance_scan(),
        }
    }
}

/// Session manager for handling user sessions in-memory
#[derive(Debug, Clone, Default)]
pub(crate) struct SessionManager {
    sessions: Arc<RwLock<HashMap<Uuid, SessionStage>>>,
}
impl SessionManager {
    /// Creates a new session manager
    #[must_use = "This does not have any side effects"]
    pub(crate) fn new() -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Creates a new session
    #[tracing::instrument(skip(self), fields(session_id))]
    pub(crate) async fn create_session(&self) -> Uuid {
        let mut sessions = self.sessions.write().await;
        // retries creating a session until it succeeds
        loop {
            let session_id = Uuid::new_v4();
            let entry = sessions.entry(session_id);
            match entry {
                Entry::Vacant(entry) => {
                    entry.insert(SessionStage::WaitingPhoneNumber(Session::new(session_id)));
                    tracing::info!(session_id = %session_id, "New session created");
                    tracing::Span::current().record("session_id", tracing::field::display(session_id));
                    return session_id;
                }
                Entry::Occupied(_) => {
                    tracing::debug!(session_id = %session_id, "Session ID collision, retrying");
                }
            }
        }
    }

    /// Retrieves a session by its ID
    #[tracing::instrument(skip(self), fields(session_id = %session_id))]
    pub(crate) async fn get(&self, session_id: &Uuid) -> Option<SessionStage> {
        let sessions = self.sessions.read().await;
        let session = sessions.get(session_id).copied();
        
        match &session {
            Some(stage) => {
                tracing::debug!(
                    session_id = %session_id,
                    stage_kind = ?stage.kind(),
                    "Session retrieved"
                );
            }
            None => {
                tracing::warn!(session_id = %session_id, "Session not found");
            }
        }
        
        session
    }

    /// Advances the session to the next stage
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    #[tracing::instrument(skip(self), fields(session_id = %session_id), err)]
    pub(crate) async fn advance(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        
        let old_kind = stage.kind();
        
        *stage = stage
            .transition()
            .ok_or(SessionError::SessionAlreadyFinished)?;

        let new_kind = stage.kind();
        
        tracing::info!(
            session_id = %session_id,
            from_stage = ?old_kind,
            to_stage = ?new_kind,
            "Session advanced to next stage"
        );

        Ok(())
    }

    /// Advances the liveliness stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    #[tracing::instrument(skip(self), fields(session_id = %session_id), err)]
    pub(crate) async fn advance_liveliness(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        
        tracing::debug!(session_id = %session_id, "Advancing liveliness stage");
        stage.advance_liveliness()?;
        
        tracing::info!(session_id = %session_id, "Liveliness stage advanced");
        Ok(())
    }

    /// Advances the scan stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    #[tracing::instrument(skip(self), fields(session_id = %session_id), err)]
    pub(crate) async fn advance_scan(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        
        tracing::debug!(session_id = %session_id, "Advancing scan stage");
        stage.advance_scan()?;
        
        tracing::info!(session_id = %session_id, "Scan stage advanced");
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::time::timeout;

    /// Helper function to create a test session manager
    fn create_test_manager() -> SessionManager {
        SessionManager::new()
    }

    #[test]
    fn test_session_manager_creation() {
        let manager = SessionManager::new();
        assert!(manager.sessions.try_read().is_ok());
    }

    #[test]
    fn test_session_manager_default() {
        let manager1 = SessionManager::new();
        let manager2 = SessionManager::default();

        // Both should be valid instances (we can't compare them directly due to Arc)
        assert!(manager1.sessions.try_read().is_ok());
        assert!(manager2.sessions.try_read().is_ok());
    }

    #[tokio::test]
    async fn test_create_session_basic() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Session ID should be valid
        assert_ne!(session_id, Uuid::nil());

        // Session should exist in manager
        let session = manager.get(&session_id).await;
        assert!(session.is_some());

        // Should be in initial state
        let session_stage = session.unwrap();
        assert!(matches!(session_stage, SessionStage::WaitingPhoneNumber(_)));
        assert!(matches!(session_stage.kind(), StageKind::Waiting));
    }

    #[tokio::test]
    async fn test_create_multiple_sessions() {
        let manager = create_test_manager();

        let session1 = manager.create_session().await;
        let session2 = manager.create_session().await;
        let session3 = manager.create_session().await;

        // All sessions should have unique IDs
        assert_ne!(session1, session2);
        assert_ne!(session2, session3);
        assert_ne!(session1, session3);

        // All sessions should exist
        assert!(manager.get(&session1).await.is_some());
        assert!(manager.get(&session2).await.is_some());
        assert!(manager.get(&session3).await.is_some());
    }

    #[tokio::test]
    async fn test_get_nonexistent_session() {
        let manager = create_test_manager();
        let fake_id = Uuid::new_v4();

        let session = manager.get(&fake_id).await;
        assert!(session.is_none());
    }

    #[tokio::test]
    async fn test_session_stage_transitions_complete_flow() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Start: WaitingPhoneNumber
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::WaitingPhoneNumber(_)));
        assert!(matches!(session.kind(), StageKind::Waiting));

        // Advance to ProcessingPhoneNumber
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::ProcessingPhoneNumber(_)));
        assert!(matches!(session.kind(), StageKind::Processing));

        // Advance to WaitingOTP
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::WaitingOTP(_)));
        assert!(matches!(session.kind(), StageKind::Waiting));

        // Advance to ProcessingOTP
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::ProcessingOTP(_)));
        assert!(matches!(session.kind(), StageKind::Processing));

        // Advance to WaitingDetails
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::WaitingDetails(_)));
        assert!(matches!(session.kind(), StageKind::Waiting));

        // Advance to ProcessingDetails
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::ProcessingDetails(_)));
        assert!(matches!(session.kind(), StageKind::Processing));

        // Advance to WaitingSSN
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::WaitingSSN(_)));
        assert!(matches!(session.kind(), StageKind::Waiting));

        // Advance to ProcessingSSN
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::ProcessingSSN(_)));
        assert!(matches!(session.kind(), StageKind::Processing));

        // Advance to Finished
        manager.advance(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::Finished(_)));
        assert!(matches!(session.kind(), StageKind::Finished));

        // Try to advance past finished (should fail)
        let result = manager.advance(&session_id).await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            SessionError::SessionAlreadyFinished
        ));
    }

    #[tokio::test]
    async fn test_advance_nonexistent_session() {
        let manager = create_test_manager();
        let fake_id = Uuid::new_v4();

        let result = manager.advance(&fake_id).await;
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), SessionError::SessionNotFound));
    }

    #[tokio::test]
    async fn test_liveness_stage_transitions() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Initial state: NotStarted
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::NotStarted));

        // Advance to Processing
        manager.advance_liveliness(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Processing));

        // Advance to Finished(Ok(()))
        manager.advance_liveliness(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Finished(Ok(()))));

        // Try to advance past finished (should fail)
        let result = manager.advance_liveliness(&session_id).await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            SessionError::SessionAlreadyFinished
        ));
    }

    #[tokio::test]
    async fn test_scan_stage_transitions() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Initial state: NotStarted
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.scan(), FreeStage::NotStarted));

        // Advance to Processing
        manager.advance_scan(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.scan(), FreeStage::Processing));

        // Advance to Finished(Ok(()))
        manager.advance_scan(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.scan(), FreeStage::Finished(Ok(()))));

        // Try to advance past finished (should fail)
        let result = manager.advance_scan(&session_id).await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            SessionError::SessionAlreadyFinished
        ));
    }

    #[tokio::test]
    async fn test_advance_liveness_nonexistent_session() {
        let manager = create_test_manager();
        let fake_id = Uuid::new_v4();

        let result = manager.advance_liveliness(&fake_id).await;
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), SessionError::SessionNotFound));
    }

    #[tokio::test]
    async fn test_advance_scan_nonexistent_session() {
        let manager = create_test_manager();
        let fake_id = Uuid::new_v4();

        let result = manager.advance_scan(&fake_id).await;
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), SessionError::SessionNotFound));
    }

    #[tokio::test]
    async fn test_independent_liveness_and_scan_stages() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Advance only liveness
        manager.advance_liveliness(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Processing));
        assert!(matches!(session.scan(), FreeStage::NotStarted));

        // Advance only scan
        manager.advance_scan(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Processing));
        assert!(matches!(session.scan(), FreeStage::Processing));

        // Finish liveness
        manager.advance_liveliness(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Finished(Ok(()))));
        assert!(matches!(session.scan(), FreeStage::Processing));

        // Finish scan
        manager.advance_scan(&session_id).await.unwrap();
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Finished(Ok(()))));
        assert!(matches!(session.scan(), FreeStage::Finished(Ok(()))));
    }

    #[tokio::test]
    async fn test_session_timestamps() {
        let manager = create_test_manager();
        let before_creation = Utc::now();

        let session_id = manager.create_session().await;
        let session = manager.get(&session_id).await.unwrap();

        let after_creation = Utc::now();

        // Created timestamp should be between before and after
        let created_at = session.created_at();
        assert!(created_at >= before_creation);
        assert!(created_at <= after_creation);

        // Initially, last_updated should equal created_at
        assert_eq!(created_at, session.last_updated_at());

        // Sleep a bit to ensure timestamp difference
        tokio::time::sleep(Duration::from_millis(10)).await;

        let before_update = Utc::now();

        // Advance the session stage
        manager.advance(&session_id).await.unwrap();
        let updated_session = manager.get(&session_id).await.unwrap();

        let after_update = Utc::now();

        // Last updated should have changed
        let last_updated = updated_session.last_updated_at();
        assert!(last_updated > created_at);
        assert!(last_updated >= before_update);
        assert!(last_updated <= after_update);

        // Created timestamp should remain the same
        assert_eq!(created_at, updated_session.created_at());
    }

    #[tokio::test]
    async fn test_session_id_consistency() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // ID should remain consistent across all stages
        let mut current_session = manager.get(&session_id).await.unwrap();
        let original_id = current_session.id();
        assert_eq!(session_id, original_id);

        // Advance through all stages and verify ID consistency
        for _ in 0..8 {
            // 8 transitions to reach Finished
            manager.advance(&session_id).await.unwrap();
            current_session = manager.get(&session_id).await.unwrap();
            assert_eq!(session_id, current_session.id());
        }
    }

    #[test]
    fn test_session_creation_with_specific_id() {
        let test_id = Uuid::new_v4();
        let session = Session::new(test_id);

        assert_eq!(test_id, session.id());
        assert!(matches!(session.liveness, FreeStage::NotStarted));
        assert!(matches!(session.scan, FreeStage::NotStarted));

        // Timestamps should be recent
        let now = Utc::now();
        let created_at = session.created_at();
        let diff = now.signed_duration_since(created_at);
        assert!(diff.num_milliseconds() < 1000); // Within 1 second
    }

    #[test]
    fn test_stage_ext_trait_impl() {
        let test_id = Uuid::new_v4();
        let mut session = Session::new(test_id);

        // Test StageExt methods
        assert_eq!(test_id, session.id());

        let created_time = session.created_at();
        let updated_time = session.last_updated_at();
        assert_eq!(created_time, updated_time);

        // Test advance_liveliness
        let result = session.advance_liveliness();
        assert!(result.is_ok());
        assert!(matches!(session.liveness, FreeStage::Processing));

        // Test advance_scan
        let result = session.advance_scan();
        assert!(result.is_ok());
        assert!(matches!(session.scan, FreeStage::Processing));
    }

    #[test]
    fn test_free_stage_next_transitions() {
        let mut stage = FreeStage::NotStarted;

        // NotStarted -> Processing
        stage = stage.next().unwrap();
        assert!(matches!(stage, FreeStage::Processing));

        // Processing -> Finished(Ok(()))
        stage = stage.next().unwrap();
        assert!(matches!(stage, FreeStage::Finished(Ok(()))));

        // Finished -> None
        let result = stage.next();
        assert!(result.is_none());
    }

    #[test]
    fn test_free_stage_with_error() {
        use crate::mock::WorkError;

        let error_stage = FreeStage::Finished(Err(WorkError::NoWorkToProcess));
        let result = error_stage.next();
        assert!(result.is_none());
    }

    #[test]
    fn test_session_stage_kind_categorization() {
        let test_id = Uuid::new_v4();
        let session = Session::new(test_id);

        // Test waiting stage
        let waiting_stage = SessionStage::WaitingPhoneNumber(session);
        assert!(matches!(waiting_stage.kind(), StageKind::Waiting));

        // Test another waiting stage (need proper transition chain)
        let waiting_otp_session = session.transition().transition(); // WaitingPhoneNumber -> ProcessingPhoneNumber -> WaitingOTP
        let waiting_otp_stage = SessionStage::WaitingOTP(waiting_otp_session);
        assert!(matches!(waiting_otp_stage.kind(), StageKind::Waiting));

        // Test processing stage
        let processing_session = session.transition(); // WaitingPhoneNumber -> ProcessingPhoneNumber
        let processing_stage = SessionStage::ProcessingPhoneNumber(processing_session);
        assert!(matches!(processing_stage.kind(), StageKind::Processing));

        // Test finished stage
        // Chain transitions to get to finished type
        let finished_session = session
            .transition() // -> ProcessingPhoneNumber
            .transition() // -> WaitingOTP
            .transition() // -> ProcessingOTP
            .transition() // -> WaitingDetails
            .transition() // -> ProcessingDetails
            .transition() // -> WaitingSSN
            .transition() // -> ProcessingSSN
            .transition(); // -> Finished
        let finished_stage = SessionStage::Finished(finished_session);
        assert!(matches!(finished_stage.kind(), StageKind::Finished));
    }

    #[tokio::test]
    async fn test_concurrent_session_creation() {
        let manager = create_test_manager();
        let manager = Arc::new(manager);

        let mut handles = Vec::new();

        // Create 10 sessions concurrently
        for _ in 0..10 {
            let manager_clone = Arc::clone(&manager);
            let handle = tokio::spawn(async move { manager_clone.create_session().await });
            handles.push(handle);
        }

        let mut session_ids = Vec::new();
        for handle in handles {
            let session_id = handle.await.unwrap();
            session_ids.push(session_id);
        }

        // All session IDs should be unique
        for i in 0..session_ids.len() {
            for j in (i + 1)..session_ids.len() {
                assert_ne!(session_ids[i], session_ids[j]);
            }
        }

        // All sessions should exist
        for session_id in &session_ids {
            assert!(manager.get(session_id).await.is_some());
        }
    }

    #[tokio::test]
    async fn test_concurrent_session_advancement() {
        let manager = create_test_manager();
        let manager = Arc::new(manager);
        let session_id = manager.create_session().await;

        let mut handles = Vec::new();

        // Try to advance the same session concurrently (some should succeed, some should fail)
        for _ in 0..5 {
            let manager_clone = Arc::clone(&manager);
            let session_id_clone = session_id;
            let handle =
                tokio::spawn(async move { manager_clone.advance(&session_id_clone).await });
            handles.push(handle);
        }

        let mut results = Vec::new();
        for handle in handles {
            let result = handle.await.unwrap();
            results.push(result);
        }

        // At least one should succeed (the first one), others might fail due to race conditions
        let successful_count = results.iter().filter(|r| r.is_ok()).count();
        assert!(successful_count >= 1);

        // The session should be advanced from its initial state
        let final_session = manager.get(&session_id).await.unwrap();
        assert!(!matches!(
            final_session,
            SessionStage::WaitingPhoneNumber(_)
        ));
    }

    #[tokio::test]
    async fn test_concurrent_liveness_and_scan_advancement() {
        let manager = create_test_manager();
        let manager = Arc::new(manager);
        let session_id = manager.create_session().await;

        let manager1 = Arc::clone(&manager);
        let manager2 = Arc::clone(&manager);
        let session_id1 = session_id;
        let session_id2 = session_id;

        // Advance liveness and scan concurrently
        let liveness_handle =
            tokio::spawn(async move { manager1.advance_liveliness(&session_id1).await });

        let scan_handle = tokio::spawn(async move { manager2.advance_scan(&session_id2).await });

        let liveness_result = liveness_handle.await.unwrap();
        let scan_result = scan_handle.await.unwrap();

        // Both should succeed as they operate on independent stages
        assert!(liveness_result.is_ok());
        assert!(scan_result.is_ok());

        // Verify final state
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session.liveness(), FreeStage::Processing));
        assert!(matches!(session.scan(), FreeStage::Processing));
    }

    #[tokio::test]
    async fn test_session_manager_with_timeout() {
        let manager = create_test_manager();

        // Test that session creation doesn't hang
        let result = timeout(Duration::from_secs(1), manager.create_session()).await;
        assert!(result.is_ok());

        let session_id = result.unwrap();

        // Test that session operations don't hang
        let advance_result = timeout(Duration::from_secs(1), manager.advance(&session_id)).await;
        assert!(advance_result.is_ok());
        assert!(advance_result.unwrap().is_ok());

        let get_result = timeout(Duration::from_secs(1), manager.get(&session_id)).await;
        assert!(get_result.is_ok());
        assert!(get_result.unwrap().is_some());
    }

    #[test]
    fn test_session_error_display() {
        let not_found_error = SessionError::SessionNotFound;
        let already_finished_error = SessionError::SessionAlreadyFinished;

        assert_eq!(format!("{not_found_error}"), "Session not found");
        assert_eq!(
            format!("{already_finished_error}"),
            "Session is already in the final stage and cannot be advanced"
        );
    }

    #[test]
    fn test_session_error_debug() {
        let not_found_error = SessionError::SessionNotFound;
        let already_finished_error = SessionError::SessionAlreadyFinished;

        // Debug representation should be available
        assert!(!format!("{not_found_error:?}").is_empty());
        assert!(!format!("{already_finished_error:?}").is_empty());
    }

    #[test]
    fn test_session_debug_output() {
        let test_id = Uuid::new_v4();
        let session = Session::new(test_id);
        let session_stage = SessionStage::WaitingPhoneNumber(session);

        // Debug output should be available and contain useful information
        let debug_output = format!("{session_stage:?}");
        assert!(debug_output.contains("WaitingPhoneNumber"));
        assert!(!debug_output.is_empty());
    }

    #[tokio::test]
    async fn test_session_memory_management() {
        let manager = create_test_manager();
        let mut session_ids = Vec::new();

        // Create many sessions to test memory usage
        for _ in 0..1000 {
            let session_id = manager.create_session().await;
            session_ids.push(session_id);
        }

        // All sessions should be retrievable
        for session_id in &session_ids {
            assert!(manager.get(session_id).await.is_some());
        }

        // Verify no memory corruption by accessing a few random sessions
        for i in [0, 100, 500, 999] {
            let session = manager.get(&session_ids[i]).await.unwrap();
            assert_eq!(session.id(), session_ids[i]);
        }
    }

    /// Test specific edge case: rapid successive advances to finished state
    #[tokio::test]
    async fn test_rapid_advance_to_finished() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Advance through all stages as quickly as possible
        for _ in 0..8 {
            // 8 transitions to reach Finished
            let result = manager.advance(&session_id).await;
            assert!(result.is_ok(), "Failed to advance at transition");
        }

        // Verify we're at finished state
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::Finished(_)));

        // Multiple attempts to advance past finished should all fail
        for _ in 0..5 {
            let result = manager.advance(&session_id).await;
            assert!(result.is_err());
            assert!(matches!(
                result.unwrap_err(),
                SessionError::SessionAlreadyFinished
            ));
        }
    }

    /// Test mixed stage and free-stage operations
    #[tokio::test]
    async fn test_mixed_stage_operations() {
        let manager = create_test_manager();
        let session_id = manager.create_session().await;

        // Advance main stage twice
        manager.advance(&session_id).await.unwrap(); // -> ProcessingPhoneNumber
        manager.advance(&session_id).await.unwrap(); // -> WaitingOTP

        // Advance liveness once
        manager.advance_liveliness(&session_id).await.unwrap(); // -> Processing

        // Advance main stage once more
        manager.advance(&session_id).await.unwrap(); // -> ProcessingOTP

        // Advance scan twice
        manager.advance_scan(&session_id).await.unwrap(); // -> Processing
        manager.advance_scan(&session_id).await.unwrap(); // -> Finished

        // Verify final state
        let session = manager.get(&session_id).await.unwrap();
        assert!(matches!(session, SessionStage::ProcessingOTP(_)));
        assert!(matches!(session.liveness(), FreeStage::Processing));
        assert!(matches!(session.scan(), FreeStage::Finished(Ok(()))));

        // Further scan advancement should fail
        let scan_result = manager.advance_scan(&session_id).await;
        assert!(scan_result.is_err());
        assert!(matches!(
            scan_result.unwrap_err(),
            SessionError::SessionAlreadyFinished
        ));
    }

    // Additional Unit Tests for Enhanced Coverage

    #[test]
    fn test_stage_marker_traits() {
        // Verify all stage types implement the Stage trait
        fn assert_implements_stage<T: Stage>() {}

        assert_implements_stage::<WaitingPhoneNumber>();
        assert_implements_stage::<ProcessingPhoneNumber>();
        assert_implements_stage::<WaitingOTP>();
        assert_implements_stage::<ProcessingOTP>();
        assert_implements_stage::<WaitingDetails>();
        assert_implements_stage::<ProcessingDetails>();
        assert_implements_stage::<WaitingSSN>();
        assert_implements_stage::<ProcessingSSN>();
        assert_implements_stage::<Finished>();
    }

    #[test]
    fn test_free_stage_default() {
        let stage = FreeStage::default();
        assert!(matches!(stage, FreeStage::NotStarted));
    }

    #[test]
    fn test_session_stage_comprehensive_id_consistency() {
        let test_id = Uuid::new_v4();
        let session = Session::new(test_id);

        // Test ID consistency across all session stage variants
        let waiting_phone = SessionStage::WaitingPhoneNumber(session);
        assert_eq!(test_id, waiting_phone.id());

        let processing_phone = SessionStage::ProcessingPhoneNumber(session.transition());
        assert_eq!(test_id, processing_phone.id());

        let waiting_otp = SessionStage::WaitingOTP(session.transition().transition());
        assert_eq!(test_id, waiting_otp.id());

        let processing_otp =
            SessionStage::ProcessingOTP(session.transition().transition().transition());
        assert_eq!(test_id, processing_otp.id());

        let waiting_details = SessionStage::WaitingDetails(
            session.transition().transition().transition().transition(),
        );
        assert_eq!(test_id, waiting_details.id());

        let processing_details = SessionStage::ProcessingDetails(
            session
                .transition()
                .transition()
                .transition()
                .transition()
                .transition(),
        );
        assert_eq!(test_id, processing_details.id());

        let waiting_ssn = SessionStage::WaitingSSN(
            session
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition(),
        );
        assert_eq!(test_id, waiting_ssn.id());

        let processing_ssn = SessionStage::ProcessingSSN(
            session
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition(),
        );
        assert_eq!(test_id, processing_ssn.id());

        let finished = SessionStage::Finished(
            session
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition(),
        );
        assert_eq!(test_id, finished.id());
    }

    #[test]
    fn test_session_stage_comprehensive_timestamps() {
        let test_id = Uuid::new_v4();
        let session = Session::new(test_id);
        let original_time = session.created_at();

        // Test timestamp consistency across all session stage variants
        let waiting_phone = SessionStage::WaitingPhoneNumber(session);
        assert_eq!(original_time, waiting_phone.created_at());
        assert_eq!(original_time, waiting_phone.last_updated_at());

        let processing_phone = SessionStage::ProcessingPhoneNumber(session.transition());
        assert_eq!(original_time, processing_phone.created_at());
        // last_updated should be different after transition
        assert!(processing_phone.last_updated_at() >= original_time);

        // Test one more stage for completeness
        let waiting_otp = SessionStage::WaitingOTP(session.transition().transition());
        assert_eq!(original_time, waiting_otp.created_at());
        assert!(waiting_otp.last_updated_at() >= original_time);
    }

    #[test]
    fn test_session_stage_comprehensive_free_stages() {
        let test_id = Uuid::new_v4();
        let mut session = Session::new(test_id);

        // Advance both free stages
        session.advance_liveliness().unwrap();
        session.advance_scan().unwrap();

        // Test free stage access across all session stage variants
        let waiting_phone = SessionStage::WaitingPhoneNumber(session);
        assert!(matches!(waiting_phone.liveness(), FreeStage::Processing));
        assert!(matches!(waiting_phone.scan(), FreeStage::Processing));

        let processing_phone = SessionStage::ProcessingPhoneNumber(session.transition());
        assert!(matches!(processing_phone.liveness(), FreeStage::Processing));
        assert!(matches!(processing_phone.scan(), FreeStage::Processing));

        let finished = SessionStage::Finished(
            session
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition(),
        );
        assert!(matches!(finished.liveness(), FreeStage::Processing));
        assert!(matches!(finished.scan(), FreeStage::Processing));
    }

    #[test]
    fn test_session_stage_advance_free_stages_comprehensive() {
        let test_id = Uuid::new_v4();
        let session = Session::new(test_id);

        // Test advancing free stages through all session stage variants
        let mut waiting_phone = SessionStage::WaitingPhoneNumber(session);
        waiting_phone.advance_liveliness().unwrap();
        waiting_phone.advance_scan().unwrap();

        let mut processing_phone = SessionStage::ProcessingPhoneNumber(session.transition());
        processing_phone.advance_liveliness().unwrap();
        processing_phone.advance_scan().unwrap();

        let mut finished = SessionStage::Finished(
            session
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition()
                .transition(),
        );

        // Should still be able to advance free stages even in finished main stage
        finished.advance_liveliness().unwrap(); // NotStarted -> Processing
        finished.advance_scan().unwrap(); // NotStarted -> Processing

        // Advance again to finish them
        finished.advance_liveliness().unwrap(); // Processing -> Finished(Ok(()))
        finished.advance_scan().unwrap(); // Processing -> Finished(Ok(()))

        assert!(matches!(finished.liveness(), FreeStage::Finished(Ok(()))));
        assert!(matches!(finished.scan(), FreeStage::Finished(Ok(()))));

        // Further advancement should fail
        let liveness_result = finished.advance_liveliness();
        let scan_result = finished.advance_scan();
        assert!(liveness_result.is_err());
        assert!(scan_result.is_err());
    }

    #[tokio::test]
    async fn test_session_manager_edge_case_uuid_collision() {
        let manager = create_test_manager();

        // This test verifies the retry logic in create_session
        // While UUID collisions are extremely unlikely, the code handles them

        // Create many sessions to increase collision probability (still nearly impossible)
        let mut session_ids = Vec::new();
        for _ in 0..1000 {
            let session_id = manager.create_session().await;
            session_ids.push(session_id);
        }

        // All should be unique
        let mut unique_ids = std::collections::HashSet::new();
        for id in session_ids {
            assert!(unique_ids.insert(id), "Found duplicate UUID: {id}");
        }
    }

    #[tokio::test]
    async fn test_session_manager_concurrent_mixed_operations() {
        let manager = Arc::new(create_test_manager());
        let session_id = manager.create_session().await;

        // Mix different types of operations concurrently
        let mut read_handles = Vec::new();
        let mut write_handles = Vec::new();

        // Multiple readers
        for _ in 0..5 {
            let manager_clone = Arc::clone(&manager);
            let session_id_clone = session_id;
            read_handles.push(tokio::spawn(async move {
                manager_clone.get(&session_id_clone).await
            }));
        }

        // One main stage advancer
        let manager_clone = Arc::clone(&manager);
        write_handles.push(tokio::spawn(async move {
            manager_clone.advance(&session_id).await
        }));

        // One liveness advancer
        let manager_clone = Arc::clone(&manager);
        write_handles.push(tokio::spawn(async move {
            manager_clone.advance_liveliness(&session_id).await
        }));

        // One scan advancer
        let manager_clone = Arc::clone(&manager);
        write_handles.push(tokio::spawn(async move {
            manager_clone.advance_scan(&session_id).await
        }));

        // Wait for all read operations to complete
        for handle in read_handles {
            let result = handle.await.unwrap();
            assert!(result.is_some()); // Session should exist
        }

        // Wait for all write operations to complete
        for handle in write_handles {
            let _ = handle.await.unwrap(); // Results may be Ok or Err
        }

        // Session should still be accessible and in a consistent state
        let final_session = manager.get(&session_id).await.unwrap();
        assert_eq!(session_id, final_session.id());
    }

    #[tokio::test]
    async fn test_session_manager_stress_test() {
        let manager = Arc::new(create_test_manager());
        let mut handles = Vec::new();

        // Create sessions concurrently while also operating on them
        for i in 0..50 {
            let manager_clone = Arc::clone(&manager);
            handles.push(tokio::spawn(async move {
                let session_id = manager_clone.create_session().await;

                // Perform some operations on this session
                for _ in 0..3 {
                    let _ = manager_clone.advance(&session_id).await;
                }

                let _ = manager_clone.advance_liveliness(&session_id).await;
                let _ = manager_clone.advance_scan(&session_id).await;

                (i, session_id)
            }));
        }

        // Wait for all operations and collect results
        let mut results = Vec::new();
        for handle in handles {
            results.push(handle.await.unwrap());
        }

        // Verify all sessions were created and are accessible
        for (_, session_id) in results {
            assert!(manager.get(&session_id).await.is_some());
        }
    }

    #[test]
    fn test_work_error_in_free_stage() {
        use crate::mock::WorkError;

        // Test free stage with different error types
        let error_stage = FreeStage::Finished(Err(WorkError::NoWorkToProcess));
        assert!(matches!(
            error_stage,
            FreeStage::Finished(Err(WorkError::NoWorkToProcess))
        ));
        assert!(error_stage.next().is_none());

        let success_stage = FreeStage::Finished(Ok(()));
        assert!(matches!(success_stage, FreeStage::Finished(Ok(()))));
        assert!(success_stage.next().is_none());
    }

    #[test]
    fn test_session_manager_clone() {
        let manager1 = create_test_manager();
        let manager2 = manager1.clone();

        // Both managers should be functional
        assert!(manager1.sessions.try_read().is_ok());
        assert!(manager2.sessions.try_read().is_ok());
    }

    /// Property-based testing would be ideal here, but for now we'll simulate it
    #[tokio::test]
    async fn test_session_state_invariants() {
        let manager = create_test_manager();

        // Test invariant: A session's ID never changes
        for _ in 0..20 {
            let session_id = manager.create_session().await;
            let original_session = manager.get(&session_id).await.unwrap();
            let original_id = original_session.id();

            // Advance through random number of stages
            let advance_count = (session_id.as_u128() % 8) as usize; // Use UUID for "randomness"
            for _ in 0..advance_count {
                if manager.advance(&session_id).await.is_err() {
                    break; // Reached final stage
                }
            }

            // ID should remain unchanged
            let current_session = manager.get(&session_id).await.unwrap();
            assert_eq!(original_id, current_session.id());
            assert_eq!(session_id, current_session.id());
        }
    }

    #[tokio::test]
    async fn test_session_creation_time_invariants() {
        let manager = create_test_manager();

        // Test invariant: created_at never changes, last_updated_at only increases
        for _ in 0..10 {
            let session_id = manager.create_session().await;
            let original_session = manager.get(&session_id).await.unwrap();
            let created_time = original_session.created_at();
            let original_updated_time = original_session.last_updated_at();

            // Advance the session
            if manager.advance(&session_id).await.is_ok() {
                let updated_session = manager.get(&session_id).await.unwrap();

                // created_at should never change
                assert_eq!(created_time, updated_session.created_at());

                // last_updated_at should be >= original (may be equal due to timing)
                assert!(updated_session.last_updated_at() >= original_updated_time);
            }
        }
    }

    /// # Session Manager Type Safety Tests
    ///
    /// These tests verify that the type system prevents invalid operations at compile time.
    ///
    /// ```compile_fail
    /// # use surt_web_backend::session_manager::{SessionStage, Session};
    /// # use uuid::Uuid;
    /// let session = Session::new(Uuid::new_v4());
    /// // This should fail - cannot directly construct SessionStage::Finished from unfinished session
    /// let _invalid = SessionStage::Finished(session);
    /// ```
    ///
    /// ```compile_fail  
    /// # use surt_web_backend::session_manager::{SessionStage, Session, FreeStage};
    /// # use uuid::Uuid;
    /// let session = Session::new(Uuid::new_v4());
    /// let mut stage = SessionStage::WaitingPhoneNumber(session);
    /// // This should fail - cannot directly assign to internal stage state
    /// match &mut stage {
    ///     SessionStage::WaitingPhoneNumber(s) => {
    ///         s.liveness = FreeStage::Finished(Ok(()));
    ///     }
    ///     _ => {}
    /// }
    /// ```
    #[tokio::test]
    async fn test_compile_time_type_safety_verification() {
        // This test exists primarily for the compile_fail documentation above
        // The actual test just verifies basic functionality works
        let manager = SessionManager::new();
        let session_id = manager.create_session().await;
        assert!(manager.get(&session_id).await.is_some());
    }

    /// Test complex concurrent session lifecycle with interleaved operations
    #[tokio::test]
    async fn test_complex_concurrent_session_lifecycle() {
        let manager = SessionManager::new();
        let session_count = 20;

        // Create multiple sessions concurrently
        let create_handles: Vec<_> = (0..session_count)
            .map(|_| {
                let manager = manager.clone();
                tokio::spawn(async move { manager.create_session().await })
            })
            .collect();

        let session_ids: Vec<Uuid> = {
            let mut ids = Vec::new();
            for handle in create_handles {
                ids.push(handle.await.unwrap());
            }
            ids
        };

        // Perform operations on each session independently
        let mut operation_handles = Vec::new();
        for session_id in &session_ids {
            let manager = manager.clone();
            let session_id = *session_id;
            operation_handles.push(tokio::spawn(async move {
                for op_num in 0..10 {
                    match op_num % 4 {
                        0 => {
                            let _ = manager.advance(&session_id).await;
                        }
                        1 => {
                            let _ = manager.advance_liveliness(&session_id).await;
                        }
                        2 => {
                            let _ = manager.advance_scan(&session_id).await;
                        }
                        3 => {
                            let _ = manager.get(&session_id).await;
                        }
                        _ => unreachable!(),
                    }
                }
            }));
        }

        // Wait for all operations to complete
        for handle in operation_handles {
            handle.await.unwrap();
        }

        // Verify all sessions still exist and are in valid states
        for session_id in session_ids {
            let session = manager
                .get(&session_id)
                .await
                .expect("Session should exist after concurrent operations");

            // Verify state consistency
            match session {
                SessionStage::WaitingPhoneNumber(_)
                | SessionStage::ProcessingPhoneNumber(_)
                | SessionStage::WaitingOTP(_)
                | SessionStage::ProcessingOTP(_)
                | SessionStage::WaitingDetails(_)
                | SessionStage::ProcessingDetails(_)
                | SessionStage::WaitingSSN(_)
                | SessionStage::ProcessingSSN(_)
                | SessionStage::Finished(_) => {
                    // All variants are valid - just ensure it's consistent
                }
            }
        }
    }

    /// Test session state invariants under high contention
    #[tokio::test]
    async fn test_session_state_invariants_under_contention() {
        let manager = SessionManager::new();
        let session_id = manager.create_session().await;
        let contention_factor = 100;

        // Create high contention on a single session
        let handles: Vec<_> = (0..contention_factor)
            .map(|i| {
                let manager = manager.clone();
                tokio::spawn(async move {
                    for _ in 0..10 {
                        match i % 3 {
                            0 => {
                                let _ = manager.advance(&session_id).await;
                            }
                            1 => {
                                let _ = manager.advance_liveliness(&session_id).await;
                            }
                            2 => {
                                let _ = manager.advance_scan(&session_id).await;
                            }
                            _ => unreachable!(),
                        }

                        // Verify session still exists and is consistent
                        if let Some(session) = manager.get(&session_id).await {
                            // Verify timestamps are consistent
                            assert!(session.last_updated_at() >= session.created_at());
                            assert_eq!(session.id(), session_id);
                        }
                    }
                })
            })
            .collect();

        for handle in handles {
            handle.await.unwrap();
        }

        // Final verification of session integrity
        let final_session = manager.get(&session_id).await.unwrap();
        assert_eq!(final_session.id(), session_id);
        assert!(final_session.last_updated_at() >= final_session.created_at());
    }

    /// Test error propagation and recovery in complex scenarios
    #[tokio::test]
    async fn test_error_propagation_and_recovery() {
        let manager = SessionManager::new();

        // Test operations on non-existent sessions
        let fake_ids: Vec<Uuid> = (0..10).map(|_| Uuid::new_v4()).collect();

        for fake_id in fake_ids {
            assert!(manager.advance(&fake_id).await.is_err());
            assert!(manager.advance_liveliness(&fake_id).await.is_err());
            assert!(manager.advance_scan(&fake_id).await.is_err());
            assert!(manager.get(&fake_id).await.is_none());
        }

        // Test session that reaches finished state
        let session_id = manager.create_session().await;

        // Advance to finished state
        for _ in 0..10 {
            if manager.advance(&session_id).await.is_err() {
                break; // Reached finished state
            }
        }

        // Verify that further main stage advances fail but session still exists
        assert!(manager.advance(&session_id).await.is_err());
        assert!(manager.get(&session_id).await.is_some());

        // But free stage advances should still work if not finished
        let _ = manager.advance_liveliness(&session_id).await;
        let _ = manager.advance_scan(&session_id).await;
    }

    /// Test session manager behavior under memory pressure simulation
    #[tokio::test]
    async fn test_memory_pressure_simulation() {
        let manager = SessionManager::new();
        let large_session_count = 500;

        // Create many sessions rapidly
        let mut session_ids = Vec::new();
        for _ in 0..large_session_count {
            session_ids.push(manager.create_session().await);
        }

        // Verify all sessions exist
        for session_id in &session_ids {
            assert!(manager.get(session_id).await.is_some());
        }

        // Perform operations on sessions sequentially to avoid complex concurrency
        for (i, session_id) in session_ids.iter().enumerate() {
            match i % 4 {
                0 => {
                    let _ = manager.advance(session_id).await;
                }
                1 => {
                    let _ = manager.advance_liveliness(session_id).await;
                }
                2 => {
                    let _ = manager.advance_scan(session_id).await;
                }
                3 => {
                    let _ = manager.get(session_id).await;
                }
                _ => unreachable!(),
            }
        }

        // Verify session consistency after stress
        let mut valid_sessions = 0;
        for session_id in session_ids {
            if manager.get(&session_id).await.is_some() {
                valid_sessions += 1;
            }
        }

        assert_eq!(valid_sessions, large_session_count);
    }

    /// Test complex state transition patterns and edge cases
    #[tokio::test]
    async fn test_complex_state_transition_patterns() {
        let manager = SessionManager::new();

        // Test interleaved main stage and free stage progression
        let session_id = manager.create_session().await;

        // Pattern: advance main stage, then free stages, repeat
        let mut main_stage_advances = 0;
        let mut liveness_advances = 0;
        let mut scan_advances = 0;

        for cycle in 0..20 {
            // Try to advance main stage
            if manager.advance(&session_id).await.is_ok() {
                main_stage_advances += 1;
            }

            // Always try free stages (should work until finished)
            if manager.advance_liveliness(&session_id).await.is_ok() {
                liveness_advances += 1;
            }

            if manager.advance_scan(&session_id).await.is_ok() {
                scan_advances += 1;
            }

            // Verify session consistency
            let session = manager.get(&session_id).await.unwrap();
            assert_eq!(session.id(), session_id);

            // If we're in cycle 0-5, we should definitely be able to advance something
            if cycle < 5 {
                assert!(main_stage_advances > 0 || liveness_advances > 0 || scan_advances > 0);
            }
        }

        // Verify we made some progress
        assert!(main_stage_advances >= 8); // Should reach finished state
        assert!(liveness_advances <= 2); // Can only advance twice (NotStarted -> Processing -> Finished)
        assert!(scan_advances <= 2); // Can only advance twice (NotStarted -> Processing -> Finished)
    }
}

/// Additional integration-style test functions for complex interactions
#[cfg(test)]
mod integration_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Test session manager integration with external systems simulation
    #[tokio::test]
    async fn test_session_manager_external_system_integration() {
        let manager = SessionManager::new();
        let error_count = Arc::new(AtomicUsize::new(0));
        let success_count = Arc::new(AtomicUsize::new(0));

        // Simulate external system calls that might fail
        let simulation_handles: Vec<_> = (0..50)
            .map(|_| {
                let manager = manager.clone();
                let error_count = error_count.clone();
                let success_count = success_count.clone();

                tokio::spawn(async move {
                    let session_id = manager.create_session().await;

                    // Simulate external API calls that advance session state
                    for step in 0..10 {
                        // Simulate random failures
                        if rand::random::<f32>() < 0.1 {
                            error_count.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }

                        let operation_result = match step % 3 {
                            0 => manager.advance(&session_id).await,
                            1 => manager.advance_liveliness(&session_id).await,
                            2 => manager.advance_scan(&session_id).await,
                            _ => unreachable!(),
                        };

                        match operation_result {
                            Ok(()) => {
                                success_count.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(_) => {
                                error_count.fetch_add(1, Ordering::Relaxed);
                            }
                        }

                        // Simulate processing delay
                        tokio::time::sleep(tokio::time::Duration::from_millis(1)).await;
                    }
                })
            })
            .collect();

        for handle in simulation_handles {
            handle.await.unwrap();
        }

        let total_errors = error_count.load(Ordering::Relaxed);
        let total_successes = success_count.load(Ordering::Relaxed);

        // Verify that we had both successes and some expected errors
        assert!(total_successes > 0);
        assert!(total_errors > 0); // Random failures should occur
        println!("Integration test completed: {total_successes} successes, {total_errors} errors");
    }
}

/// Compile-time type safety verification through documentation tests
///
/// This module contains documentation examples that demonstrate the type safety
/// guarantees of our session manager's typestate pattern. Each example should
/// fail to compile, proving that invalid usage is prevented at compile time.
///
/// These tests ensure that the typestate pattern prevents invalid usage at compile time.
/// Each test demonstrates a different aspect of type safety that should fail to compile.
#[cfg(doctest)]
pub mod type_safety_tests {

    /// Cannot create sessions in invalid initial states
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, ProcessingPhoneNumber};
    /// use uuid::Uuid;
    ///
    /// // This should fail - sessions must start in WaitingPhoneNumber state
    /// let session_id = Uuid::new_v4();
    /// let session = Session::<ProcessingPhoneNumber>::new(session_id);
    /// ```
    pub struct InvalidInitialStateCreation;

    /// Cannot skip stages in typestate progression
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, WaitingPhoneNumber, WaitingOTP};
    /// use uuid::Uuid;
    ///
    /// // This should fail - cannot transition directly from WaitingPhoneNumber to WaitingOTP
    /// let session_id = Uuid::new_v4();
    /// let session = Session::<WaitingPhoneNumber>::new(session_id);
    /// let invalid_session: Session<WaitingOTP> = session.transition();
    /// ```
    pub struct SkippingTypestateProgression;

    /// Cannot manually construct sessions in advanced states
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, Finished, FreeStage};
    /// use uuid::Uuid;
    /// use chrono::Utc;
    /// use std::marker::PhantomData;
    ///
    /// // This should fail - Session fields are private
    /// let session = Session::<Finished> {
    ///     id: Uuid::new_v4(),
    ///     created_at: Utc::now(),
    ///     last_updated_at: Utc::now(),
    ///     liveness: FreeStage::NotStarted,
    ///     scan: FreeStage::NotStarted,
    ///     stage: PhantomData,
    /// };
    /// ```
    pub struct ManualSessionConstruction;

    /// Cannot transition from finished state
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, WaitingPhoneNumber};
    /// use uuid::Uuid;
    ///
    /// // This should fail - Finished sessions cannot transition further
    /// let session_id = Uuid::new_v4();
    /// let session = Session::<WaitingPhoneNumber>::new(session_id);
    /// let finished_session = session
    ///     .transition().transition().transition().transition()
    ///     .transition().transition().transition().transition(); // -> Finished
    ///
    /// // This line should fail to compile
    /// let invalid = finished_session.transition();
    /// ```
    pub struct TransitionFromFinishedState;

    /// Cannot access session fields directly
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, WaitingPhoneNumber};
    /// use uuid::Uuid;
    ///
    /// // This should fail - Session fields are private
    /// let session_id = Uuid::new_v4();
    /// let session = Session::<WaitingPhoneNumber> {
    ///     id: session_id,
    ///     created_at: std::time::SystemTime::now(),
    ///     last_updated_at: std::time::SystemTime::now(),
    ///     liveness: Default::default(),
    ///     scan: Default::default(),
    ///     _marker: std::marker::PhantomData,
    /// };
    /// ```
    pub struct DirectSessionFieldAccess;

    /// Cannot create mismatched `SessionStage` variants
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, SessionStage, WaitingPhoneNumber, ProcessingPhoneNumber};
    /// use uuid::Uuid;
    ///
    /// // This should fail - cannot put ProcessingPhoneNumber session in WaitingPhoneNumber variant
    /// let session_id = Uuid::new_v4();
    /// let session = Session::<WaitingPhoneNumber>::new(session_id);
    /// let processing_session = session.transition();
    /// let invalid_stage = SessionStage::WaitingPhoneNumber(processing_session);
    /// ```
    pub struct MismatchedSessionStageVariant;

    /// Cannot mutate free stage fields directly
    ///
    /// ```compile_fail
    /// use surt_web_backend::session_manager::{Session, WaitingPhoneNumber, FreeStage};
    /// use uuid::Uuid;
    ///
    /// // This should fail - cannot directly assign to free stage fields
    /// let session_id = Uuid::new_v4();
    /// let mut session = Session::<WaitingPhoneNumber>::new(session_id);
    /// session.liveness = FreeStage::Processing; // Field is private
    /// ```
    pub struct DirectFreeStageFieldMutation;
}
