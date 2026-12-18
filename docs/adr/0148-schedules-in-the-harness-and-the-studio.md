# ADR-0148: Schedules in the harness file and in ahornblatt studio

- **Status:** Accepted (owner, 2026-12-11: Q1–Q7)
- **Date:** 2026-12-11
- **Related:** ADR-0111 (grants, `schedule add`), ADR-0128 (harness), ADR-0131 (deployment setup), ADR-0140 (light mode, decision 5), ADR-0147 (assistant agent)

## Context
A schedule is a Kubernetes CronJob that calls a deployed agent with a fixed input (`ahornblatt-k8-ops schedule add | list | run-now | remove`). It exists only in the cluster, needs a person's grant, and the studio cannot show or change it.

## Decision
- **Q1 – the harness file holds the schedules.** `<name>.harness.json` gets `schedules: [{ name, cron, time_zone?, input, grant?, suspend? }]`. The file is the source of truth; the cluster is made to match it. It is versioned, so `input` holds no secrets.
- **Q2 – in expert mode a schedule is a node on the workspace canvas** with an edge to its agent. It is not part of the spec graph: it starts a run and is no step of one.
- **Q3 – with and without a grant.** Without `grant` the run acts for no person: the CronJob calls the agent with the schedule's own SPIFFE ID, which is a caller of the agent, and sends no `Ahornblatt-Grant`. It needs no identity service. Tools that need a person's rights are refused as for any caller without one. With `grant` nothing changes.
- **Q4 – light mode: chat and card.** The agent card shows the schedules with presets such as "every day at 06:00"; the assistant gets tools to list, set, run and delete them. Every change and every run waits for an approval.

### Applying
- Schedules made from a harness are labelled with it. Applying creates, updates and removes exactly those; schedules made by hand with the CLI stay untouched and are listed as such.
- *Run now* starts a Job from the CronJob and therefore needs a deployed schedule.
- The studio's service account additionally needs rights on `cronjobs`.

## Further decisions
- **Q5 – a change takes effect at once** (*Apply*, without a build); a deploy applies the schedules too.
- **Q6 – pausing an agent suspends its schedules**; resuming restores them.
- **Q7 – the CLI image of the CronJob is a setting** of the deployment setup, with the image of the studio's release as default.

## Grants in the studio
A schedule with a grant first takes the ID of an existing grant (`ahornblatt identity grant create`). Creating a grant for the signed-in person in the studio is not part of the stages below.

## Stages
1. Harness model and validation; `ahornblatt-k8-ops` applies the schedules, `grant` optional (F14.73, core).
2. Studio backend and expert mode: API, rights, node and inspector (F14.44).
3. Light mode and assistant tools (F14.74).

## Implementation notes: stage 1
- `ahornblatt-k8-ops schedule apply --harness <file> --image <cli image>` and `agent deploy --harness … --schedule-image <cli image>` apply. The CronJobs carry `ahornblatt.io/harness=<agent's cluster name>`.
- The CronJob has the schedule's name, so a name is unique in the cluster; a clash is refused before any write. `schedule add` does not take over a harness's schedule.
- The harness checks the form of `time_zone`; whether the zone exists is checked by `ahornblatt-agent-deploy` before writing (the domain takes no time zone data).
- Pausing (Q6) is done by the studio's scaling and is not part of this stage.

## Consequences
- A schedule is reviewable and survives a rebuild of the cluster.
- A run without a grant is a call with no person behind it; whoever may edit the harness and deploy may make the agent run unattended.
- A scheduled run costs model tokens without anyone watching; the approval shows the cost estimate where there is one.
- The unused `cron` node code left in the studio frontend is replaced.

## Implementation notes: stage 2
- The apply logic moved to `ahornblatt-cluster-setup` (module `schedules`), used by `ahornblatt-k8-ops` and the studio.
- **Image (Q7):** `[harness] schedule_image`. The default `ghcr.io/agentsw0rk/ahornblatt:<version>` applies only to a released version (the public repository's image workflow publishes it); a version with a suffix such as `-dev` has none and the setting is required. The studio sets no pull secret.
- **Cluster rights:** new in the studio's `ClusterRole` is `batch/cronjobs` (get, list, create, patch, delete); Jobs and the other objects were granted already.
- **Pause (Q6):** pausing suspends the CronJobs made from the harness before the agent is scaled down; resuming writes `suspend` as the file says. Every apply compares `suspend` with the live object, since the hash annotation alone would not put it back. An apply while paused writes suspended.
- **Undeploy and remove:** undeploy deletes the schedules made from the harness and keeps hand-made ones; remove deletes every schedule that calls the agent. Both for the studio and `ahornblatt-k8-ops`.
- **Deploy (Q5)** applies after a successful rollout; a failure is a warning of the deploy, not its failure.
- The time of the next run is not shown: it is not in the CronJob and is not computed.
- The assistant's file tools only write the harness file; the approvals of the tools that write a harness or can make it take effect (write, deploy, resume, roll back) name what then runs on its own. Tools for schedules are stage 3 (below).


## Implementation notes: stage 3
- **Assistant tools (light mode only, `mcp_tools/schedules.rs`, offered through the studio's MCP tool server like the other light tools):** `list_schedules` (reads: the file's entries with `applied`, last run, whom a run acts for, the paused state; no approval), `set_schedule {name, cron, input, time_zone?, grant?, suspend?}` (creates or replaces by name), `delete_schedule {name}` and `run_schedule {name}`. All name the agent of the conversation unless `agent` names another harness. They reuse the stage 2 backend: `set` and `delete` write the harness file through the same store function as `write_harness` and then call `schedules_api::apply_schedules` for a deployed agent; `run` calls `schedules_api::run_schedule`; the list calls `harness_view`.
- **Approval (kind `schedule`, card label *Schedule*):** the title is *Run "X" every day at 06:00 (Europe/Berlin)* / *Change the schedule ...* / *Stop the schedule ...* / *Run the schedule ... now*. The effects say what each run asks and, unless the schedule is saved suspended or the agent is paused, that it **runs on its own, without a person watching**, and for whom: without a grant *and acts for nobody: tools that need a person's rights are refused*, with a grant *on behalf of the person who created the grant <id>*. The line under it is the cost: *Every run costs model tokens, with nobody watching · about ... per run* or *cost per run not known yet*. The effects also say whether it takes effect at once (the agent is deployed) or is only saved and starts with the deploy (not deployed, or no cluster).
- **Refused before asking:** an invalid entry (the harness rules, the time zones), a name another agent of the workspace uses (names are the CronJobs' names), no CLI image for a deployed agent, a schedule that does not exist, and *run now* for a schedule the cluster does not have or for a paused agent. The approval covers the harness file as shown (`check_unchanged`).
- **Decisions where the ADR was open (conservative):** a change applies at once only for a deployed agent, otherwise it is saved only (the file stays the truth); a failed apply after the write is reported to the model as *saved, not applied* with the reason (the entry stays in the file, as in expert mode); the assistant takes a `grant` only as an ID the user gave it and the card's form has the same optional field, no grant is ever created; no chat card for the list (the assistant answers in words, the agent card is the list); *Run now* and *Delete* on the card ask with a confirmation naming the effect, so the card has the same approval as the chat; the card form offers only presets (a cron expression is for the expert mode or the assistant).
- **Card:** `components/light/AgentSchedules.tsx` in the selected `AgentCard`, over `store/scheduleStore.ts` (the same store as the expert inspector: write the file, apply, run, delete) and the pure `lib/schedules.ts` (`addQuestion`, `runNowQuestion`, `deleteQuestion`, `runsFor`, `suggestName`, `PRESETS`).
