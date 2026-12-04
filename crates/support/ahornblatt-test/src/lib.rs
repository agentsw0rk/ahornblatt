//! Test helpers (E12): mock executor, mock tools, event recording.

pub mod conformance;
mod mock_llm;
#[cfg(unix)]
mod script;
mod temp_dir;

pub use mock_llm::MockLlmClient;
#[cfg(unix)]
pub use script::{PROBE_ENV, set_mode, write_script};
pub use temp_dir::TestDir;
