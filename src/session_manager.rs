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
pub trait Stage {}

/// Macro to define a new flow stage
macro_rules! stage {
    ($name:ident) => {
        /// Represents the current stage of the session flow
        ///
        /// This a zero-sized type, so it is used for compile-time checking
        /// and then erased, thus having zero runtime overhead
        #[derive(Debug, Clone, Copy)]
        pub struct $name;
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
pub enum FreeStage {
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
pub struct Session<S: Stage> {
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
    pub fn new(id: Uuid) -> Self {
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
pub trait StageExt {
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
pub enum SessionStage {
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
pub enum StageKind {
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
    pub fn kind(&self) -> StageKind {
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
    pub fn id(&self) -> Uuid {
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
    pub fn created_at(&self) -> DateTime<Utc> {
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
    pub fn last_updated_at(&self) -> DateTime<Utc> {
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
    pub fn liveness(&self) -> FreeStage {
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
    pub fn scan(&self) -> FreeStage {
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
    pub fn advance_liveliness(&mut self) -> Result<(), SessionError> {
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
    pub fn advance_scan(&mut self) -> Result<(), SessionError> {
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
pub struct SessionManager {
    sessions: Arc<RwLock<HashMap<Uuid, SessionStage>>>,
}
impl SessionManager {
    /// Creates a new session manager
    #[must_use = "This does not have any side effects"]
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Creates a new session
    pub async fn create_session(&self) -> Uuid {
        let mut sessions = self.sessions.write().await;
        // retries creating a session until it succeeds
        loop {
            let session_id = Uuid::new_v4();
            let entry = sessions.entry(session_id);
            match entry {
                Entry::Vacant(entry) => {
                    entry.insert(SessionStage::WaitingPhoneNumber(Session::new(session_id)));
                    return session_id;
                }
                Entry::Occupied(_) => {}
            }
        }
    }

    /// Retrieves a session by its ID
    pub async fn get(&self, session_id: &Uuid) -> Option<SessionStage> {
        let sessions = self.sessions.read().await;
        sessions.get(session_id).copied()
    }

    /// Advances the session to the next stage
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    pub async fn advance(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        *stage = stage
            .transition()
            .ok_or(SessionError::SessionAlreadyFinished)?;

        Ok(())
    }

    /// Advances the liveliness stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    pub async fn advance_liveliness(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        stage.advance_liveliness()
    }

    /// Advances the scan stage of the session
    ///
    /// # Errors
    /// Returns an error if the session is already finished
    pub async fn advance_scan(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        stage.advance_scan()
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
}
