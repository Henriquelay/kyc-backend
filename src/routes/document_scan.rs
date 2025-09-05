use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct DocumentScan<S>
where
    S: RequestState,
{
    /// The session ID (optional for document scan)
    pub session_id: Uuid,
    /// Name extracted from document
    pub name: String,
    /// Date of birth extracted from document
    pub day_of_birth: String,
    /// Address extracted from document
    pub address: String,
    /// Metadata state of the request
    #[serde(skip)]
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
#[allow(clippy::enum_variant_names)]
pub(super) enum ValidationError {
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
    State(mut worker): State<Worker>,
    Json(doc_scan): Json<DocumentScan<Received>>,
) -> Ack {
    let ack = Ack::from_session_id(doc_scan.session_id);

    tokio::spawn(async move { worker.work_scan(&doc_scan.session_id).await });

    ack
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/document-scan", post(handler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use serde_json;
    use tower::ServiceExt;

    /// Helper function to create a test worker
    fn create_test_worker() -> Worker {
        Worker::new()
    }

    /// Helper function to create a valid document scan request
    fn create_valid_doc_scan() -> DocumentScan<Received> {
        DocumentScan {
            session_id: Uuid::new_v4(),
            name: "John Doe".to_string(),
            day_of_birth: "1990-01-01".to_string(),
            address: "123 Main St, City, State 12345".to_string(),
            state: PhantomData,
        }
    }

    /// Helper function to create an empty document scan request
    fn create_empty_name_doc_scan() -> DocumentScan<Received> {
        DocumentScan {
            session_id: Uuid::new_v4(),
            name: String::new(),
            day_of_birth: "1990-01-01".to_string(),
            address: "123 Main St".to_string(),
            state: PhantomData,
        }
    }

    #[test]
    fn test_document_scan_valid_validation() {
        let doc_scan = create_valid_doc_scan();
        let result = doc_scan.validate();
        
        assert!(result.is_ok());
        let validated = result.unwrap();
        assert_eq!(validated.name, "John Doe");
        assert_eq!(validated.day_of_birth, "1990-01-01");
        assert_eq!(validated.address, "123 Main St, City, State 12345");
    }

    #[test]
    fn test_document_scan_empty_name_validation() {
        let doc_scan = create_empty_name_doc_scan();
        let result = doc_scan.validate();
        
        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(matches!(error, ValidationError::EmptyName));
        assert_eq!(format!("{error}"), "Name cannot be empty");
    }

    #[test]
    fn test_document_scan_empty_date_of_birth_validation() {
        let mut doc_scan = create_valid_doc_scan();
        doc_scan.day_of_birth = String::new();
        
        let result = doc_scan.validate();
        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(matches!(error, ValidationError::EmptyDateOfBirth));
        assert_eq!(format!("{error}"), "Date of birth cannot be empty");
    }

    #[test]
    fn test_document_scan_empty_address_validation() {
        let mut doc_scan = create_valid_doc_scan();
        doc_scan.address = String::new();
        
        let result = doc_scan.validate();
        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(matches!(error, ValidationError::EmptyAddress));
        assert_eq!(format!("{error}"), "Address cannot be empty");
    }

    #[test]
    fn test_document_scan_whitespace_only_name_validation() {
        let mut doc_scan = create_valid_doc_scan();
        doc_scan.name = "   \t\n  ".to_string(); // Only whitespace
        
        let result = doc_scan.validate();
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::EmptyName));
    }

    #[test]
    fn test_document_scan_whitespace_only_date_validation() {
        let mut doc_scan = create_valid_doc_scan();
        doc_scan.day_of_birth = "   \t  ".to_string();
        
        let result = doc_scan.validate();
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::EmptyDateOfBirth));
    }

    #[test]
    fn test_document_scan_whitespace_only_address_validation() {
        let mut doc_scan = create_valid_doc_scan();
        doc_scan.address = "  \n\t  ".to_string();
        
        let result = doc_scan.validate();
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::EmptyAddress));
    }

    #[test]
    fn test_document_scan_trimming() {
        let mut doc_scan = create_valid_doc_scan();
        doc_scan.name = "  John Doe  ".to_string();
        doc_scan.day_of_birth = "\t1990-01-01\n".to_string();
        doc_scan.address = " 123 Main St ".to_string();
        
        let result = doc_scan.validate();
        assert!(result.is_ok());
        
        let validated = result.unwrap();
        assert_eq!(validated.name, "John Doe");
        assert_eq!(validated.day_of_birth, "1990-01-01");
        assert_eq!(validated.address, "123 Main St");
    }

    #[test]
    fn test_document_scan_debug_redacts_pii() {
        let doc_scan = create_valid_doc_scan();
        let debug_output = format!("{doc_scan:?}");
        
        // Should contain session_id but redact PII
        assert!(debug_output.contains("session_id"));
        assert!(debug_output.contains("[redacted]"));
        
        // Should NOT contain actual PII values
        assert!(!debug_output.contains("John Doe"));
        assert!(!debug_output.contains("1990-01-01"));
        assert!(!debug_output.contains("123 Main St"));
    }

    #[test]
    fn test_validation_error_display() {
        let empty_name = ValidationError::EmptyName;
        let empty_dob = ValidationError::EmptyDateOfBirth;
        let empty_address = ValidationError::EmptyAddress;
        
        assert_eq!(format!("{empty_name}"), "Name cannot be empty");
        assert_eq!(format!("{empty_dob}"), "Date of birth cannot be empty");
        assert_eq!(format!("{empty_address}"), "Address cannot be empty");
    }

    #[test]
    fn test_validation_error_debug() {
        let errors = [
            ValidationError::EmptyName,
            ValidationError::EmptyDateOfBirth,
            ValidationError::EmptyAddress,
        ];
        
        for error in errors {
            let debug_output = format!("{error:?}");
            assert!(!debug_output.is_empty());
        }
    }

    #[tokio::test]
    async fn test_document_scan_handler_success() {
        let worker = create_test_worker();
        let app = router().with_state(worker);
        
        let doc_scan = create_valid_doc_scan();
        let payload = serde_json::json!({
            "session_id": doc_scan.session_id,
            "name": doc_scan.name,
            "day_of_birth": doc_scan.day_of_birth,
            "address": doc_scan.address
        });
        
        let request = Request::builder()
            .uri("/document-scan")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_string(&payload).unwrap()))
            .unwrap();
            
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        
        // Debug: print response status and body if it fails
        if status == StatusCode::ACCEPTED {
            // Check response body only if status is correct
            let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
            
            assert!(body.get("session_id").is_some());
            assert_eq!(body.get("ack").unwrap(), &serde_json::Value::Bool(true));
            assert!(body.get("received_at").is_some());
        } else {
            let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let body_str = String::from_utf8_lossy(&body_bytes);
            eprintln!("Expected 202 ACCEPTED, got {status} with body: {body_str}");
        }
        
        assert_eq!(status, StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn test_document_scan_handler_invalid_json() {
        let worker = create_test_worker();
        let app = router().with_state(worker);
        
        let request = Request::builder()
            .uri("/document-scan")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(Body::from("invalid json"))
            .unwrap();
            
        let response = app.oneshot(request).await.unwrap();
        
        // Should return 400 Bad Request for invalid JSON
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_document_scan_handler_missing_fields() {
        let worker = create_test_worker();
        let app = router().with_state(worker);
        
        let incomplete_payload = serde_json::json!({
            "session_id": Uuid::new_v4(),
            "name": "John Doe"
            // Missing day_of_birth and address
        });
        
        let request = Request::builder()
            .uri("/document-scan")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_string(&incomplete_payload).unwrap()))
            .unwrap();
            
        let response = app.oneshot(request).await.unwrap();
        
        // Should return 422 Unprocessable Entity for missing required fields
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn test_document_scan_handler_wrong_http_method() {
        let worker = create_test_worker();
        let app = router().with_state(worker);
        
        let request = Request::builder()
            .uri("/document-scan")
            .method("GET") // Wrong method, should be POST
            .body(Body::empty())
            .unwrap();
            
        let response = app.oneshot(request).await.unwrap();
        
        // Should return 405 Method Not Allowed
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn test_document_scan_handler_wrong_path() {
        let worker = create_test_worker();
        let app = router().with_state(worker);
        
        let doc_scan = create_valid_doc_scan();
        let payload = serde_json::json!({
            "session_id": doc_scan.session_id,
            "name": doc_scan.name,
            "day_of_birth": doc_scan.day_of_birth,
            "address": doc_scan.address
        });
        
        let request = Request::builder()
            .uri("/wrong-path") // Wrong path
            .method("POST")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_string(&payload).unwrap()))
            .unwrap();
            
        let response = app.oneshot(request).await.unwrap();
        
        // Should return 404 Not Found
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_document_scan_handler_with_special_characters() {
        let worker = create_test_worker();
        let app = router().with_state(worker);
        
        let session_id = Uuid::new_v4();
        let payload = serde_json::json!({
            "session_id": session_id,
            "name": "José María Ñoño-García", // Special characters
            "day_of_birth": "1990-12-25",
            "address": "123 Cañón St, São Paulo, Zürich 12345"
        });
        
        let request = Request::builder()
            .uri("/document-scan")
            .method("POST")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_string(&payload).unwrap()))
            .unwrap();
            
        let response = app.oneshot(request).await.unwrap();
        
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        
        let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        
        assert_eq!(body.get("session_id").unwrap(), &session_id.to_string());
    }

    #[tokio::test]
    async fn test_document_scan_handler_concurrent_requests() {
        let worker = create_test_worker();
        let app = std::sync::Arc::new(router().with_state(worker));
        
        let mut handles = Vec::new();
        
        // Send 5 concurrent requests
        for i in 0..5 {
            let app_clone = app.clone();
            let handle = tokio::spawn(async move {
                let session_id = Uuid::new_v4();
                let payload = serde_json::json!({
                    "session_id": session_id,
                    "name": format!("Person {i}"),
                    "day_of_birth": "1990-01-01",
                    "address": format!("Address {i}")
                });
                
                let request = Request::builder()
                    .uri("/document-scan")
                    .method("POST")
                    .header("Content-Type", "application/json")
                    .body(Body::from(serde_json::to_string(&payload).unwrap()))
                    .unwrap();
                    
                (*app_clone).clone().oneshot(request).await
            });
            handles.push(handle);
        }
        
        // All requests should succeed
        for handle in handles {
            let response = handle.await.unwrap().unwrap();
            assert_eq!(response.status(), StatusCode::ACCEPTED);
        }
    }

    #[test]
    fn test_document_scan_session_id_consistency() {
        let session_id = Uuid::new_v4();
        let doc_scan = DocumentScan {
            session_id,
            name: "Test".to_string(),
            day_of_birth: "2000-01-01".to_string(),
            address: "Test Address".to_string(),
            state: PhantomData,
        };
        
        assert_eq!(doc_scan.session_id, session_id);
        
        // After validation, session_id should remain the same
        let validated = doc_scan.validate().unwrap();
        assert_eq!(validated.session_id, session_id);
    }

    /// Test edge case: maximum length inputs
    #[test]
    fn test_document_scan_very_long_inputs() {
        let long_string = "a".repeat(10000); // Very long string
        
        let doc_scan = DocumentScan {
            session_id: Uuid::new_v4(),
            name: long_string.clone(),
            day_of_birth: long_string.clone(),
            address: long_string.clone(),
            state: PhantomData,
        };
        
        let result = doc_scan.validate();
        assert!(result.is_ok());
        
        let validated = result.unwrap();
        assert_eq!(validated.name.len(), 10000);
        assert_eq!(validated.day_of_birth.len(), 10000);
        assert_eq!(validated.address.len(), 10000);
    }

    /// Test edge case: Unicode and emoji handling
    #[test]
    fn test_document_scan_unicode_and_emojis() {
        let doc_scan = DocumentScan {
            session_id: Uuid::new_v4(),
            name: "🎉 Test User 中文 🚀".to_string(),
            day_of_birth: "1990-01-01 📅".to_string(),
            address: "123 🏠 Unicode St, 中文 City".to_string(),
            state: PhantomData,
        };
        
        let result = doc_scan.validate();
        assert!(result.is_ok());
        
        let validated = result.unwrap();
        assert_eq!(validated.name, "🎉 Test User 中文 🚀");
        assert_eq!(validated.day_of_birth, "1990-01-01 📅");
        assert_eq!(validated.address, "123 🏠 Unicode St, 中文 City");
    }

    /// Test that validation maintains immutability principles
    #[test]
    fn test_document_scan_validation_immutability() {
        let original_doc_scan = create_valid_doc_scan();
        let original_name = original_doc_scan.name.clone();
        
        // Validation should consume the original and return a new one
        let validated = original_doc_scan.validate().unwrap();
        
        // Original values should be preserved in the validated version
        assert_eq!(validated.name, original_name);
        
        // The validated instance should be a different type
        // (This is enforced by the type system - DocumentScan<Validated> vs DocumentScan<Received>)
    }
}
