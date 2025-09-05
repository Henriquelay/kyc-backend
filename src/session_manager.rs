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
