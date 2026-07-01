# ctape

ctape watches Codex-authored file changes across Codex threads in one read-only terminal UI.

![ctape demo](public/ctape-demo.gif)

- chronological diffs across all observable Codex threads
- per-file patch rendering with thread and path context

## Install

```sh
cargo install ctape
```

or:

```sh
npx ctape
```

## Usage

```sh
ctape
```

ctape starts an embedded local Codex app server by default. `codex` must be available on `PATH`.

Or, attach to an existing app server

```sh
ctape --source stdio
ctape --source proxy
ctape --source unix://
ctape --source unix:///path/to/socket
ctape --source ws://127.0.0.1:PORT
```

## Keys

- `Up` / `k`: up
- `Down` / `j`: down
- `PageUp` / `Ctrl-u`: up faster
- `PageDown` / `Ctrl-d`: down faster
- `Home`: jump to top
- `End` / `g`: jump to newest diff
- `q` / `Esc` / `Ctrl-c`: quit

## Development

```sh
mise run //:check
mise run //:build
```
