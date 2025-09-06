//! Result endpoint for retrieving session status and stage information

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    session_manager::{FreeStage, SessionStage, StageKind},
};

/// Response for the result endpoint containing session status information
#[derive(Debug, Serialize)]
pub(super) struct ResultResponse {
    /// The session identifier
    session_id: Uuid,
    /// Whether the session is complete (all stages finished)
    complete: bool,
    /// Information about each stage in the session
    stages: SessionStages,
    /// When the session was created
    created_at: DateTime<Utc>,
    /// When the session was last updated
    last_updated_at: DateTime<Utc>,
}

/// Information about all stages in the session
#[derive(Debug, Serialize)]
pub(super) struct SessionStages {
    /// Phone number verification stage (part of main chain)
    phone_verification: StageInfo,
    /// OTP verification stage (part of main chain)
    otp_verification: StageInfo,
    /// Details submission stage (part of main chain)  
    details_submission: StageInfo,
    /// SSN verification stage (part of main chain)
    ssn_verification: StageInfo,
    /// Liveness check stage (independent)
    liveness_check: StageInfo,
    /// Document scan stage (independent)
    document_scan: StageInfo,
}

/// Information about a specific stage
#[derive(Debug, Serialize)]
pub(super) struct StageInfo {
    /// Current status of the stage
    status: StageStatus,
    /// When the stage was started (if applicable)
    started_at: Option<DateTime<Utc>>,
    /// When the stage was completed (if applicable)  
    completed_at: Option<DateTime<Utc>>,
}

/// Status of a stage
#[derive(Debug, Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum StageStatus {
    /// Stage has not been started yet
    Pending,
    /// Stage is currently being processed
    InProgress,
    /// Stage has completed successfully
    Completed,
    /// Stage has failed
    Failed,
}

impl From<FreeStage> for StageStatus {
    fn from(stage: FreeStage) -> Self {
        match stage {
            FreeStage::NotStarted => StageStatus::Pending,
            FreeStage::Processing => StageStatus::InProgress,
            FreeStage::Finished(Ok(())) => StageStatus::Completed,
            FreeStage::Finished(Err(_)) => StageStatus::Failed,
        }
    }
}

impl From<StageKind> for StageStatus {
    fn from(kind: StageKind) -> Self {
        match kind {
            StageKind::Waiting => StageStatus::Pending,
            StageKind::Processing => StageStatus::InProgress,
            StageKind::Finished => StageStatus::Completed,
        }
    }
}

/// Handler for the result endpoint
#[tracing::instrument(skip(worker), fields(session_id = %session_id))]
async fn handler(
    Path(session_id): Path<Uuid>,
    State(worker): State<Worker>,
) -> impl IntoResponse {
    tracing::debug!("Result endpoint called for session {}", session_id);

    // Get the session from the session manager
    let session = match worker.session_manager().get(&session_id).await {
        Some(session) => session,
        None => {
            tracing::warn!("Session {} not found", session_id);
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({
                    "error": "Session not found",
                    "session_id": session_id
                })),
            )
                .into_response();
        }
    };

    // Determine the main chain stage information based on current session state
    let (phone_status, otp_status, details_status, ssn_status) = match &session {
        SessionStage::WaitingPhoneNumber(_) => (
            StageStatus::Pending,
            StageStatus::Pending,
            StageStatus::Pending,
            StageStatus::Pending,
        ),
        SessionStage::ProcessingPhoneNumber(_) => (
            StageStatus::InProgress,
            StageStatus::Pending,
            StageStatus::Pending,
            StageStatus::Pending,
        ),
        SessionStage::WaitingOTP(_) => (
            StageStatus::Completed,
            StageStatus::Pending,
            StageStatus::Pending,
            StageStatus::Pending,
        ),
        SessionStage::ProcessingOTP(_) => (
            StageStatus::Completed,
            StageStatus::InProgress,
            StageStatus::Pending,
            StageStatus::Pending,
        ),
        SessionStage::WaitingDetails(_) => (
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::Pending,
            StageStatus::Pending,
        ),
        SessionStage::ProcessingDetails(_) => (
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::InProgress,
            StageStatus::Pending,
        ),
        SessionStage::WaitingSSN(_) => (
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::Pending,
        ),
        SessionStage::ProcessingSSN(_) => (
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::InProgress,
        ),
        SessionStage::Finished(_) => (
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::Completed,
            StageStatus::Completed,
        ),
    };

    // Get independent stage statuses from the session
    let liveness_status = StageStatus::from(session.liveness());
    let document_status = StageStatus::from(session.scan());

    // Determine if the session is complete (main chain finished)
    let complete = matches!(session, SessionStage::Finished(_));

    let response = ResultResponse {
        session_id,
        complete,
        stages: SessionStages {
            phone_verification: StageInfo {
                status: phone_status,
                started_at: Some(session.created_at()),
                completed_at: if matches!(phone_status, StageStatus::Completed) {
                    Some(session.last_updated_at())
                } else {
                    None
                },
            },
            otp_verification: StageInfo {
                status: otp_status,
                started_at: if matches!(otp_status, StageStatus::Pending) {
                    None
                } else {
                    Some(session.last_updated_at())
                },
                completed_at: if matches!(otp_status, StageStatus::Completed) {
                    Some(session.last_updated_at())
                } else {
                    None
                },
            },
            details_submission: StageInfo {
                status: details_status,
                started_at: if matches!(details_status, StageStatus::Pending) {
                    None
                } else {
                    Some(session.last_updated_at())
                },
                completed_at: if matches!(details_status, StageStatus::Completed) {
                    Some(session.last_updated_at())
                } else {
                    None
                },
            },
            ssn_verification: StageInfo {
                status: ssn_status,
                started_at: if matches!(ssn_status, StageStatus::Pending) {
                    None
                } else {
                    Some(session.last_updated_at())
                },
                completed_at: if matches!(ssn_status, StageStatus::Completed) {
                    Some(session.last_updated_at())
                } else {
                    None
                },
            },
            liveness_check: StageInfo {
                status: liveness_status,
                started_at: if matches!(liveness_status, StageStatus::Pending) {
                    None
                } else {
                    Some(session.last_updated_at())
                },
                completed_at: if matches!(liveness_status, StageStatus::Completed | StageStatus::Failed) {
                    Some(session.last_updated_at())
                } else {
                    None
                },
            },
            document_scan: StageInfo {
                status: document_status,
                started_at: if matches!(document_status, StageStatus::Pending) {
                    None
                } else {
                    Some(session.last_updated_at())
                },
                completed_at: if matches!(document_status, StageStatus::Completed | StageStatus::Failed) {
                    Some(session.last_updated_at())
                } else {
                    None
                },
            },
        },
        created_at: session.created_at(),
        last_updated_at: session.last_updated_at(),
    };

    tracing::info!(
        session_id = %session_id,
        complete = complete,
        main_stage = ?session.kind(),
        liveness = ?session.liveness(),
        document_scan = ?session.scan(),
        "Session result retrieved successfully"
    );

    (StatusCode::OK, Json(response)).into_response()
}

/// Creates the router for the result endpoint
pub(super) fn router() -> Router<Worker> {
    Router::new().route("/result", post(handler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Method, Request, StatusCode},
        Router,
    };
    use tower::ServiceExt;

    fn test_uuid() -> Uuid {
        Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap()
    }

    fn create_test_app() -> Router {
        crate::routes::router()
    }

    #[tokio::test]
    async fn test_result_handler_success() {
        let app = create_test_app();

        // First create a session
        let create_request = Request::builder()
            .method(Method::POST)
            .uri("/session/new")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"number": "+1234567890"}"#))
            .unwrap();

        let create_response = app.clone().oneshot(create_request).await.unwrap();
        assert_eq!(create_response.status(), StatusCode::ACCEPTED);

        let body = axum::body::to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();
        let create_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        let session_id = create_json["session_id"].as_str().unwrap();

        // Now test the result endpoint
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/session/{session_id}/result"))
            .header("content-type", "application/json")
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        // Parse response to verify structure
        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        assert_eq!(response_json["session_id"], session_id.to_string());
        assert!(response_json["complete"].is_boolean());
        assert!(response_json["stages"].is_object());
        assert!(response_json["created_at"].is_string());
        assert!(response_json["last_updated_at"].is_string());

        // Verify stages structure
        let stages = &response_json["stages"];
        let stage_names = [
            "phone_verification",
            "otp_verification", 
            "details_submission",
            "ssn_verification",
            "liveness_check",
            "document_scan",
        ];

        for stage_name in stage_names {
            let stage = &stages[stage_name];
            assert!(stage["status"].is_string());
        }
    }

    #[tokio::test]
    async fn test_result_handler_nonexistent_session() {
        let app = create_test_app();
        let fake_session_id = Uuid::new_v4();

        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/session/{fake_session_id}/result"))
            .header("content-type", "application/json")
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        assert_eq!(response_json["error"], "Session not found");
        assert_eq!(response_json["session_id"], fake_session_id.to_string());
    }

    #[tokio::test]
    async fn test_result_handler_wrong_http_method() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = Request::builder()
            .method(Method::GET)
            .uri(format!("/session/{session_id}/result"))
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}
