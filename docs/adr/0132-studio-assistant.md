# ADR-0132: An assistant in ahornblatt studio that builds the spec with an LLM

- **Status:** Accepted (2026-11-23) – decisions taken 2026-11-22 (see "Decisions of 2026-11-22") (User, 2026-11-22: "a modal window with a chat with an LLM – Claude, Codex,
  Ollama selectable and settable in the settings – that generates the graph, i.e. the JSON; the
  LLM gets the MCP and information about the current possibilities, which edges there are, which
  agents or tools, so that it can generate the JSON very precisely, and save it")
- **Date:** 2026-11-22
- **Related:** ADR-0126 (studio; decision 13 runs in the studio process, 17 the MCP editor with the
  shared working copy and its 18 tools, 18 undo), F13.12 / `ahornblatt-builder-agent` (spec from a
  request with a repair loop, its prompt generated from the catalogs), ADR-0018 (node catalog),
  ADR-0080 (validation with JSON pointers).

## Context

The studio already has the parts: an MCP server whose tools read, edit, validate, save and run
specs on the shared working copy (every change visible live on the canvas and undoable), the node
catalog and the JSON schema as data (`/node-kinds`, `/schema`), the builder agent whose system
prompt is generated from the catalogs, API keys for the model providers and runs inside the studio
process. Today an external coding agent (Claude Code, Codex …) has to be connected to `/mcp` by
hand to use them.

## Decision (proposal)

1. **The assistant is a ahornblatt agent run by the studio** – dogfooding: a built-in spec
   (`studio-assistant`, a chat strategy) executed by the studio's run machinery, with the studio's
   MCP tools bound in-process (no network hop, no token), so it edits the shared working copy like
   any MCP client (origin `assistant`): changes appear live, each batch is one undo step, EVENTS
   lists them.
2. **Models:** provider and model chosen in the chat window and stored as the default in
   *Settings → Assistant* (per studio): `anthropic` (Claude), `openai` (GPT/Codex models) and
   `ollama` (local), through the providers and API keys the studio already has; the model list
   from `GET /discovery/models`.
3. **Context for precise JSON** (generated, never hand-written – same source as the builder agent's
   prompt): the spec format's JSON schema; every node kind and condition with description, ports
   (input/output types), parameter schema and example; the structural kinds (`subgraph`, `plan`,
   `goap`, `parallel`, `for_each`, `code`); edge and condition rules (which ports connect,
   `on_*` conditions and their transitions); built-in tool groups; the workspace's specs (local
   sub-agents), tool files, tool packages and MCP servers already referenced, A2A agents; the open
   spec with its current problems; proven patterns. A tool `describe_node_kind` lets the model ask
   for details instead of putting everything into the prompt.
4. **Loop:** the model edits through the tools, then calls `validate`; problems (with pointers) go
   back into the conversation until the spec is valid or the model gives up and says why. Saving
   only through the `save` tool after the user agreed in the chat, or the user's Save – never
   silently.
5. **Window:** a large modal (like the setup dialog; not closed by an outside click) opened from the
   header, the canvas context menu and the palette ("Ask the assistant…"): chat on the left,
   model select and context chips (which spec, which harness) on top, the canvas stays visible
   behind it (or the modal can be docked as a side panel – see open points). Each assistant edit is
   listed in the chat with *Undo*.
6. **Keys never go to the model**; the assistant's tools are the MCP editor tools only (no file
   system or shell outside them), run with the same limits as a run (budget, at most N steps).

## Decisions of 2026-11-22 (owner)

These win over the proposal above where they differ.

- **D1 – APIs:** Claude through the Anthropic API, Codex/GPT through the OpenAI API and Ollama
  locally, with the studio's keys; no local CLIs.
- **D2 – Live edits:** the assistant changes the shared working copy through the MCP tools; every
  batch is an undo step and listed in the chat with *Undo*.
- **D3 – Everything:** besides the open spec it may create and edit other specs (sub-agents), tool
  files with their code, skills, knowledge files and harnesses – through tools of the studio (add
  the MCP tools that are missing; file writes stay inside the workspace, refused for hidden and
  internal generated folders like `build/`). Saving and creating files is announced in the chat.
- **D4 – Chat history per workspace,** in the studio's data folder (like the pipeline history), never
  in the workspace; several conversations, the last one reopened.
- **D5 – A side panel** next to the canvas, opened and closed with a button in the header (and the
  palette command); the canvas stays visible and shows the changes live. No modal.

Stages: (1) backend – assistant run, generated context, missing tools, conversations API and store;
(2) frontend – the side panel, settings, model select, undo per edit.

## Open points (decided above – kept for the record)

1. **"Claude" and "Codex":** (a) the Anthropic and OpenAI **APIs** with the studio's keys
   (recommended – works inside the studio, one code path), or (b) the local **Claude Code / Codex
   CLIs** started by the studio and connected to `/mcp` (uses their subscriptions, but needs the
   CLIs installed and is harder to control and show in the chat).
2. **How changes land:** (a) live in the working copy, each step undoable (recommended – it is how
   MCP clients already work), or (b) the model proposes a full JSON and the user applies it after a
   diff view.
3. **Scope:** only the open spec, or may it also create new specs (sub-agents), tool files with
   code, and harnesses?
4. **Chat history:** kept per workspace (in the studio's data folder, like the pipeline history), or
   only for the open window?
5. **Modal or side panel:** a modal as asked, or a panel docked next to the canvas so the graph
   stays fully visible while it changes?

## Implementation notes: stage 1 (backend, 2026-11-22)

- **Context:** `assistant_context.rs` builds the system prompt per turn from data: the role and working rules, the builder agent's public constants (structure rules, structural kinds, tool-code rules, proven patterns), every node kind and condition of the palette on one line (`kind (input → output): description`; details through `describe_node_kind` / `describe_condition`), the built-in tool groups, the spec's JSON schema, the workspace inventory (specs with input and output type, tool files, tool packages and MCP servers the specs use, skills, knowledge files, harnesses) and the open spec with its current problems. About 44000 characters for the examples workspace.
- **Tools:** the studio's MCP tools in process as origin `assistant` (`Caller::assistant`), all but `run_spec` (a run may ask for approvals nobody sees in the chat). New, also on the MCP server: `read_file`, `write_harness`, `list_workspace`, `describe_node_kind`, `describe_condition`; `create_spec` writes a valid skeleton with a layout; `write_file`, `read_file`, `write_harness` and `create_spec` refuse the `build/` folder.
- **Turns:** one message = one hidden chat run (`Runs::start_assistant`) of a generated spec `studio_assistant` (the name must be snake_case, so not `studio-assistant`), 40 tool calls, the run budgets, `limits.max_steps: 400` (a graph stops after 50 node executions otherwise). The chat strategy does not stream: the final text comes as `answer`.
- **Conversations and settings:** `<config dir>/assistant/`; see the studio's `AGENTS.md` for the routes and events.
- **Not done in stage 1:** the side panel, the settings page, the header button and palette command (stage 2); streaming text deltas; resuming a turn after a restart of the studio.

## Implementation notes: review fixes (2026-11-22)

The review of stage 1 found gaps, closed in the backend:

- **Hidden folders and `build/`:** `create_spec`, `write_harness`, `write_file` and `read_file` refuse any path segment starting with `.` (`.github/x.json`, `.ahornblatt-studio/…`) for every caller, and `build` in any case (a case-insensitive disk).
- **The model's own rules:** for the assistant only, `write_file` refuses `ahornblatt.toml` and `ahornblatt.lock` at any depth in any case, and specs and layouts (those go through `create_spec` and the editing tools). External MCP clients are unchanged.
- **Consent is enforced (decision 4):** the assistant's `save_spec`, `write_harness` (it writes to disk and the publisher pushes to GitHub) and `write_file` over an existing file wait for the user. The turn emits `approval { approval_id, tool, path, label, replaces }` and waits; `POST …/turns/{turn_id}/approvals/{approval_id} { approve }` decides (the runs' mechanism: `Run::request_approval`, `Runs::decide`). A refusal is the tool's result; stopping the turn drops the pending ones, so nothing hangs. New files need no approval; `create_spec` refuses an existing file anyway.
- **Private data:** the generated turn spec (its prompt holds the open spec) and the conversation files are written with mode 0600 (folders 0700); workspace and conversation ids are validated as folder names. The model's own history (`llm/`) is written by the host's `FileChatHistoryStore`; see "Implementation notes: private history" below for the follow-up.
- The new route first shared its operation id and schema name with the runs' approval route, which silently replaced the runs' types in the generated client; both are distinct now (test).

## Implementation notes: stage 2 (frontend, 2026-11-22)

- **Docking:** the panel (`components/studio/AssistantPanel.tsx`) sits in the editor row between the canvas and the inspector, with a drag handle on its left edge; open state and width are in `layoutStore` and localStorage. Opened by the header button **Assistant** and the palette command *Assistant*; *Settings → Assistant…* (`AssistantDialog.tsx`) sets the studio-wide default provider and model and shows the key state with a link to *API keys…*.
- **State:** `store/assistantStore.ts` (conversations, the shown one, the live turn on one `EventSource` closed at `finished`, the per-message choice, *Make default*; reset on a workspace switch, the last conversation reopened); pure folding in `lib/assistant-view.ts` (events to chat items, undo availability, approval state, labels).
- **Undo:** the assistant's `ops` events now get an EVENTS line like an MCP client's (`assistant · <label>`, with the document version in `EditLine.version`). The chat's *Undo* finds the line of the same path and version and calls `undoLine`, so later changes rebase; without such a line (the page opened the document later) the button is disabled with the reason. The event's own inverse is never sent.
- **Approvals** show as a card with Approve and Refuse; for `write_harness` it says the project is pushed to GitHub. Text of the model is rendered as plain text (the repository has no markdown renderer).
- **Not done:** text deltas (the chat strategy does not stream). Reattaching to a running turn after a reload came later, see "reattach after reload" below.

## Implementation notes: approvals show the change (2026-11-22)

- The approval card must show what is approved. The `approval` event carries `before` (the file on disk, empty for a new file) and `after` (exactly the text the call writes: `write_file`'s content, the harness as `write_harness` pretty prints it, a spec as the save serializes it – the layout file is not part of the diff), or `not_shown` (`too large to show` over 256 KiB on either side, `not text`). The card still lets the user approve then.
- **Bound to what was shown:** the gate remembers the file's bytes (and, for `save_spec`, the working copy's version) at the request; after the approval it compares again and, if anything changed meanwhile, refuses with a tool result (`… changed after the user was asked … Ask again`) and writes nothing.
- **Card:** a unified line diff (`lib/line-diff.ts`, no dependency; LCS with a size guard), as text; "The content is not shown: <reason>" when `not_shown` is set.
- **Not stored:** the stored conversation keeps path, label and decision of an approval, not the texts; only the live event (and its replay while the turn runs) has them. The texts are not cut like `tool_call` arguments.

## Implementation notes: stored content (2026-11-22)

- The stored conversation keeps what the chat needs to show the past, not content. A rule by argument (`assistant_stored.rs`): in `tool_call` args scalars and strings up to 200 characters stay, longer strings and structures, and arguments named like content (`content`, `harness`, `code`, `text`, `body`, `source`, `data`, `spec`, `document`, `script`, `prompt`), become `[N characters not stored]`; a new tool is covered without being listed. Results of reading tools and long results become `ok, <path> [N characters not stored]`, failures keep their summary; `edit` events lose `inverse` (nothing reads it: Undo of a past turn goes through the EVENTS line, the chat shows the button disabled with the reason when there is none); approvals keep path, label and decision (as before). The live events are unchanged.
- Conversations stored earlier are redacted when loaded and the redacted form is written with the next append (no migration run); the rule is idempotent.
- Still stored: the user's texts, the assistant's answers, labels, paths, ids, validation problems, notices and errors. The model's own history in `llm/` is unchanged and by its nature contains tool arguments and results.

## Implementation notes: reattach after reload (2026-11-22)

- **Backend:** `GET …/conversations/{cid}` names the turn whose answer is not stored yet as `running { turn_id, started_at, provider, model }` (from memory, never in the file), and sets `interrupted: true` when the last message is the user's, no turn runs and none is starting (the studio restarted, or the answer could not be stored). A message is stored only once its turn has started, together with registering the turn under one hold of the lock (a refused start – run limit, budget, IO – leaves the conversation unchanged, so there is no window in which a stored message could be taken back; if storing fails after the start, the turn is stopped); `record()` marks the turn recorded also when it panics or the append fails (the failure is printed on stderr). One lock (`Assistant::consistent`) is held while a turn is registered, while its answer is stored and while a conversation is read with its running turn, so a reader sees the running turn without its answer or the answer without the running turn – never both, never neither. A turn between accepting the message and registering is "starting" (a set, also used to refuse a second message at once): not interrupted, not yet attachable. The events of a turn replay from `?from=0` as before and stay in memory for the last 50 turns.
- **Frontend:** opening a conversation (panel mount, workspace opened again) that names a running turn shows it as live (running state, Stop, Send disabled) and opens one `EventSource` with `?from=0`; events at or before the last seen id are skipped; the finished turn is added once, from the stream. Which source wins: the stored conversation holds the user's message (the stream does not carry it as an item), the stream holds the turn; when the answer is stored while the panel is attached the stored copy is not read again until the conversation is reopened. Races: the turn finishes between the GET and the stream – the stream replays up to `finished` and ends, same result; the turn is forgotten (404 / closed stream without an event) – the conversation is reloaded once and shows the stored answer or "interrupted"; a second failure for the same turn is an error line, no loop; a workspace switch closes the stream and drops a load that is still in flight. A decided approval replays with its `approval_decided` and is shown as decided; a pending one is answerable, in several tabs too (the decision arrives in the other tab as an event; deciding twice is `404 approval_not_found`). Undo of a replayed edit needs the EVENTS line of this page (the existing rule), else it is disabled with the reason.
- **Not covered:** a studio restart ends the turn (it is not resumed; the message shows as interrupted); the model's partial history of such a turn stays in `llm/`.

## Implementation notes: assistant feedback 2026-11-23

Observed with Ollama (qwen2.5-coder 14b), message "add a git tool" sent from the panel without a `spec_path`: the assistant added the built-in git group, the answer said "successfully added", but the owner saw nothing change on the canvas and the file on disk was unchanged.

- **Cause of "nothing visible".** Not a missing position or a key mismatch: a store test (`store/specStore.remote.test.ts`) shows that on the shown overview a remote `add_resource` is drawn (ELK completes the missing position), lit with the key `builtin:git`, and the view fits when it is outside. What was not covered: a change to a document the page does not show (another spec, a file tab, a panel without `spec_path`) and a change to a resource while the flow is shown – both were silent. The panel did not send the open spec on the Workspace tab and file tabs at all.
- **Changes.** `add_resource` without `position` writes one into the layout next to the agent, on no other node (the studio's `besideAgent`), so every client and a reload agree; `ChangeNotice` (`lib/change-notice.ts`, `store/changeNoticeStore.ts`) announces such changes with a button; the panel sends `activeSpecPath` (shown spec, last selected spec on the Workspace tab, none on a file tab).
- **Truthful end of a turn.** The panel shows "N unsaved change(s) in <spec>" with the studio's Save under the last answer (`unsavedChanges`); the system prompt says that changes stay unsaved until the user saves or approves `save_spec`, never to say "successfully added" without saying so, and to offer `save_spec`.
- **No invented values.** The prompt tells the model to ask for values only the user knows; an edit that writes a URL on `example.com`/`.org`/`.net` or of an owner `example`/`your…` produces a `notice` event "placeholder value at <pointer> (…), please replace" (`Note::Notice`).
- **Format check.** `use_token` is a real field of `builtin_tools.git` (`GitSpec`), and `GitSpec` is `deny_unknown_fields`, so unknown keys there are refused when the spec is parsed; the validation that accepted the assistant's edit was right. Not changed.

## Implementation notes: Workspace canvas stayed stale (2026-11-23)

Observed on the Workspace tab (frame of `test/agent.json`, nothing selected): the assistant added the built-in git group, the canvas did not show the node, F5 did.

- **Cause.** The canvas draws the working copies in the mirrors of `documentStore`. Closing a spec tab calls `forgetDocument`, which deleted the mirror although the Workspace canvas still drew the spec; an `ops` event for a path without a mirror only adds an EVENTS line, so `onDocumentChange` never fired and `workspaceCanvasStore.specs` stayed old until `load()` (F5) opened the document again. Not the cause (pinned by `store/workspaceCanvasStore.remote.test.ts`): a remote change with the spec shown, another spec shown or none shown redraws, and the node gets a place from `completeOverview`.
- **Fix.** `pinDocuments`: the open Workspace canvas pins the paths it draws, `forgetDocument` keeps their mirrors. The canvas lights up the nodes of a flash (`litNodeKeys`), as the spec canvas does. A flow node added by an MCP client is not drawn on this canvas (only overview resources are).
- **Panel.** On the Workspace tab with nothing selected the panel sends the spec of the frame when there is exactly one frame (`frameSpecs`), else none.
- **"N unsaved changes" stuck.** The line counted the turn's edits while the document was dirty; a position the page added after the user's Save made it dirty again. Now an edit counts only while its version is above the version of the last save (`documentSavedAt`, from `saved` events and `saveDocument`), so a layout-only change cannot bring the line back. Not changed: the position the page adds for a node without one still reaches the working copy only with the next change of the layout or with Save of the shown spec; this was not reproduced without a browser.

## Implementation notes: the real cause of the stale canvas (2026-11-23)

The store fix above (`pinDocuments`) did not help in the owner's browser. A browser test (headless Chromium, own studio in the container, the owner's case: one spec `agent.json` with `builtin_tools` `think` and one harness) found the cause outside the stores.

- **Evidence.** Served by the backend (static export), the edits of the assistant – through `/mcp` and a real turn with Claude Haiku ("füge ein git tool hinzu") – drew the node `builtin:git` live in every view (Workspace tab, Workspace tab after the spec tab was closed, Overview, Flow then Overview). Through `next dev` (the default of `scripts/studio.sh`), where `/api` is a rewrite to the backend, nothing changed until F5: the proxied `GET …/documents/events` came back with `content-encoding: gzip` and no event arrived within 8 s, while the backend sent it after a few ms. The dev server's compression held the small events back until its buffer filled; the turn's own stream ends with the turn, so the panel showed the answer while the document stream stayed silent.
- **Fix.** `next.config.ts` sets `compress: false` for the dev server (`next.config.test.ts`); a proxy in front of the studio must not compress or buffer `text/event-stream`. Checked by `E2E_ONLY=assistant-live` (static, and with `PAGE_BASE` through `next dev`: 5 failures before, none after).
## Implementation notes: private history (2026-11-22)

- The model's own history (`<config dir>/assistant/<workspace id>/llm/`) is now private like the other assistant files: `ahornblatt_host::memory::FileChatHistoryStore::private(dir)` writes files with mode 0600 in folders with mode 0700, creates the temporary file of the atomic write with mode 0600 (never readable by others, no chmod afterwards) and tightens files and folders below `dir` that exist with wider modes when the store is opened (the studio opens one per turn). `FileChatHistoryStore::new` – used by the CLI, `spec serve`, the server and the runs' `.ahornblatt/conversations` – is unchanged (opt-in), so the public distribution behaves as before. Unix only (`cfg(unix)`).
- Everything below `assistant/` is written by `AssistantStore` (conversation files, `settings.json`, `turns/`) through `write_private` or the private history store; no other writer remains.

## Implementation notes: unreadable files at the approval (2026-11-22)

- The gate read the file with `std::fs::read(..).ok()`, so an existing file that could not be read (no permission, a folder, an I/O error) looked like an empty one in the approval card, and the check after the answer compared `None == None`. Now only `NotFound` means "no file". For `write_file`, `write_harness` and `save_spec` any other error refuses the call before anything is asked: a tool result naming the path and the reason, no `approval` event, nothing written.
- A symbolic link counts as an existing entry: a dangling link or a link loop is refused the same way (the write would replace the link, so it is not "a new file"); `write_atomic` renames over the link and never writes through it, and `check_inside` already refuses links that lead out of the workspace.
- After the answer a read error other than `NotFound` counts as "changed", like a file that was deleted or created meanwhile (all refused with the "changed … Ask again" result).
- `save_spec` cannot reach the unreadable case at the gate: opening the working copy reads the file first and fails earlier; only the check after the answer applies there.

## Implementation notes: markdown answers (2026-11-23)

- The panel renders the model's answer with `react-markdown` and `remark-gfm` (`components/studio/Markdown.tsx`): no raw HTML (shown as text, no `rehype-raw`), links only http, https and mailto (`safeLink` in `lib/markdown-policy.ts`) opening in a new tab with `rel="noopener noreferrer"`, images never loaded (the alt text shows), code blocks plain monospace with a copy button; the user's own messages, tool results and approvals stay plain text.

## Implementation notes: model nodes and code (2026-11-24)

- The system prompt sends judgement, writing, reviewing, summarising and classifying to model nodes (`llm_request`) and allows code only for deterministic data work, announced in the proposal with its `wasm32-unknown-unknown` requirement.
- An editing tool whose ops write code (a node of kind `code`, `on_code`, `code`, `code_file`, `tool_files` or `tools_dir`) sends a `notice` and adds a `notice` field to its result, so the model repeats it; the change is not blocked. The notice says the code is compiled to WebAssembly and, when the toolchain lacks the target (probe: `ahornblatt_toolbuild::target_installed_in` for `RUSTC` or the first `rustc` in the studio's PATH), carries `MISSING_TARGET_HINT` with the `rustup target add` command. A positive probe is remembered in the app state, a missing target is probed again with the next code edit.
