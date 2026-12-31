# AI Monitor

![AI Monitor banner](docs/banner.svg)

A Mac app that shows what coding agents and the services they build are doing across local projects.

<p align="center">
<img src="docs/popover-dark.png" alt="The menu bar popover" width="300">
<img src="docs/overview-dark.png" alt="The Overview page" width="540">
</p>

- **Overview**: plan use, what is running, cards for what needs action, and 8-week trends.
- **Live Apps**: a map of running apps, LaunchAgents, dev servers and local model servers, with ports and latency.
- **Projects**: one card per git repository with commit days, its LaunchAgents and ports, push state and security
  findings.
- **Hardware**: power, fan, GPU, CPU, memory, SSD and battery over time, and the apps behind them.
- **Network**: outbound connections per process and host.
- **Activity**: Claude Code and Antigravity sessions, tool calls and failures.
- **Spend**: Claude and Antigravity plan limits, API spend, and tokens per project and model.
- **Logs**: each LaunchAgent's log, with exit status and recent errors.

Details: [docs/tabs.md](docs/tabs.md).

## Requirements

- macOS 14 or later
- [Rust](https://rustup.rs)
- Swift toolchain (Xcode or the command line tools)

## Install

```
git clone https://github.com/touhi99/aimon.git
cd aimon
./build.sh
./install.sh
```

The `aimon` command is built at `target/release/aimon`; link it into a folder on `PATH`.

## Usage

- Projects come from [Backtrail](https://github.com/touhi99/backtrail) when it is installed, otherwise from the git
  repositories in one folder: `aimon config workspace ~/code`.
- Local model servers are listed by name and port in `config.json`: [docs/tabs.md](docs/tabs.md#live-apps).
- Other tools report model calls as JSON lines in an inbox folder: [docs/inbox.md](docs/inbox.md).
- Security findings come from a scanner that writes `security.json`: [docs/security.md](docs/security.md).
- `aimon today`, `aimon by-project 7` and `aimon security` print the same data in a terminal.
- What is read and what leaves the Mac: [docs/data.md](docs/data.md).
