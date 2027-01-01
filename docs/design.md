# Design notes

Reasons behind rules in the code that names alone do not carry.

## Database

- Schema v3 added the `tools` table and cleared the stored file offsets once, so old logs are read again for tool calls. Calls are upserted, so rows are not counted twice.
- Schema v4 stores the input of each tool call and the reason it failed.
- Schema v5 adds `calls(session)` and `spent(key, day)` indexes, tracks inbox byte offsets in `files`, and skips schema DDL once the version is current.
- Schema v6 adds `hw` (one row per minute, kept 90 days) and `hwapp` (per app and minute, kept 8 days).
- Schema v10 adds `conn` (one row per connection and hour, kept 60 days) and `prompts`, and the full text and end time of each tool call (text kept 30 days). It clears the offsets of the agent logs once, so old commands are read again.
- One `calls` row holds ts, source, project, model, inp, out, cread, cw5, cw1, kind and `cost_override`.

## Claude Code logs

- A log file can vanish or become unreadable between listing and reading; it is skipped for that scan.
- A line without a trailing newline is still being written and is read again on the next scan.
- Streaming repeats a message id; the row with the most output tokens is kept.
- A call that reports its own cost uses it instead of the price list.
- Hourly token columns are Claude plan, and everything else.
- Without a Claude plan login, Claude Code is billed per token, so its usage counts as spend.
- A tool error arrives later as a `tool_result` with `is_error=true`, matched to the call by `tool_use` id.
- An error of just "Exit code N" gets the first line of output after it appended.
- MCP tool names `mcp__server__tool` are shown as `server:tool`.

## Antigravity logs

- Transcripts live under `~/.gemini/antigravity-cli/brain/<id>/.system_generated/logs/transcript.jsonl` and `~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl`, scanned incrementally by byte offset in `files`.
- Workspace paths come from `conversation_summaries.db` (opened read-only) with `history.jsonl` as fallback; child conversations inherit their parent's workspace when their own URI list is empty.
- Tool calls in a `PLANNER_RESPONSE` at `step_index` S map to result steps at S+1, S+2, ..., so failures in later `GENERIC` steps update the matching tool row without cross-scan state.
- Antigravity calls are stored with `source='antigravity'` and `kind='antigravity_sub'`, counted in tokens, projects, models, sessions and autonomous run lengths (`pace`).
- Antigravity quota comes from `agy usage --json` (resolved in `~/.local/bin`, `~/.gemini/antigravity-cli/bin`, Homebrew and `PATH`), cached for 3 minutes in `agy_limits.json` with a 5-minute failure backoff and stale fallback. The app shows every plan limit as percent used, so the remaining values from `agy` are converted.

## Project names

- A folder rule in `aliases.json` (a key starting with `/` or `~/`) covers everything under that folder; otherwise the last folder name is used.
- In repository mode the name is the nearest folder above the working directory with a `.git`. A folder outside any repository that holds repositories is a workspace, named `<folder> (workspace)`.

## Plan limits

- The usage endpoint rate-limits with 429. Live limits are cached for 5 minutes, and after a failed request the next attempt waits 5 minutes, so refreshes do not keep the limit active.
- On failure the last live copy is shown, then the copy Claude Code keeps in `~/.claude.json`, both marked stale.
- A window whose `resets_at` has passed describes a finished period, so it is removed.
- The Keychain is asked at most once a day, so a missing item (API-key users) or a refused prompt is not asked again on every refresh.

## Network

- `nettop` prints `name.pid`. The Claude Code binary is named after its version, for example `2.1.319`.
- Bytes come from a feed: the app runs `AIMon --feed`, which prints each connection's counters when it opens, every second and when it closes, into `aimon watch --feed`. Sampling once per second missed up to a quarter of a fast 100 MB download, because the last bytes and the close fell between two samples.
- The first batch after a start is the baseline, so connections that were already open do not count their earlier bytes again.
- The feed and the `nettop` fallback name connections differently, so each starts from its own saved counters. Mixed, every open connection would count again from zero.
- A connection is linked to a command in this order: the process tree up to a Claude session plus an argument found in the command's text, the same tree plus a command that was still running and names the program, the command's text and time alone (`sure = 0`), and for a process that ended before it could be looked up, the only command running at that moment that names the program. With two candidates it stays unlinked.
- A command reaches the session log after it starts, so a link is retried for 2 minutes.
- macOS does not expose domain names without root. A name comes from the web address in the process arguments or command, when there is exactly one, and otherwise from reverse DNS, cached, a few new lookups per run.
- Hostnames of services the AI tools use are resolved forward every 6 hours, so their IPs get a real name.
- A recognised host belongs to a well-known provider or CDN. Recognised does not mean safe: a CDN hosts anyone's content.

## Hardware

- The app samples in process every 5 seconds and hands one finished minute to `aimon hardware add`, so no helper process stays running.
- GPU busy time is a poor sign of heat, because an idle GPU runs at a low clock: a browser at 37% busy drew 1 W where a language model drew about 20 W. Each 5-second slice of GPU energy is therefore split by GPU time inside that slice.
- The `Energy Model` counters for the CPU stopped updating without a private entitlement in macOS 27, while `GPU Energy` still counts. CPU energy comes from `proc_pid_rusage` per process.
- Processes of other users cannot be read, so their CPU energy is part of "Memory chips, screen and system".
- An app is named as the cause of a fan period when it used at least half of the energy traced to apps from 3 minutes before the start to the end, because the fan follows heat with a delay. The base is traced energy, not all energy: during a language model reply most of the added power falls outside the GPU counter, and the model server reached 22% of all energy but 85% of the traced part.
- oMLX does not record which app sent a request, so a fan period names oMLX and the model that was busiest in those hours.
- Sensors named `tcal` are fixed calibration values; the chip temperature is the mean of the `tdie` sensors.
- The screenshot mode samples but does not record, so it cannot overwrite a minute of the running app.

## Projects and Use

- A program started outside launchd (opened from Finder after a clean quit) counts as running.
- `USE_GAP` is the number of seconds between two recorded uses of a key; the row count is the weight of a project's use.
- Foreground time is added every 15 seconds while a project's app is frontmost and the keyboard or mouse was used in the last two minutes.
- Use bars follow foreground time once any has been recorded, and opens before that. Shades use a square root, so small counts stay visible.
- App bundles are looked up in `/Applications`, `~/Applications` and up to three levels inside each repository.

## Menu bar app

- A second copy exits at launch with code 0, since it would add another menu bar item and repeat the log scanning. The LaunchAgent restarts the app only after a failure.
- The window gives the app a Dock icon, so Quit from the Dock or the app switcher only closes the window; the LaunchAgent would not restart a clean exit. The power button and a Quit with a reason (logout, restart, shutdown) still quit.
- A menu bar app gets no activation event, so opening the popover counts as a use of aimon.
- With plan limits off or no Claude plan found, the menu bar shows spend (or tokens) instead of an empty ring.
- Refreshes do not overlap and core commands run one after another, because each run scans logs and writes the same database.
- `aimon usage` runs git and Spotlight per project, so it is read at most every five minutes.
- Each plan has two rings around its letter in the menu bar and the popover: the week outside, the 5-hour limit inside. The positions never change, so a ring always measures the same limit. Each ring is green, orange from 60% and red from 85%, with a darker green on a light menu bar, and its ends are flat because round ends hide most of a small gap.
- `--png` draws the real view in an off-screen window, because SwiftUI's `ImageRenderer` leaves `ScrollView` and `Picker` blank.

## Command line

- A closed stdout (`aimon ... | head`) exits quietly instead of printing a panic. Other panics and broken sockets keep the default behaviour.
