# Data read and sent

- **Claude Code logs**: model, token counts, timestamp and working folder per call, from `~/.claude/projects`.
- **Antigravity (`agy`) logs**: model, token counts, tool calls and timestamps from `~/.gemini/antigravity-cli/brain` and `~/.gemini/antigravity/brain`, with workspace paths from `conversation_summaries.db` and `history.jsonl`.
- **Antigravity plan limits** (on when `agy` is installed, toggle with `aimon config agy_limits on|off`): runs `agy usage --json`, cached locally for 3 minutes.
- **Plan limits** (off by default, `aimon config claude_limits on`): reads the Claude Code token from the macOS Keychain and sends it to `api.anthropic.com/api/oauth/usage`, an undocumented endpoint. `curl` receives the token on standard input, so it does not appear in the process list.
- **Local models** (`aimon local`): requests, prompt, generated and cached tokens, speed and busy time per day, model and hour, read from oMLX's `~/.omlx/usage.sqlite3`. Prompt speed leaves cached tokens out, as on oMLX's own dashboard. The file does not record which app sent a request.
- **Projects page and Overview trends**: the Backtrail files in `~/Library/Application Support/Backtrail` when present, `git`, `launchctl` (`print` when `list` comes back empty, as it does inside a sandbox), `plutil`, `lsof`, `mdls` and `find`.
- **Hardware page**: power, fan, temperature, GPU, CPU, memory, SSD and battery sensors, and energy, memory and bytes written per process, every 5 seconds while the app runs. Program names and working folders name the app. The oMLX usage file adds the model name to a fan period.
- **Network page**: `nettop` and `lsof`, sampled while the app runs, waiting connections included. Destinations are kept for 60 days. A request that is over between two samples is missed by `lsof`; a program can report it itself with a line in `outside/<date>.jsonl` (`ts`, `project`, `folder`, `host`, `refused`, `why`) in aimon's data folder. A `why` of `no answer` counts as waiting, not as reached. `folder` is empty when a program reports for others, and the line then counts for `project` alone.

Everything is stored in `~/Library/Application Support/aimon/aimon.db`. Cost figures are estimates from `prices.json`.
