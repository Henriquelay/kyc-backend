//! This module contains the core session management logic and routers

// Just to keep example code and keep using example struct fields
#![allow(dead_code)]

mod mock;
mod routes;
mod session_manager;
pub use session_manager::SessionError;

pub use routes::router;
