use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Arc,
};

use chrono::{DateTime, Utc};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::mock::WorkError;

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

#[derive(Debug, Clone, Copy, Default)]
pub enum FreeStage {
    #[default]
    NotStarted,
    Processing,
    Finished(Result<(), WorkError>),
}

impl FreeStage {
    fn advance(&self) -> Option<Self> {
        match self {
            FreeStage::NotStarted => Some(FreeStage::Processing),
            FreeStage::Processing => Some(FreeStage::Finished(Ok(()))),
            FreeStage::Finished(_) => None,
        }
    }
}

/// Represents the current stage of the session flow, along with metadata
#[derive(Debug, Clone, Copy, Default)]
pub struct Session {
    created_at: DateTime<Utc>,
    last_updated_at: DateTime<Utc>,
    liveness: FreeStage,
    scan: FreeStage,
}

impl Session {
    /// Starts a new stage from the initial state
    #[must_use = "This does not have any side effects"]
    pub fn new() -> Self {
        let now = Utc::now();
        Session {
            created_at: now,
            last_updated_at: now,
            liveness: FreeStage::NotStarted,
            scan: FreeStage::NotStarted,
        }
    }

    /// Returns the creation timestamp of the stage flow
    #[must_use = "This does not have any side effects"]
    pub fn created_at(&self) -> DateTime<Utc> {
        self.created_at
    }

    /// Returns the last updated timestamp of the stage
    #[must_use = "This does not have any side effects"]
    pub fn last_updated_at(&self) -> DateTime<Utc> {
        self.last_updated_at
    }

    #[must_use = "A None indicates that the stage cannot be advanced, for it is already finished"]
    fn advance_liveliness(&mut self) -> Option<()> {
        self.liveness = self.liveness.advance()?;
        Some(())
    }

    #[must_use = "A None indicates that the stage cannot be advanced, for it is already finished"]
    fn advance_scan(&mut self) -> Option<()> {
        self.scan = self.scan.advance()?;
        Some(())
    }
}

/// Union type representing all possible session stages in a single simple type
#[derive(Debug, Clone, Copy)]
pub enum SessionStage {
    /// Waiting for phone number stage
    WaitingPhoneNumber(Session),
    /// Processing phone number stage
    ProcessingPhoneNumber(Session),
    /// Finished phone number stage
    WaitingOTP(Session),
    /// Processing OTP stage
    ProcessingOTP(Session),
    /// Finished OTP stage
    WaitingDetails(Session),
    /// Processing details stage
    ProcessingDetails(Session),
    /// Finished details stage
    WaitingSSN(Session),
    /// Processing SSN stage
    ProcessingSSN(Session),
    /// Finished SSN stage
    Finished(Session),
}

pub enum StageKind {
    Waiting,
    Processing,
    Finished,
}

impl SessionStage {
    #[must_use]
    pub fn kind(&self) -> StageKind {
        match self {
            SessionStage::WaitingPhoneNumber(_) => StageKind::Waiting,
            SessionStage::ProcessingPhoneNumber(_) => StageKind::Processing,
            SessionStage::WaitingOTP(_) => StageKind::Waiting,
            SessionStage::ProcessingOTP(_) => StageKind::Processing,
            SessionStage::WaitingDetails(_) => StageKind::Waiting,
            SessionStage::ProcessingDetails(_) => StageKind::Processing,
            SessionStage::WaitingSSN(_) => StageKind::Waiting,
            SessionStage::ProcessingSSN(_) => StageKind::Processing,
            SessionStage::Finished(_) => StageKind::Finished,
        }
    }

    #[must_use = "This does not have any side effects"]
    fn session_owned(self) -> Session {
        match self {
            SessionStage::WaitingPhoneNumber(session)
            | SessionStage::ProcessingPhoneNumber(session)
            | SessionStage::WaitingOTP(session)
            | SessionStage::ProcessingOTP(session)
            | SessionStage::WaitingDetails(session)
            | SessionStage::ProcessingDetails(session)
            | SessionStage::WaitingSSN(session)
            | SessionStage::ProcessingSSN(session)
            | SessionStage::Finished(session) => session,
        }
    }

    #[must_use = "This does not have any side effects"]
    pub fn session_ref(&self) -> &Session {
        match self {
            SessionStage::WaitingPhoneNumber(session)
            | SessionStage::ProcessingPhoneNumber(session)
            | SessionStage::WaitingOTP(session)
            | SessionStage::ProcessingOTP(session)
            | SessionStage::WaitingDetails(session)
            | SessionStage::ProcessingDetails(session)
            | SessionStage::WaitingSSN(session)
            | SessionStage::ProcessingSSN(session)
            | SessionStage::Finished(session) => session,
        }
    }

    #[must_use = "This does not have any side effects"]
    fn session_mut(&mut self) -> &mut Session {
        match self {
            SessionStage::WaitingPhoneNumber(session)
            | SessionStage::ProcessingPhoneNumber(session)
            | SessionStage::WaitingOTP(session)
            | SessionStage::ProcessingOTP(session)
            | SessionStage::WaitingDetails(session)
            | SessionStage::ProcessingDetails(session)
            | SessionStage::WaitingSSN(session)
            | SessionStage::ProcessingSSN(session)
            | SessionStage::Finished(session) => session,
        }
    }

    /// Transitions the session stage to the next stage
    #[must_use = "This does not have any side effects"]
    fn transition(self) -> Option<Self> {
        Some(match self {
            SessionStage::WaitingPhoneNumber(session) => {
                SessionStage::ProcessingPhoneNumber(session)
            }
            SessionStage::ProcessingPhoneNumber(session) => SessionStage::WaitingOTP(session),
            SessionStage::WaitingOTP(session) => SessionStage::ProcessingOTP(session),
            SessionStage::ProcessingOTP(session) => SessionStage::WaitingDetails(session),
            SessionStage::WaitingDetails(session) => SessionStage::ProcessingDetails(session),
            SessionStage::ProcessingDetails(session) => SessionStage::WaitingSSN(session),
            SessionStage::WaitingSSN(session) => SessionStage::ProcessingSSN(session),
            SessionStage::ProcessingSSN(session) => SessionStage::Finished(session),
            SessionStage::Finished(_session) => {
                return None;
            }
        })
    }

    #[must_use = "This does not have any side effects"]
    pub fn created_at(&self) -> DateTime<Utc> {
        self.session_ref().created_at
    }

    #[must_use = "This does not have any side effects"]
    pub fn last_updated_at(&self) -> DateTime<Utc> {
        self.session_ref().last_updated_at()
    }

    #[must_use = "This does not have any side effects"]
    pub fn liveness(&self) -> FreeStage {
        self.session_ref().liveness
    }

    #[must_use = "This does not have any side effects"]
    pub fn scan(&self) -> FreeStage {
        self.session_ref().scan
    }
}

/// Session-related operation errors
#[derive(Debug, thiserror::Error, Clone, Copy)]
pub enum SessionError {
    #[error("Session not found")]
    SessionNotFound,
    #[error("Session is already in the final stage and cannot be advanced")]
    SessionAlreadyFinished,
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
                    entry.insert(SessionStage::ProcessingPhoneNumber(Session::new()));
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

    pub async fn advance_liveliness(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        if stage.session_mut().advance_liveliness().is_none() {
            return Err(SessionError::SessionAlreadyFinished);
        }

        Ok(())
    }

    pub async fn advance_scan(&self, session_id: &Uuid) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        let stage = sessions
            .get_mut(session_id)
            .ok_or(SessionError::SessionNotFound)?;
        if stage.session_mut().advance_scan().is_none() {
            return Err(SessionError::SessionAlreadyFinished);
        }

        Ok(())
    }
}
