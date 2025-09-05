use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use dashmap::DashMap;
use rand::Rng;
use tokio::time::sleep;
use tracing::{info, warn, error};
use uuid::Uuid;

use crate::models::*;

#[derive(Clone)]
pub struct KycService {
    sessions: Arc<DashMap<Uuid, KycSession>>,
}

impl KycService {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(DashMap::new()),
        }
    }

    pub fn get_or_create_session(&self, session_id: Option<Uuid>) -> Uuid {
        match session_id {
            Some(id) => {
                if !self.sessions.contains_key(&id) {
                    self.sessions.insert(id, KycSession::new());
                }
                id
            }
            None => {
                let session = KycSession::new();
                let id = session.session_id;
                self.sessions.insert(id, session);
                id
            }
        }
    }

    pub fn get_session(&self, session_id: Uuid) -> Option<KycSession> {
        self.sessions.get(&session_id).map(|entry| entry.clone())
    }

    pub fn start_phone_stage(&self, session_id: Uuid, phone_number: String) -> Result<(), String> {
        let mut session = self.sessions.get_mut(&session_id)
            .ok_or("Session not found")?;

        // Check if already completed or in progress
        match session.phone.status {
            StageStatus::Completed => return Err("Phone stage already completed".to_string()),
            StageStatus::InProgress => return Err("Phone stage already in progress".to_string()),
            _ => {}
        }

        session.phone.status = StageStatus::InProgress;
        session.phone.started_at = Some(Utc::now());
        session.phone_number = Some(phone_number);

        info!(session_id = %session_id, "Phone stage started");

        // Spawn background task
        let sessions = self.sessions.clone();
        let delay_seconds = rand::Rng::gen_range(&mut rand::thread_rng(), 5..=30);
        tokio::spawn(async move {
            Self::run_stage_timer(sessions, session_id, "phone", delay_seconds).await;
        });

        Ok(())
    }

    pub fn start_otp_stage(&self, session_id: Uuid, otp_code: String) -> Result<(), String> {
        let mut session = self.sessions.get_mut(&session_id)
            .ok_or("Session not found")?;

        // Check dependencies - phone must be completed
        if !matches!(session.phone.status, StageStatus::Completed) {
            return Err("Phone stage must be completed before OTP".to_string());
        }

        // Check if already completed or in progress
        match session.otp.status {
            StageStatus::Completed => return Err("OTP stage already completed".to_string()),
            StageStatus::InProgress => return Err("OTP stage already in progress".to_string()),
            _ => {}
        }

        session.otp.status = StageStatus::InProgress;
        session.otp.started_at = Some(Utc::now());
        session.otp_code = Some(otp_code);

        info!(session_id = %session_id, "OTP stage started");

        // Spawn background task
        let sessions = self.sessions.clone();
        let delay_seconds = rand::Rng::gen_range(&mut rand::thread_rng(), 5..=30);
        tokio::spawn(async move {
            Self::run_stage_timer(sessions, session_id, "otp", delay_seconds).await;
        });

        Ok(())
    }

    pub fn start_details_stage(&self, session_id: Uuid, details: DetailsRequest) -> Result<(), String> {
        let mut session = self.sessions.get_mut(&session_id)
            .ok_or("Session not found")?;

        // Check dependencies - OTP must be completed
        if !matches!(session.otp.status, StageStatus::Completed) {
            return Err("OTP stage must be completed before details".to_string());
        }

        // Check if already completed or in progress
        match session.details.status {
            StageStatus::Completed => return Err("Details stage already completed".to_string()),
            StageStatus::InProgress => return Err("Details stage already in progress".to_string()),
            _ => {}
        }

        session.details.status = StageStatus::InProgress;
        session.details.started_at = Some(Utc::now());
        session.legal_name = Some(details.legal_name);
        session.date_of_birth = Some(details.date_of_birth);
        session.address = Some(details.address);

        info!(session_id = %session_id, "Details stage started");

        // Spawn background task
        let sessions = self.sessions.clone();
        let delay_seconds = rand::Rng::gen_range(&mut rand::thread_rng(), 5..=30);
        tokio::spawn(async move {
            Self::run_stage_timer(sessions, session_id, "details", delay_seconds).await;
        });

        Ok(())
    }

    pub fn start_ssn_stage(&self, session_id: Uuid, ssn: String) -> Result<(), String> {
        let mut session = self.sessions.get_mut(&session_id)
            .ok_or("Session not found")?;

        // Check dependencies - Details must be completed
        if !matches!(session.details.status, StageStatus::Completed) {
            return Err("Details stage must be completed before SSN".to_string());
        }

        // Check if already completed or in progress
        match session.ssn_stage.status {
            StageStatus::Completed => return Err("SSN stage already completed".to_string()),
            StageStatus::InProgress => return Err("SSN stage already in progress".to_string()),
            _ => {}
        }

        session.ssn_stage.status = StageStatus::InProgress;
        session.ssn_stage.started_at = Some(Utc::now());
        session.ssn = Some(ssn);

        info!(session_id = %session_id, "SSN stage started");

        // Spawn background task
        let sessions = self.sessions.clone();
        let delay_seconds = rand::Rng::gen_range(&mut rand::thread_rng(), 5..=30);
        tokio::spawn(async move {
            Self::run_stage_timer(sessions, session_id, "ssn", delay_seconds).await;
        });

        Ok(())
    }

    pub fn start_document_scan_stage(&self, session_id: Uuid, doc_scan: DocumentScanRequest) -> Result<(), String> {
        let mut session = self.sessions.get_mut(&session_id)
            .ok_or("Session not found")?;

        // Document scan is independent - no dependencies

        // Check if already completed or in progress
        match session.document_scan.status {
            StageStatus::Completed => return Err("Document scan stage already completed".to_string()),
            StageStatus::InProgress => return Err("Document scan stage already in progress".to_string()),
            _ => {}
        }

        session.document_scan.status = StageStatus::InProgress;
        session.document_scan.started_at = Some(Utc::now());
        session.scanned_name = Some(doc_scan.scanned_name);
        session.scanned_dob = Some(doc_scan.scanned_dob);
        session.scanned_address = Some(doc_scan.scanned_address);

        info!(session_id = %session_id, "Document scan stage started");

        // Spawn background task
        let sessions = self.sessions.clone();
        let delay_seconds = rand::Rng::gen_range(&mut rand::thread_rng(), 5..=30);
        tokio::spawn(async move {
            Self::run_stage_timer(sessions, session_id, "document_scan", delay_seconds).await;
        });

        Ok(())
    }

    pub fn start_liveness_check_stage(&self, session_id: Uuid) -> Result<(), String> {
        let mut session = self.sessions.get_mut(&session_id)
            .ok_or("Session not found")?;

        // Liveness check is independent - no dependencies

        // Check if already completed or in progress
        match session.liveness_check.status {
            StageStatus::Completed => return Err("Liveness check stage already completed".to_string()),
            StageStatus::InProgress => return Err("Liveness check stage already in progress".to_string()),
            _ => {}
        }

        session.liveness_check.status = StageStatus::InProgress;
        session.liveness_check.started_at = Some(Utc::now());

        info!(session_id = %session_id, "Liveness check stage started");

        // Spawn background task
        let sessions = self.sessions.clone();
        let delay_seconds = rand::Rng::gen_range(&mut rand::thread_rng(), 5..=30);
        tokio::spawn(async move {
            Self::run_stage_timer(sessions, session_id, "liveness_check", delay_seconds).await;
        });

        Ok(())
    }

    async fn run_stage_timer(sessions: Arc<DashMap<Uuid, KycSession>>, session_id: Uuid, stage: &str, delay_seconds: u64) {
        let delay = Duration::from_secs(delay_seconds);

        info!(session_id = %session_id, stage = stage, delay_seconds = delay_seconds, "Stage timer started");

        // Sleep for the random duration
        sleep(delay).await;

        // Update stage to completed
        if let Some(mut session) = sessions.get_mut(&session_id) {
            let stage_info = match stage {
                "phone" => &mut session.phone,
                "otp" => &mut session.otp,
                "details" => &mut session.details,
                "ssn" => &mut session.ssn_stage,
                "document_scan" => &mut session.document_scan,
                "liveness_check" => &mut session.liveness_check,
                _ => {
                    error!("Unknown stage: {}", stage);
                    return;
                }
            };

            stage_info.status = StageStatus::Completed;
            stage_info.completed_at = Some(Utc::now());

            info!(session_id = %session_id, stage = stage, "Stage completed");
        } else {
            warn!(session_id = %session_id, stage = stage, "Session not found when completing stage");
        }
    }

    pub fn get_status(&self, session_id: Uuid) -> Option<StatusResponse> {
        self.sessions.get(&session_id).map(|session| StatusResponse::from(session.value()))
    }

    pub fn list_sessions(&self) -> Vec<Uuid> {
        self.sessions.iter().map(|entry| *entry.key()).collect()
    }
}

impl Default for KycService {
    fn default() -> Self {
        Self::new()
    }
}
