//! Typestate pattern for flow control. This makes it strict that you can only
//! call certain functions when in the correct state, maintaining the correct
//! business logic. This is modeled using types, thus enforced at compilation time

// Here, we define methods that only take self in order to consume it
#![allow(clippy::unused_self)]

use std::{collections::HashMap, marker::PhantomData};

use chrono::{DateTime, Utc};
use tokio::sync::RwLock;
use uuid::Uuid;

/// Trait representing a single stage in the session flow
pub trait FlowStage {}

/// Macro to define a new flow stage
macro_rules! stage {
    ($name:ident) => {
        /// Represents the current stage of the session flow
        ///
        /// This a zero-sized type, so it is used for compile-time checking
        /// and then erased, thus having zero runtime overhead
        #[derive(Debug, Clone, Copy)]
        pub struct $name;
        impl FlowStage for $name {}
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
pub struct Stage<S>
where
    S: FlowStage,
{
    created_at: DateTime<Utc>,
    last_updated_at: DateTime<Utc>,
    phantom: PhantomData<S>,
}

impl<S> Stage<S>
where
    S: FlowStage,
{
    /// Starts a new stage from the initial state
    #[must_use = "This does not have any side effects"]
    pub fn new() -> Self {
        let now = Utc::now();
        Stage {
            created_at: now,
            last_updated_at: now,
            phantom: PhantomData,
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
        impl Stage<$from> {
            /// Transition to the next stage
            #[must_use = "This does not have any side effects"]
            pub fn transition(self) -> Stage<$to> {
                Stage {
                    created_at: self.created_at,
                    last_updated_at: Utc::now(),
                    phantom: PhantomData,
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
    ProcessingPhoneNumber(Stage<ProcessingPhoneNumber>),
    /// Finished phone number stage
    FinishedPhoneNumber(Stage<FinishedPhoneNumber>),
    /// Processing OTP stage
    ProcessingOTP(Stage<ProcessingOTP>),
    /// Finished OTP stage
    FinishedOTP(Stage<FinishedOTP>),
    /// Processing details stage
    ProcessingDetails(Stage<ProcessingDetails>),
    /// Finished details stage
    FinishedDetails(Stage<FinishedDetails>),
    /// Processing SSN stage
    ProcessingSSN(Stage<ProcessingSSN>),
    /// Finished SSN stage
    FinishedSSN(Stage<FinishedSSN>),
}

/// Session manager for handling user sessions in-memory
#[derive(Debug, Default)]
pub struct SessionManager {
    sessions: RwLock<HashMap<Uuid, SessionStage>>,
}
impl SessionManager {
    /// Creates a new session manager
    #[must_use = "This does not have any side effects"]
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    /// Creates a new session
    pub async fn create_session(&self) -> Uuid {
        let session_id = Uuid::new_v4();

        let mut sessions = self.sessions.write().await;
        sessions.insert(
            session_id,
            SessionStage::ProcessingPhoneNumber(Stage::new()),
        );

        session_id
    }

    /// Retrieves a session by its ID
    pub async fn get(&self, session_id: &Uuid) -> Option<SessionStage> {
        let sessions = self.sessions.read().await;
        sessions.get(session_id).copied()
    }
}
