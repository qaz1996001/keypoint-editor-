/// Re-export module for backward compatibility.
///
/// The original data.rs was split into:
///   - model.rs: data structures (KeypointData, Status, Classification, FrameAnnotation)
///   - csv_io.rs: CSV I/O (load_session, save_session, compute_baseline, etc.)
///   - session.rs: session discovery (SessionInfo, find_sessions)

pub use crate::model::*;
pub use crate::csv_io::*;
pub use crate::session::*;
