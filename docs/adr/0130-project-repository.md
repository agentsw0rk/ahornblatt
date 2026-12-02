# ADR-0130: The project repository – generated harness projects pushed to GitHub on every change

- **Status:** Accepted (2026-11-23; User, 2026-11-19: "push the build folder as a project to a GitHub repository,
  with a token and the repository given – every change to an agent should be pushed; think about
  several agents in one project"; decisions P1–P4 of the same day)
- **Date:** 2026-11-19
- **Changes:** ADR-0128 decision 3 (the projects in `build/` are no longer versioned with the
  workspace, but in a repository of their own), ADR-0129 B2 (Kaniko clones that repository, not the
  workspace's).
- **Related:** ADR-0128 (harnesses), ADR-0129 (building in the cluster), ADR-0126 (studio;
  part 2b: GitHub workspaces).

## Context
A harness is one agent tree and one project (ADR-0128 H2): its root spec and its local
sub-agents are generated into `build/<name>/`; independent agents are separate harnesses. ADR-0129
built from the workspace's own repository, which needed the generated code committed next to the
specs and every push done by hand. The owner wants the generated projects in a repository of their
own on GitHub, kept current with every change.

## Decision
1. **One project repository per workspace, one folder per harness (P1).** `build/` of the workspace
   is a clone of the project repository; the project of harness `<name>` is its folder `<name>/`
   (as before `build/<name>/`). A commit touches the folder of one harness only, so the history of
   each agent can be read per folder and a CI or GitOps tool can react per folder. Sub-agents are
   not separate projects: they are generated into the folder of their harness.
2. **Every change is pushed (P2).** When a spec or a harness file is saved in the studio, the studio
   finds the harnesses it belongs to – the harness itself, or every valid harness whose agent tree
   contains the spec as root or local sub-agent –, generates their projects again, commits each
   changed folder (`<name>: regenerated from <root spec>`, the saved file named) and pushes. A
   project whose files did not change gives no commit. Removing a harness file removes its folder
   in a commit. The work runs per workspace one after another in the background; a save never
   waits for it and never fails because of it. The System tab shows per harness the last pushed
   commit, "pushing…", or why it failed (generation error, push refused).
3. **Repository per workspace, token per studio (P3).** The workspace's settings hold the repository
   (`owner/name` on GitHub; the field also takes a pasted GitHub address, which is stored as `owner/name`, owner's decision 2026-11-19) and the branch (default `main`) – no secret, in
   `.ahornblatt-studio/workspace.json`. The studio holds one GitHub token (*our choice:* the git token
   of ADR-0129's Kubernetes dialog becomes the studio's GitHub token, mode 0600; owner's decision
   2026-11-19: only the token is entered – git over https needs no user name; the studio asks GitHub
   whose it is, `GET /user`, and stores `login`, `name` and `id` with it): it pushes (it needs write access to the repository's contents) and Kaniko clones with
   it. The token is set in the studio's GitHub dialog together with the project repository (owner's
   decision 2026-11-19), routes `/api/v1/github/token`; the Kubernetes dialog only says whether it
   is set.
4. **Creating the repository on request (P4).** If the repository does not exist, the settings offer
   *Create repository* (private, through the GitHub API with the token); then the studio clones it
   into `build/`. An existing `build/` that is no clone is turned into one (git init, `origin`, the
   branch fetched) and its content is committed with the first push.
5. **The workspace's own repository** (*our choice*): if the workspace is a git checkout, the studio
   adds `/build/` to its `.gitignore` when the project repository is set up, and says so.
6. **Building (ADR-0129) is unchanged in shape:** `build_source(build/<name>)` finds `build/.git`, so
   Kaniko clones the project repository at the pushed commit and builds `<name>/`.
7. **Layers.** Cloning, committing a folder and pushing over https with a token live in
   `ahornblatt-git` (libgit2); creating a GitHub repository is a small HTTP call in the studio.

## Open points
- A command line counterpart (`ahornblatt harness publish`) for working without the studio.
- Changes made outside the studio (an editor, a coding agent through MCP that saves through the
  studio counts as the studio) are pushed only at the next save in the studio.
- A push refused because the remote moved on (someone else pushed): rebase or stop with the message.

## Implementation notes (decision 2)
- `Publisher` (`crates/apps/ahornblatt-studio/src/publish.rs`) holds one queue and one background
  task per workspace; a harness queued twice is one job. A job is skipped (state `idle`) unless
  `build/` is a clone of the project repository. Generation, commit and push use the same code as
  `harness generate` (`ahornblatt_host::project::generate_harness`) and `ahornblatt-git`
  (`commit_folder`, `push`), so a commit touches `build/<name>/` only.
- Triggers are every save the studio knows: the document `:save`, `PUT /specs`, `PUT /harnesses`,
  `PUT /files` and the MCP tools that save or write. A harness is affected if the saved file is its
  harness file, its root spec, or a node of its agent tree (read phase only, no network). Tool
  source files (not `.json`) do not trigger; they are published with the next spec save.
- A deleted harness file removes `build/<name>/` in a commit `<name>: removed`; the name is read
  before the delete, else the last published one is used.
- Commit author: the name (else the login) of the GitHub user the token belongs to and `<id>+<login>@users.noreply.github.com` (`<login>@…` for a token stored before the account was read), else
  `ahornblatt studio <studio@ahornblatt.invalid>`. Messages: `<name>: regenerated from <root spec>`
  (the root spec of the harness, relative to the workspace, not the saved file).
- `GET /workspaces/{id}/project-repository/status` and the document event `published` carry
  `idle|queued|publishing|published|unchanged|failed` with the last commit and the error (token
  masked). The state is kept in memory only: after a restart every harness is `idle` until its
  next save.
- **Quiet time (owner's decision 2026-11-21, with the studio's autosave, ADR-0126 decision 21).** The
  studio saves a harness form about 1 s after the last edit, so a save is no longer a deliberate
  act. A queued publication therefore waits until its harness has been left alone for
  `PUBLISH_QUIET` (5 s; `StudioConfig::with_publish_quiet`): every further save of the harness
  (its file, its root spec or a spec of its tree) moves the due time on, so the latest state is
  published once – a pause in typing makes one commit about 1 s + 5 s after the last keystroke,
  not one per save. Only queued `Publish` tasks wait; `k8s/` writes and removals do not. A harness
  queued twice is still one job. `POST …/harnesses/{path}:generate` (the pipeline's *Generate
  project*) makes the publication due at once (`Publisher::publish_now`), because a build needs
  the committed and pushed project; the `queued` state in the status covers the waiting time.
- Open: a push refused because the remote moved on is a `failed` state with the server's message
  (no rebase); the queue does not retry.

**Note (2026-11-23): the last publication survives a restart.** The status used to come from the
publisher's in-memory queues, so after a studio restart every harness was `idle` ("not published
yet"). Every terminal state (`published`, `unchanged`, `failed`) is now also written to the harness's
history (`<config dir>/history/…`, ADR-0129; field `publication`, atomic, errors already without the token) and
read lazily when the status is asked or the harness is published again, so the last commit also stays
through a failure after a restart. A harness with no record but a local clone of the project
repository shows the last commit that touched its folder (`from_repository`, local read only, last 500
commits, no fetch); without a clone it stays `idle`.

**Note (2026-11-28): switching `build/` to another repository.** After the project repository of a
workspace was changed, `build/` stayed a clone of the old one and `:setup` refused
(`409 project_repository_mismatch`). The refusal now carries `hint: "switch"` and the studio offers
`POST …/project-repository:switch`: it deletes `build/` and clones the new repository exactly as
`:setup` does (same branch, token, `.gitignore` line). *Our choices:* (1) nothing is ever deleted
that is not in the old repository: `ahornblatt_git::local_work` finds uncommitted changes (untracked
files included, ignored ones not) and commits not on `origin/<branch>` (all of them without that
ref), and any of it is `409 project_repository_unpushed` naming the commits and files – the owner
pushes or discards it first; (2) it waits (`409 busy`) while a publication of the workspace is
queued or running or a build runs; (3) the recorded publications (in memory and in the harness
histories) refer to commits of the old repository, so they are reset to "not published" and the
answer says how many (`publications_reset`); the generated projects are not in the new repository,
so every harness needs *Generate project* (which publishes) again; (4) a symbolic link as `build/`
is removed, never what it points to.

**Note (2026-11-29): moving to another repository is one step; the switch of 2026-11-28 is
replaced.** The owner's decision: changing the project repository of a workspace is not a conflict
to resolve but one easy step, because `build/` is derived output and the specs are the source of
truth. Saving a repository whose address differs from `build/`'s `origin` (`PUT`, or `:setup` on
the mismatch) therefore moves the projects: (1) *Checked first, nothing touched:* it refuses only
while a publication, build or move runs (`409 busy`, retry later) or when the new repository is not
reachable and writable with the token (`502`; `check_remote_writable` connects for a push, so a
read-only token or a missing repository shows now, not after `build/` is gone). (2) *Local work is
never lost and never asked about:* commits not on `origin/<branch>` and uncommitted or untracked
files are put on a commit "ahornblatt: backup of uncommitted changes" and pushed to the branch
`ahornblatt/backup-<UTC date-time>` of the OLD repository; if that push fails, they are written as a git
bundle to `<config dir>/history/<workspace>/backups/<timestamp>.bundle` (outside the workspace; the
studio image has no `git` program and libgit2 has no bundle API, so the bundle is written with
libgit2's pack builder – restore with `git fetch <file> refs/heads/*:refs/heads/*`); only if both
fail the move stops with `build/` untouched. (3) `build/` is removed, the new repository cloned as
`:setup` does, the recorded publications reset, and every harness is generated and published to the
new repository at once (`publish_now`), so nothing is left for the owner to do. Progress goes out as
the document event `repository_move` plus the `published` events. The route
`POST …:switch`, the hint `switch`, the refusal `project_repository_unpushed` and the button of the
note above are removed. `:create` may name the repository about to replace the workspace's, because
saving it needs it to exist.

**Note (2026-11-30): the old repository stays ours.** A move changes the owner marks the studio writes (`<repository>#<harness path>`), so agents deployed before it named the old repository and were refused. The workspace now remembers the repositories it moved away from (previous repositories, also when the setting changes without a clone to move) and treats agents they own as its own; see ADR-0128, note 2026-11-30.

**Note (2026-11-29): failed publications are visible and retried.** A push without a token (or with
a revoked one) failed with a bare "authentication failed (HTTP 401)" that only the harness badge's
tooltip showed – and the commit that had been made stayed local, so the next attempt found "no
change", ended `unchanged` and never pushed it. Now the error says what to do (no GitHub token /
GitHub refused the token), the studio shows failed publications with the reason and a *Retry*
(`POST …:retry`) in its status bar, a push also sends commits left over from an earlier attempt, and
a new GitHub token (saved in the dialog, or the Secret's file changed in cluster mode) retries the
failed publications of every workspace once by itself.

## Consequences
- Every save may build tool code (generation resolves the agent tree) and pushes a commit: the
  project repository's history is fine-grained.
- The workspace repository no longer carries generated code; the project repository carries only
  generated code (with `GENERATED.md` in every folder).
- The GitHub token can write to the project repository; it is stored like the API keys and never
  shown again.
