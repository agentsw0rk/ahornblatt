//! The shared HTTP guard (ADR-0135): the rules that keep an HTTP client of a tool from reaching
//! the own network, used by `fetch` and by the host import `ahornblatt::http_request`.

mod guard;
mod hosts;
mod identity;
mod resolver;
mod tool_http;

pub use guard::{
    Guard, GuardConfig, GuardError, GuardRequest, GuardResponse, HopHook, HopOutcome, PlainHttp,
};
pub use hosts::{host_matches, is_internal, listed};
pub use identity::Identity;
pub use resolver::{Resolver, SystemResolver};
pub use tool_http::GuardedToolHttp;
