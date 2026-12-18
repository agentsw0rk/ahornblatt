# ahornblatt-tools-web

**Layer:** `adapters` · **Status:** ADR-0141 stage 4: the `fetch` tool is gone from here (it is the tool package `fetch` of agentsw0rk/ahornblatt-tool-packages, with its hosts from the spec's network grant, enforced by `ahornblatt-http-guard`). What stays is the page loading of knowledge URLs: `html_to_text(html)` (ADR-0113): readable text for knowledge pages (page furniture dropped, headings as `#` lines, list items `- `, table cells ` | `, entities decoded). `fetch_page(url, &Validators) -> Result<Page, String>` (ADR-0113, `tests/page.rs`): GET with `If-None-Match`/`If-Modified-Since`, `304` = `Page::NotModified`, `Page::Fetched { text, validators }`; redirects only within the same origin (max 5), 30 s, 5 MiB (`MAX_PAGE_BYTES`), `User-Agent: ahornblatt`; text, Markdown and HTML by `Content-Type` (fallback extension), UTF-8 or Latin-1 charset; no allow list or address block (the spec's URLs are the list).

## Purpose
Fetch and read the pages of `knowledge.urls` (E14 F14.8, ADR-0113); only builds with the host feature `knowledge-urls` pay for an HTTP client.

## Features / ADRs
ADR-0113, ADR-0141; formerly ADR-0098, ADR-0108

## Allowed dependencies
- ahornblatt crates: none
- External: regex, reqwest; dev: tokio, wiremock

Other dependencies only after checking against [ADR-0016](../../../docs/adr/0016-layered-architecture.md).

## Invariants
- `fetch_page` follows no redirect to another origin and sends no cookies or authorization.

## Tests
- `tests/page.rs` against a local wiremock server.

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-tools-web`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.
