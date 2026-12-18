//! Knowledge pages: `fetch_page` and `html_to_text` (ADR-0113). The `fetch` tool is the tool
//! package `fetch` since ADR-0141.

mod html;
mod page;

pub use html::html_to_text;
pub use page::{MAX_PAGE_BYTES, Page, Validators, fetch_page};
