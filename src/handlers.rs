use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::{get, post},
    Router,
};
use chrono::Utc;
use serde::Deserialize;
use tracing::{info, warn};
use uuid::Uuid;

use crate::models::*;
use crate::service::KycService;

pub type AppState = Arc<KycService>;

#[derive(Deserialize)]
pub struct SessionQuery {
    session_id: Option<Uuid>,
}

pub fn create_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health_check))
        .route("/api/v1/phone", post(submit_phone))
        .route("/api/v1/otp", post(submit_otp))
        .route("/api/v1/details", post(submit_details))
        .route("/api/v1/ssn", post(submit_ssn))
        .route("/api/v1/document-scan", post(submit_document_scan))
        .route("/api/v1/liveness-check", post(submit_liveness_check))
        .route("/api/v1/status/{session_id}", get(get_status))
        .route("/api/v1/sessions", get(list_sessions))
}

async fn health_check() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "healthy",
        "timestamp": Utc::now()
    }))
}

async fn submit_phone(
    State(service): State<AppState>,
    Query(query): Query<SessionQuery>,
    Json(payload): Json<PhoneNumberRequest>,
) -> Result<Json<AckResponse>, (StatusCode, Json<serde_json::Value>)> {
    // Validate input
    if let Err(err) = payload.validate() {
        warn!("Phone number validation failed: {}", err);
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": err})),
        ));
    }

    let session_id = service.get_or_create_session(query.session_id);
    
    match service.start_phone_stage(session_id, payload.phone_number) {
        Ok(_) => {
            info!(session_id = %session_id, "Phone stage initiated");
            Ok(Json(AckResponse {
                ack: true,
                session_id,
                received_at: Utc::now(),
                message: "Phone number received and processing started".to_string(),
            }))
        }
        Err(err) => {
            warn!(session_id = %session_id, error = %err, "Failed to start phone stage");
            Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": err})),
            ))
        }
    }
}

async fn submit_otp(
    State(service): State<AppState>,
    Query(query): Query<SessionQuery>,
    Json(payload): Json<OtpRequest>,
) -> Result<Json<AckResponse>, (StatusCode, Json<serde_json::Value>)> {
    // Validate input
    if let Err(err) = payload.validate() {
        warn!("OTP validation failed: {}", err);
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": err})),
        ));
    }

    let session_id = match query.session_id {
        Some(id) => id,
        None => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": "session_id is required for OTP"})),
            ));
        }
    };
    
    match service.start_otp_stage(session_id, payload.otp_code) {
        Ok(_) => {
            info!(session_id = %session_id, "OTP stage initiated");
            Ok(Json(AckResponse {
                ack: true,
                session_id,
                received_at: Utc::now(),
                message: "OTP received and processing started".to_string(),
            }))
        }
        Err(err) => {
            warn!(session_id = %session_id, error = %err, "Failed to start OTP stage");
            Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": err})),
            ))
        }
    }
}

async fn submit_details(
    State(service): State<AppState>,
    Query(query): Query<SessionQuery>,
    Json(payload): Json<DetailsRequest>,
) -> Result<Json<AckResponse>, (StatusCode, Json<serde_json::Value>)> {
    // Validate input
    if let Err(err) = payload.validate() {
        warn!("Details validation failed: {}", err);
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": err})),
        ));
    }

    let session_id = match query.session_id {
        Some(id) => id,
        None => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": "session_id is required for details"})),
            ));
        }
    };
    
    match service.start_details_stage(session_id, payload) {
        Ok(_) => {
            info!(session_id = %session_id, "Details stage initiated");
            Ok(Json(AckResponse {
                ack: true,
                session_id,
                received_at: Utc::now(),
                message: "Details received and processing started".to_string(),
            }))
        }
        Err(err) => {
            warn!(session_id = %session_id, error = %err, "Failed to start details stage");
            Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": err})),
            ))
        }
    }
}

async fn submit_ssn(
    State(service): State<AppState>,
    Query(query): Query<SessionQuery>,
    Json(payload): Json<SsnRequest>,
) -> Result<Json<AckResponse>, (StatusCode, Json<serde_json::Value>)> {
    // Validate input
    if let Err(err) = payload.validate() {
        warn!("SSN validation failed: {}", err);
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": err})),
        ));
    }

    let session_id = match query.session_id {
        Some(id) => id,
        None => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": "session_id is required for SSN"})),
            ));
        }
    };
    
    match service.start_ssn_stage(session_id, payload.ssn) {
        Ok(_) => {
            info!(session_id = %session_id, "SSN stage initiated");
            Ok(Json(AckResponse {
                ack: true,
                session_id,
                received_at: Utc::now(),
                message: "SSN received and processing started".to_string(),
            }))
        }
        Err(err) => {
            warn!(session_id = %session_id, error = %err, "Failed to start SSN stage");
            Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": err})),
            ))
        }
    }
}

async fn submit_document_scan(
    State(service): State<AppState>,
    Query(query): Query<SessionQuery>,
    Json(payload): Json<DocumentScanRequest>,
) -> Result<Json<AckResponse>, (StatusCode, Json<serde_json::Value>)> {
    // Validate input
    if let Err(err) = payload.validate() {
        warn!("Document scan validation failed: {}", err);
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": err})),
        ));
    }

    let session_id = service.get_or_create_session(query.session_id);
    
    match service.start_document_scan_stage(session_id, payload) {
        Ok(_) => {
            info!(session_id = %session_id, "Document scan stage initiated");
            Ok(Json(AckResponse {
                ack: true,
                session_id,
                received_at: Utc::now(),
                message: "Document scan received and processing started".to_string(),
            }))
        }
        Err(err) => {
            warn!(session_id = %session_id, error = %err, "Failed to start document scan stage");
            Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": err})),
            ))
        }
    }
}

async fn submit_liveness_check(
    State(service): State<AppState>,
    Query(query): Query<SessionQuery>,
    Json(_payload): Json<LivenessCheckRequest>,
) -> Result<Json<AckResponse>, (StatusCode, Json<serde_json::Value>)> {
    let session_id = service.get_or_create_session(query.session_id);
    
    match service.start_liveness_check_stage(session_id) {
        Ok(_) => {
            info!(session_id = %session_id, "Liveness check stage initiated");
            Ok(Json(AckResponse {
                ack: true,
                session_id,
                received_at: Utc::now(),
                message: "Liveness check received and processing started".to_string(),
            }))
        }
        Err(err) => {
            warn!(session_id = %session_id, error = %err, "Failed to start liveness check stage");
            Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": err})),
            ))
        }
    }
}

async fn get_status(
    State(service): State<AppState>,
    Path(session_id): Path<Uuid>,
) -> Result<Json<StatusResponse>, (StatusCode, Json<serde_json::Value>)> {
    match service.get_status(session_id) {
        Some(status) => {
            info!(session_id = %session_id, "Status retrieved");
            Ok(Json(status))
        }
        None => {
            warn!(session_id = %session_id, "Session not found");
            Err((
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error": "Session not found"})),
            ))
        }
    }
}

async fn list_sessions(
    State(service): State<AppState>,
) -> Json<serde_json::Value> {
    let sessions = service.list_sessions();
    info!("Listed {} sessions", sessions.len());
    Json(serde_json::json!({
        "sessions": sessions,
        "count": sessions.len()
    }))
}
