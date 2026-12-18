//! What `ahornblatt-k8-ops` and ahornblatt studio share to prepare a cluster for agents (ADR-0131
//! decision 3): the reads of `doctor` and the writes of `agent add`, as library code with
//! structured results. Nothing here prints; the callers show the results.

pub mod add;
pub mod agent;
pub mod caller_spec;
pub mod callers;
pub mod credentials_check;
pub mod doctor;
pub mod grants;
pub mod hcl;
pub mod netpol_check;
pub mod overview;
pub mod remove;
pub mod schedules;
pub mod secrets;
pub mod server_token;
pub mod services;
pub mod settings;
pub mod spire;
pub mod test_call;
#[cfg(feature = "testing")]
pub mod testing;
pub mod users;
pub mod workload;

pub use services::{AnyTransport, ProxyTransport, Services};
pub use settings::{OPERATOR_POLICY, Settings};
