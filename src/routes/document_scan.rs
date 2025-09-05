use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use crate::routes::{Ack, Random, Received, RequestState, Validated};

#[derive(Deserialize)]
pub struct DocumentScan<S>
where
    S: RequestState,
{
    /// The session ID (optional for document scan)
    pub session_id: Option<Uuid>,
    /// Name extracted from document
    pub name: String,
    /// Date of birth extracted from document
    pub day_of_birth: String,
    /// Address extracted from document
    pub address: String,
    /// Metadata state of the request
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for DocumentScan<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentScan")
            .field("session_id", &self.session_id)
            .field("name", &"[redacted]")
            .field("day_of_birth", &"[redacted]")
            .field("address", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    #[error("Name cannot be empty")]
    EmptyName,
    #[error("Date of birth cannot be empty")]
    EmptyDateOfBirth,
    #[error("Address cannot be empty")]
    EmptyAddress,
}

impl DocumentScan<Received> {
    fn validate(self) -> Result<DocumentScan<Validated>, ValidationError> {
        let name = self.name.trim().to_owned();
        let day_of_birth = self.day_of_birth.trim().to_owned();
        let address = self.address.trim().to_owned();
        
        if name.is_empty() {
            return Err(ValidationError::EmptyName);
        }
        
        if day_of_birth.is_empty() {
            return Err(ValidationError::EmptyDateOfBirth);
        }
        
        if address.is_empty() {
            return Err(ValidationError::EmptyAddress);
        }
        
        Ok(DocumentScan {
            session_id: self.session_id,
            name,
            day_of_birth,
            address,
            state: PhantomData,
        })
    }
}

#[axum::debug_handler]
async fn handler(
    State(mut rng): State<Random>,
    Json(doc_scan): Json<DocumentScan<Received>>,
) -> Json<Ack> {
    let ack = match doc_scan.session_id {
        Some(session_id) => Ack::from_session(session_id),
        None => Ack::new_session(),
    };
    tokio::spawn(async move { rng.simulate_work().await });

    Json(ack)
}

pub(super) fn router() -> Router<Random> {
    Router::new().route("/document-scan", post(handler))
}
