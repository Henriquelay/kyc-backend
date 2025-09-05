//! Typestate pattern for flow control. This makes it strict that you can only
//! call certain functions when in the correct state, maintaining the correct
//! business logic. This is modeled using types, thus enforced at compilation time

// Here, we define methods that only take self in order to consume it
#![allow(clippy::unused_self)]

use std::{collections::HashMap, marker::PhantomData, sync::Arc};

use chrono::{DateTime, Utc};
use tokio::sync::RwLock;
use uuid::Uuid;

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

stage!(ProcessingPhoneNumber);
stage!(FinishedPhoneNumber);
stage!(ProcessingOTP);
stage!(FinishedOTP);
stage!(ProcessingDetails);
stage!(FinishedDetails);
stage!(ProcessingSSN);
stage!(FinishedSSN);

/// Represents the current stage of the session flow, along with metadata
#[derive(Debug, Clone, Copy, Default)]
pub struct Session<S>
where
    S: Stage,
{
    created_at: DateTime<Utc>,
    last_updated_at: DateTime<Utc>,
    stage: PhantomData<S>,
}

impl<S> Session<S>
where
    S: Stage,
{
    /// Starts a new stage from the initial state
    #[must_use = "This does not have any side effects"]
    pub fn new() -> Self {
        let now = Utc::now();
        Session {
            created_at: now,
            last_updated_at: now,
            stage: PhantomData,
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
}

/// Macro to implement transition methods between stages
macro_rules! transition {
    ($from:ty => $to:ty) => {
        impl Session<$from> {
            /// Transition to the next stage
            #[must_use = "This does not have any side effects"]
            pub fn transition(self) -> Session<$to> {
                Session {
                    created_at: self.created_at,
                    last_updated_at: Utc::now(),
                    stage: PhantomData,
                }
            }
        }
    };
}

transition!(ProcessingPhoneNumber => FinishedPhoneNumber);
transition!(FinishedPhoneNumber => ProcessingOTP);
transition!(ProcessingOTP => FinishedOTP);
transition!(FinishedOTP => ProcessingDetails);
transition!(ProcessingDetails => FinishedDetails);
transition!(FinishedDetails => ProcessingSSN);
transition!(ProcessingSSN => FinishedSSN);

/// Union type representing all possible session stages in a single simple type
#[derive(Debug, Clone, Copy)]
pub enum SessionStage {
    /// Processing phone number stage
    ProcessingPhoneNumber(Session<ProcessingPhoneNumber>),
    /// Finished phone number stage
    FinishedPhoneNumber(Session<FinishedPhoneNumber>),
    /// Processing OTP stage
    ProcessingOTP(Session<ProcessingOTP>),
    /// Finished OTP stage
    FinishedOTP(Session<FinishedOTP>),
    /// Processing details stage
    ProcessingDetails(Session<ProcessingDetails>),
    /// Finished details stage
    FinishedDetails(Session<FinishedDetails>),
    /// Processing SSN stage
    ProcessingSSN(Session<ProcessingSSN>),
    /// Finished SSN stage
    FinishedSSN(Session<FinishedSSN>),
}

impl SessionStage {
    /// Transitions the session stage to the next stage
    #[must_use = "This does not have any side effects"]
    pub fn transition(self) -> Option<Self> {
        Some(match self {
            SessionStage::ProcessingPhoneNumber(session) => {
                SessionStage::FinishedPhoneNumber(session.transition())
            }
            SessionStage::FinishedPhoneNumber(session) => {
                SessionStage::ProcessingOTP(session.transition())
            }
            SessionStage::ProcessingOTP(session) => SessionStage::FinishedOTP(session.transition()),
            SessionStage::FinishedOTP(session) => {
                SessionStage::ProcessingDetails(session.transition())
            }
            SessionStage::ProcessingDetails(session) => {
                SessionStage::FinishedDetails(session.transition())
            }
            SessionStage::FinishedDetails(session) => {
                SessionStage::ProcessingSSN(session.transition())
            }
            SessionStage::ProcessingSSN(session) => SessionStage::FinishedSSN(session.transition()),
            SessionStage::FinishedSSN(_session) => {
                return None;
            }
        })
    }
}

/// Session-related operation errors
#[derive(Debug, thiserror::Error)]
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
        let mut session_id = Uuid::new_v4();

        let mut sessions = self.sessions.write().await;
        // retries creating a session until it succeeds
        while sessions.contains_key(&session_id) {
            session_id = Uuid::new_v4();
        }

        if let Some(session) = sessions.insert(
            session_id,
            SessionStage::ProcessingPhoneNumber(Session::new()),
        ) {
            // We just checked for an existing session with the same ID, and this is the only place that adds a new session into the hashmap
            unreachable!(
                "Session ID collision detected: {session_id}, existing session: {session:?}"
            );
        }
        session_id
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
}
