# Development

## Check totals

```
aimon by-project 1     # last day, grouped by project (API calls only)
aimon by-model 7
```

Local models and Claude Code plan usage are stored but are not included in these two reports.

## Screenshots

`AIMon.app/Contents/MacOS/AIMon --png out` writes `out-dark.png` and exits.
`AIMON_WINDOW=1` renders the window instead of the popover. `AIMON_TAB` picks its page (0 Spend, 1 Activity, 2 Network, 3 Projects, 5 Logs, 6 Overview, 7 Live Apps, 8 Hardware), `AIMON_OPEN` opens one project's panel by name and `AIMON_TILE` picks the Hardware tile (`heat`, `gpu`, `cpu`, `memory`, `ssd`, `battery`).
Set `HOME` to a folder with demo data. For live services, network and hardware readings, build with fixed readings in `HardwareSampler` and replace `Contents/Resources/aimon` with a script that prints demo JSON.
