# Menu bar and window

The menu bar popover is the glance: two rings for each plan that is on (Claude plan, Antigravity), the outer for weekly use and the inner for the 5-hour limit, a row with API spend today, power, memory and free SSD space, the live stack of running apps and services, the three projects agents used most today, and cards for things to act on. A card appears for a stopped LaunchAgent, a plan limit at 85% or more, a security finding, a Mac slowed by heat, full memory, or less than 50 GB free on the SSD. A click on a card opens the window at the page and project that shows it. A plan limit card can be dismissed until that limit resets, and a dependency card until its findings change; a count of dismissed cards with Show brings them back. Stopped services, secrets and malicious packages cannot be dismissed. The Overview page shows the same cards and shares the dismissals, and a dismissed card no longer counts in the sidebar badge.

The window holds the history and the detail. It is dark, with a sidebar, and shows a Dock icon while open. Each number lives on one page; Overview's figures link to theirs.

## Overview

![The Overview page](overview-dark.png)

Two rings for each plan that is on (week outside, 5-hour limit inside), API spend this month, tokens in 7 days and failed tool calls in 24 hours, each a link to its page. Below, a live stack strip showing running local services, apps and model servers, the attention cards and two cards for the last 8 weeks, from `aimon pace`:

- Agent works alone: the 90th percentile of run length, the time from a prompt to the agent's last reply before the next prompt, read from Claude Code and Antigravity session logs.
- Projects kept alive: repositories with commits on 5 or more days in the last 28.

## Live Apps

![The Live Apps page](apps-dark.png)

A live topology map and card grid of every local dev app, LaunchAgent service, listening dev server and local model server, updated every 5 seconds while the window or popover is open via `aimon services`. A program that listens on several ports gets one card per port that names itself in `/api/manifest`; its other ports share one card, named after its LaunchAgent. Cards carry loopback HTTP health latencies, dependency lines between apps, services and models, and one-click actions to open URLs, focus apps or jump to the log in Explorer. A port counts as healthy when it answers with status 200 to 399, or with 407: a proxy that asks for a password is running.

Local model servers come from the `model_servers` map in aimon's own `config.json`, a name and a port each: `{"model_servers": {"oMLX": 8010}}`. Each is asked for its models at `/v1/models`. Without the map, none are shown.

## Hardware

![The Hardware page](hardware-dark.png)

One sentence says whether the fan is on and which app caused it. Six tiles below show power, GPU, CPU, memory, SSD and battery; the selected tile sets the chart and the list of apps, for 1 hour, 24 hours or 7 days. The heat chart splits the Mac's power into GPU, apps on the CPU, and the rest, and shades the times the fan ran. A click on a fan period limits the app list to that period and the 3 minutes before it. A gap in a chart is time when aimon was not running or the Mac slept.

`aimon hardware [HOURS]` or `aimon hardware FROM TO` (Unix seconds) prints the same history as JSON.

## Projects

![The Projects page](projects-dark.png)

Every repository of a Backtrail thread that is not dropped, plus every other git repository at the top of the workspace. Without Backtrail, the workspace is the folder set with `aimon config workspace <folder>` and every git repository at its top level is listed. Repositories are grouped as in development, built, and parked and other. A card shows the repository's commit days in the last 28 as a strip (orange below 5 days), its running service and port, push state, time in its app in the last 7 days and a shield for a security finding. A click opens one panel under the group: commit days, time in its app, services, git state, stopped agents, the security finding, and bar charts of commits and app time (or app opens) per day for up to a year.

Data sources:

- `config.json` and `backtrail.db` (read-only) in `~/Library/Application Support/Backtrail`. The `repos` map gives each repository's folder and thread; the thread state comes from the database.
- Without Backtrail, `workspace` in aimon's own `config.json`. A repository with a commit in the last 28 days is in development; the rest are parked and other.
- A LaunchAgent in `~/Library/LaunchAgents` belongs to a repository when its working directory or program is inside it. Agents with `KeepAlive` are counted; scheduled agents are idle most of the time.
- A listening port belongs to a repository when the working directory of its process is inside it. Processes of other users are not visible.
- Time in an app is stored in the `uses` and `spent` tables, at most once per project per 10 minutes, when an app bundle that belongs to the project becomes the active app, when the popover opens (for aimon itself), or when a tool runs `aimon use <repository folder|thread name> [--via web|cli]`. A bundle belongs to a project when it is inside the repository, when its name matches the repository folder, or when the `apps` map in `config.json` names it (`{"apps": {"Demo.app": "demo/demo-app"}}`).

## Spend

Claude plan limits and Antigravity usage side by side, API spend per day with earlier months, tokens per day over 14 days, 90 days or a year, the 7-day split by model, and tokens and estimated API cost per project for 7 days: the top 6, then the rest on request. A click on a project shows its tokens per day. Local models are counted as tokens.

## Explorer

One timeline of connections, tool calls, model calls, prompts and service logs, for 1 hour, 24 hours, 7 days or 30 days. A drag on the chart narrows the time. The search field looks in full commands, prompts, addresses, failures and log lines. A click on a row opens it in the panel on the right, which stays in place while the list scrolls.

- Everything: each program as a band, sized by the bytes it received (blue) and sent (white), with its destinations. A click lists every address with port, bytes and times, and the program's connections below the chart. Programs without a recorded size come last, and agent runs in temporary folders count as one program. The agent sessions of the time follow; a click opens a session as steps with bars for when each ran and for how long.
- A connection shows its address, bytes, and the command and prompt that started it. A link found by the command's text and time, instead of the process tree, says so.
- A tool call shows the full command, the full web addresses in it, the connections it opened, and its result, read from the session log while that exists.
- Failed: failed tool calls and log errors, grouped by cause.
- Service logs: see below.

Bytes per address exist from the first run of this version on. Older days have totals per program, and the addresses seen without a size. The daily totals recorded before 1 January 2027 can be too high.

An address without a name shows its IP and the company that owns the range when it is known. The name comes from the web address in the program's own command, from reverse DNS, or from a program that reports it. Full web addresses are visible only for commands; the content of an encrypted connection is not read.

`aimon explore`, `aimon session ID` and `aimon event ID` print the same as JSON.

### Service logs

Every LaunchAgent in `~/Library/LaunchAgents` that writes a log, as a tile: running, on a schedule or by hand, or stopped or failed, with its errors in the last 24 hours (consecutive error lines count once) and when it last wrote. A click shows the last 300 lines with a time for each, lines older than 24 hours dimmed, error lines marked, an errors-only switch and a button that opens the file in Console. The menu bar card for a stopped service opens its log here.

Services write stdout and stderr to `~/Library/Logs/dev/<label>.log`, set in each project's install script. Apps print to stdout and stderr and need no logging setup of their own. On each refresh aimon copies a log over 5 MB to `<file>.1` and empties the original in place, so a running service keeps writing to the same file. aimon's own failed commands land in `dev.aimon.app.log`.

Most services print lines without a time. A line's time is the time it prints at its start (`2026-11-24 13:00:20` or ISO form) when present; otherwise it is when aimon first saw the file grow past that line, kept as offsets in the `logmark` table at each refresh (about 30 seconds). A line without its own time inherits the last printed time above it, which dates traceback lines. Lines written before aimon first read a file have no time and sit under a divider. A change of process id between lines shows as a restart.
