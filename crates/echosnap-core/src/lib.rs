//! Core domain library for EchoSnap (回响快语).
//!
//! Deliberately free of UI and OS-specific dependencies (mirroring the
//! `lib/` vs `app/` boundary from `stencil-hq/tern`) so all domain logic,
//! persistence, validation, and AI formatting can be unit-tested on any host.

pub mod ai;
pub mod error;
pub mod models;
pub mod ocr_clean;
pub mod selector;
pub mod sender;
pub mod storage;
pub mod updater;
pub mod validation;

pub use error::{CoreError, Result};
pub use models::*;
