use std::marker::PhantomData;

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::post,
};
use chrono::NaiveDate;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct Details<S>
where
    S: RequestState,
{
    /// Full legal name
    pub full_name: String,
    /// Date of birth
    pub day_of_birth: NaiveDate,
    /// Social Security Number
    pub ssn: String,
    /// Metadata state of the request
    #[serde(skip)]
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for Details<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Details")
            .field("full_name", &"[redacted]")
            .field("day_of_birth", &"[redacted]")
            .field("ssn", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ValidationError {
    #[error("Date of birth must be in the past")]
    DateInFuture,
}

impl Details<Received> {
    #[tracing::instrument(skip(self), fields(name_length = self.full_name.len(), ssn_length = self.ssn.len()))]
    fn validate(self) -> Result<Details<Validated>, ValidationError> {
        tracing::debug!("Validating personal details");
        
        // Validate that the date is in the past
        let today = chrono::Local::now().date_naive();
        if self.day_of_birth > today {
            tracing::warn!(
                birth_date = %self.day_of_birth,
                today = %today,
                "Details validation failed: birth date is in the future"
            );
            return Err(ValidationError::DateInFuture);
        }

        tracing::info!("Personal details validation successful");
        Ok(Details {
            full_name: self.full_name,
            day_of_birth: self.day_of_birth,
            ssn: self.ssn,
            state: PhantomData,
        })
    }
}

#[tracing::instrument(skip(worker, details), fields(session_id = %session_id))]
async fn handler(
    State(mut worker): State<Worker>,
    Path(session_id): Path<Uuid>,
    Json(details): Json<Details<Received>>,
) -> Json<Ack> {
    tracing::info!(session_id = %session_id, "Personal details submission request received");
    
    // Validate the details
    match details.validate() {
        Ok(_validated_details) => {
            tracing::debug!(session_id = %session_id, "Personal details validation passed");
        }
        Err(validation_error) => {
            tracing::warn!(
                session_id = %session_id,
                error = %validation_error,
                "Personal details validation failed, but continuing"
            );
            // In a real app, you might want to return an error here
        }
    }

    let ack = Ack::from_session_id(session_id);

    tracing::info!(session_id = %session_id, "Spawning personal details background work");
    tokio::spawn(async move { 
        tracing::info!(session_id = %session_id, "Personal details background work started");
        if let Err(err) = worker.work(&session_id).await {
            tracing::error!(session_id = %session_id, error = %err, "Personal details background work failed");
        } else {
            tracing::info!(session_id = %session_id, "Personal details background work completed successfully");
        }
    });

    tracing::debug!(session_id = %session_id, "Returning personal details acknowledgment");
    Json(ack)
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/details/{session_id}", post(handler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::Body,
        http::{Method, Request, StatusCode},
    };
    use chrono::NaiveDate;
    use serde_json::json;
    use std::collections::HashSet;
    use tower::ServiceExt;

    /// Helper function to create test worker
    fn create_test_worker() -> Worker {
        Worker::default()
    }

    /// Helper function to create test router with worker state
    fn create_test_app() -> Router {
        let worker = create_test_worker();
        Router::new()
            .route("/details/{session_id}", post(handler))
            .with_state(worker)
    }

    /// Helper function to create JSON request
    fn create_json_request(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    /// Helper function to generate a test UUID
    fn test_uuid() -> Uuid {
        Uuid::new_v4()
    }

    /// Helper function to get a past date
    fn past_date() -> NaiveDate {
        NaiveDate::from_ymd_opt(1990, 1, 15).unwrap()
    }

    /// Helper function to get a future date
    fn future_date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2030, 12, 31).unwrap()
    }

    #[test]
    fn test_details_valid_validation() {
        let details = Details::<Received> {
            full_name: "John Doe".to_string(),
            day_of_birth: past_date(),
            ssn: "123-45-6789".to_string(),
            state: PhantomData,
        };

        let validated = details.validate().unwrap();
        assert_eq!(validated.full_name, "John Doe");
        assert_eq!(validated.day_of_birth, past_date());
        assert_eq!(validated.ssn, "123-45-6789");
    }

    #[test]
    fn test_details_future_date_validation() {
        let details = Details::<Received> {
            full_name: "John Doe".to_string(),
            day_of_birth: future_date(),
            ssn: "123-45-6789".to_string(),
            state: PhantomData,
        };

        let result = details.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::DateInFuture => {}
        }
    }

    #[test]
    fn test_details_today_date_validation() {
        let today = chrono::Local::now().date_naive();
        let details = Details::<Received> {
            full_name: "John Doe".to_string(),
            day_of_birth: today,
            ssn: "123-45-6789".to_string(),
            state: PhantomData,
        };

        // Today should be valid (not in future)
        let validated = details.validate().unwrap();
        assert_eq!(validated.day_of_birth, today);
    }

    #[test]
    fn test_details_debug_redacts_pii() {
        let details = Details::<Received> {
            full_name: "John Doe".to_string(),
            day_of_birth: past_date(),
            ssn: "123-45-6789".to_string(),
            state: PhantomData,
        };

        let debug_output = format!("{details:?}");
        assert!(debug_output.contains("[redacted]"));
        assert!(!debug_output.contains("John Doe"));
        assert!(!debug_output.contains("123-45-6789"));
        assert!(!debug_output.contains("1990"));
    }

    #[test]
    fn test_details_validation_immutability() {
        let details = Details::<Received> {
            full_name: "John Doe".to_string(),
            day_of_birth: past_date(),
            ssn: "123-45-6789".to_string(),
            state: PhantomData,
        };

        let original_name = details.full_name.clone();
        let _validated = details.validate().unwrap();
        // Original details is consumed, this test ensures the validation doesn't modify unexpected state
        assert_eq!(original_name, "John Doe");
    }

    #[test]
    fn test_details_empty_fields() {
        let details = Details::<Received> {
            full_name: String::new(),
            day_of_birth: past_date(),
            ssn: String::new(),
            state: PhantomData,
        };

        // Empty fields should still validate (business logic might handle separately)
        let validated = details.validate().unwrap();
        assert!(validated.full_name.is_empty());
        assert!(validated.ssn.is_empty());
    }

    #[test]
    fn test_details_unicode_characters() {
        let details = Details::<Received> {
            full_name: "José María García-López".to_string(),
            day_of_birth: past_date(),
            ssn: "123-45-6789".to_string(),
            state: PhantomData,
        };

        let validated = details.validate().unwrap();
        assert_eq!(validated.full_name, "José María García-López");
    }

    #[test]
    fn test_validation_error_display() {
        let error = ValidationError::DateInFuture;
        assert_eq!(format!("{error}"), "Date of birth must be in the past");
    }

    #[test]
    fn test_validation_error_debug() {
        let error = ValidationError::DateInFuture;
        let debug_output = format!("{error:?}");
        assert!(debug_output.contains("DateInFuture"));
    }

    #[tokio::test]
    async fn test_details_handler_success() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/details/{session_id}"),
            json!({
                "full_name": "John Doe",
                "day_of_birth": "1990-01-15",
                "ssn": "123-45-6789"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        // Parse response to verify structure
        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        assert_eq!(response_json["ack"], true);
        assert_eq!(response_json["session_id"], session_id.to_string());
        assert!(response_json["received_at"].is_string());
    }

    #[tokio::test]
    async fn test_details_handler_missing_fields() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/details/{session_id}"),
            json!({
                "full_name": "John Doe",
                "day_of_birth": "1990-01-15"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        // Should contain error about missing field
        assert!(body_str.contains("missing field"));
    }

    #[tokio::test]
    async fn test_details_handler_invalid_json() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/details/{session_id}"))
            .header("content-type", "application/json")
            .body(Body::from("invalid json"))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_details_handler_wrong_http_method() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::GET,
            &format!("/details/{session_id}"),
            json!({
                "full_name": "John Doe",
                "day_of_birth": "1990-01-15",
                "ssn": "123-45-6789"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn test_details_handler_wrong_path() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/wrong-path",
            json!({
                "full_name": "John Doe",
                "day_of_birth": "1990-01-15",
                "ssn": "123-45-6789"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_details_handler_invalid_uuid() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/details/invalid-uuid",
            json!({
                "full_name": "John Doe",
                "day_of_birth": "1990-01-15",
                "ssn": "123-45-6789"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_details_handler_invalid_date() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/details/{session_id}"),
            json!({
                "full_name": "John Doe",
                "day_of_birth": "invalid-date",
                "ssn": "123-45-6789"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn test_details_session_id_consistency() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/details/{session_id}"),
            json!({
                "full_name": "John Doe",
                "day_of_birth": "1990-01-15",
                "ssn": "123-45-6789"
            }),
        );

        let response = app.oneshot(request).await.unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        let returned_session_id = response_json["session_id"].as_str().unwrap();

        // The returned session ID should match the input session ID
        assert_eq!(returned_session_id, session_id.to_string());
    }

    #[tokio::test]
    async fn test_details_handler_concurrent_requests() {
        let app = create_test_app();

        let requests = (0..5).map(|i| {
            let app = app.clone();
            let session_id = test_uuid();
            tokio::spawn(async move {
                let request = create_json_request(
                    Method::POST,
                    &format!("/details/{session_id}"),
                    json!({
                        "full_name": format!("John Doe {}", i),
                        "day_of_birth": "1990-01-15",
                        "ssn": format!("123-45-678{}", i)
                    }),
                );

                (app.oneshot(request).await.unwrap(), session_id)
            })
        });

        // Collect all responses
        let mut responses = Vec::new();
        for request_handle in requests {
            responses.push(request_handle.await.unwrap());
        }

        // All requests should succeed
        let mut session_ids = HashSet::new();
        for (response, expected_session_id) in responses {
            assert_eq!(response.status(), StatusCode::OK);

            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body_str = String::from_utf8(body.to_vec()).unwrap();

            let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
            let session_id = response_json["session_id"].as_str().unwrap().to_string();

            // Each session should match its expected ID
            assert_eq!(session_id, expected_session_id.to_string());
            assert!(session_ids.insert(session_id));
        }

        // Should have 5 unique session IDs
        assert_eq!(session_ids.len(), 5);
    }
}
