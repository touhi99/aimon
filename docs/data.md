# Data read and sent

- **Claude Code logs**: model, token counts, timestamp and working folder per call, from `~/.claude/projects`.
- **Antigravity (`agy`) logs**: model, token counts, tool calls and timestamps from `~/.gemini/antigravity-cli/brain` and `~/.gemini/antigravity/brain`, with workspace paths from `conversation_summaries.db` and `history.jsonl`.
- **Antigravity plan limits** (on when `agy` is installed, toggle with `aimon config agy_limits on|off`): runs `agy usage --json`, cached locally for 3 minutes.
- **Plan limits** (off by default, `aimon config claude_limits on`): reads the Claude Code token from the macOS Keychain and sends it to `api.anthropic.com/api/oauth/usage`, an undocumented endpoint.
- **Ollama cloud spend** (off by default, `aimon config ollama on`): signs a request to `ollama.com/api/usage` with `~/.ollama/id_ed25519`. The key stays local.
- **Local models** (`aimon local`): requests, tokens and busy time per model and hour, read from oMLX's `~/.omlx/usage.sqlite3`. The file does not record which app sent a request.
- **Projects page and Overview trends**: the Backtrail files in `~/Library/Application Support/Backtrail` when present, `git`, `launchctl`, `plutil`, `lsof`, `mdls` and `find`.
- **Hardware page**: power, fan, temperature, GPU, CPU, memory, SSD and battery sensors, and energy, memory and bytes written per process, every 5 seconds while the app runs. Program names and working folders name the app. The oMLX usage file adds the model name to a fan period.
- **Network page**: `nettop` and `lsof`, sampled while the app runs.

Everything is stored in `~/Library/Application Support/aimon/aimon.db`. Cost figures are estimates from `prices.json`.
