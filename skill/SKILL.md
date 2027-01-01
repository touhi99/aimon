---
name: aimon
description: Query AI Monitor (aimon) from the shell. Use for questions about network flows per process, API spend and tokens, Claude Code tool failures and sessions, which projects are used or stale, LaunchAgent and port state of projects, or security scan results.
---

# aimon CLI

`aimon` (in `~/.local/bin`) reads the same data as the menu bar app. Every command prints JSON or a table to stdout.
Run commands from any folder. Commands that scan first print `scanned N files, M usage rows` to stderr; ignore it.

## Which command

| Question | Command |
|---|---|
| What network flows are happening? | `aimon net` |
| What moved data, where to, and which command started it? | `aimon explore [FROM TO] [--kind tool\|model\|traffic\|fail\|log] [--who PROGRAM] [--search TEXT]` (Unix seconds, default 24 h) |
| One session step by step; one command or connection in full | `aimon session ID`, `aimon event ID` |
| Where did programs connect to? | `aimon outside [DAYS]` |
| Spend today, per project | `aimon today` |
| Spend per project or model over N days | `aimon by-project N`, `aimon by-model N` |
| Spend this month, daily series, by app | `aimon month [offset]` (0 = this month, 1 = last) |
| Everything the app shows (spend, limits, cache hit) | `aimon snapshot` |
| Claude Code tool calls, failures, sessions (24 h) | `aimon trace` |
| Which projects are used, stale, untracked | `aimon usage` |
| Agent run length per week, projects maintained (commits on 5+ days in 28) | `aimon pace` |
| Per project: services running or down, ports, unpushed work | `aimon projects` |
| Running apps, services, dev servers and model servers, with ports and latency | `aimon services` |
| Local model requests, tokens, cached tokens, speed and busy time (oMLX) | `aimon local [DAYS]` |
| LaunchAgent logs, exit status, recent errors | `aimon logs` |
| Secret and advisory scan results | `aimon security` |
| What heats the Mac, fan periods, GPU, CPU, memory, SSD history | `aimon hardware [HOURS]` or `aimon hardware FROM TO` (Unix seconds) |
| Record a use of a project | `aimon use <folder\|thread> [--via web\|cli]` |
| Enable plan limits | `aimon config <claude_limits\|agy_limits> <on\|off>` |
| Set the projects folder when Backtrail is not installed | `aimon config workspace <folder>` |

`aimon usage` is project usage (days used), not spend. `aimon pace` reads run length from `~/.claude/projects` (prompt to last agent reply, p50 and p90 seconds). Spend is `today`, `by-project`, `by-model`, `month`.

## Reading `aimon net`

Output is `{"procs":[...],"since":<unix ts>}`. Per process:

- `name`: `<binary> · <project folder>`, for example `python3.12 · my-app`.
- `in`, `out`: TCP bytes received and sent by the process since `since` (from macOS's network statistics), including connections
  that have since closed, so a process with `conns: 0` can still have large totals.
- `conns` and `detail`: outbound TCP connections right now, with `host`, `ip`, `port`, `up` (connection age), `pid` and
  `waiting` (no answer yet). `hosts` adds the destinations of the last 24 hours.
- `ai`: the process is recognised as AI-related. `known`: the host is on aimon's list of expected hosts.
  `unknown` counts hosts that are not. For an AI process an address on shared hosting is not known. Report `unknown > 0` or `known: false` first.
- `host` comes from reverse DNS, so it is often a CDN name (`*.akamaitechnologies.com`, `*.amazonaws.com`) and
  not the service. Say so when explaining it; do not guess the service from the CDN name alone.

It is a snapshot. To explain an entry, name the process, its project, the host, and what that project does (check
the project's README when unsure).

For which address got how many bytes, use `aimon explore`: `flows` lists each program's `places`. `aimon event ID` gives the
full command, its web addresses, the prompt before it (`chain`) and its connections. `--result` adds the command's output: use it only
when the question is about that output. Passwords and keys in known forms show as `•••`. `sure: false` marks a link made from text
and time only.

History: `~/Library/Application Support/aimon/aimon.db`, table `conn` holds one row per connection and hour with address,
bytes, `sess` and `cause` (the tool call id). Table `net(ts, proc, din, dout)` holds per-process bytes per minute, with no hosts. Table `reach` holds the destinations per day and process: `times`, `waiting` (samples in
which the connection had no answer), `refused`, and `reported` for the ones a program wrote down itself, which carry the
real host name. Example:

```
sqlite3 -readonly "$HOME/Library/Application Support/aimon/aimon.db" \
  "select proc, sum(dout)/1e6 as mb_out from net where ts > strftime('%s','now','-1 day') group by proc order by 2 desc limit 10"
```

Other tables: `calls` (model calls: ts, project, model, tokens, session), `tools` (Claude Code tool calls: err, arg, msg),
`uses` (project use records).

## Notes

- Costs are estimates from `prices.json`. The provider's invoice is authoritative. Local models count as tokens only.
- Cost totals include Claude Code (`source` in `calls`) and anything logged to the inbox
  (`~/Library/Application Support/aimon/inbox/`, see `docs/inbox.md`).
- `trace` reads `~/.claude/projects` logs. `kinds_24h` splits failures into `blocked`, `error`, `exit`.
- Do not edit `aimon.db`. Open it read-only.
