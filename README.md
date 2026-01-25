# wf - Workflow CLI

A command-line tool that syncs Azure DevOps and GitHub issues/PRs into Taskwarrior, with integrated git worktree and tmux session management.

## Features

- **Bidirectional Sync**: Pull tasks from GitHub (issues, PRs) and Azure DevOps (work items) into Taskwarrior, push status updates back
- **Git Worktree Integration**: Automatically create git worktrees for tasks via the `tm` worktree manager
- **Session Management**: Create and switch between tmux sessions for each task (supports `sesh` as preferred backend)
- **Secure Token Storage**: Retrieve API tokens via commands (e.g., `pass show github/pat`)
- **Conflict Resolution**: Configurable strategies for handling sync conflicts

## Installation

```bash
cargo build --release
cp target/release/wf ~/.local/bin/
```

## Prerequisites

- [Taskwarrior](https://taskwarrior.org/) - Task management
- [tm](https://github.com/ZengineChris/tm) - Git worktree manager (for `link`/`start` commands)
- [tmux](https://github.com/tmux/tmux) or [sesh](https://github.com/joshmedeski/sesh) - Session management
- [pm](https://github.com/ZengineChris/pm) - Project manager (provides `~/.config/pm/projects.toml`)

### Taskwarrior UDAs

Add these User Defined Attributes to your `~/.taskrc`:

```
# Workflow CLI UDAs
uda.remote_source.type=string
uda.remote_source.label=Source

uda.remote_id.type=string
uda.remote_id.label=Remote ID

uda.remote_url.type=string
uda.remote_url.label=URL

uda.api_url.type=string
uda.api_url.label=API URL

uda.pm_project.type=string
uda.pm_project.label=PM Project

uda.worktree_path.type=string
uda.worktree_path.label=Worktree

uda.pr_state.type=string
uda.pr_state.label=PR State

uda.last_synced.type=date
uda.last_synced.label=Last Synced
```

## Configuration

Initialize the configuration file:

```bash
wf config init
```

This creates `~/.config/wf/config.toml`:

```toml
[github]
token_command = "pass show github/pat"
username = "YourGitHubUsername"

[[github.repos]]
owner = "YourOrg"
repo = "your-repo"
pm_project = "your-project"  # Links to pm project
sync_issues = true
sync_prs = true

[azure]
organization = "your-org"
token_command = "pass show azure/pat"

[[azure.queries]]
project = "YourProject"
pm_project = "your-project"
query = """
SELECT [System.Id], [System.Title], [System.State]
FROM workitems
WHERE [System.AssignedTo] = @Me AND [System.State] <> 'Closed'
"""
include_linked_prs = true

[sync]
conflict_strategy = "newest_wins"  # or "remote_wins", "local_wins"
```

## Usage

### Sync Tasks

```bash
# Sync from all configured sources
wf sync

# Sync from specific source
wf sync github
wf sync azure
```

### Work on a Task

```bash
# Link a task to a git worktree (by remote ID or taskwarrior filter)
wf link GH-123
wf link +bug

# Create worktree and start a tmux session
wf start GH-123

# Switch to an existing task's session
wf switch GH-123
```

### Push Changes

```bash
# Push all modified tasks back to remotes
wf push

# Push specific task
wf push GH-123
```

### Status

```bash
# Show sync status
wf status
```

### Configuration Management

```bash
# Initialize config file
wf config init

# Show current configuration
wf config show

# Edit configuration in $EDITOR
wf config edit
```

## Task Filter

Tasks can be filtered by:
- **Remote ID**: `GH-123`, `ADO-456`
- **Taskwarrior filter**: `+bug`, `project:myproject`, or any valid task filter

## How It Works

1. **Sync**: Fetches issues/PRs from GitHub and work items from Azure DevOps, creates/updates corresponding Taskwarrior tasks with UDAs tracking the remote source
2. **Link**: Uses `tm` to create a git worktree for the task's project, stores the worktree path in the task's `worktree_path` UDA
3. **Start**: Links the task (if needed) and creates a tmux session at the worktree directory
4. **Switch**: Attaches to an existing tmux session for the task
5. **Push**: Syncs local task changes (e.g., marking complete) back to the remote source

## License

MIT
