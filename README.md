# wf - Workflow CLI

A command-line tool that syncs Azure DevOps and GitHub issues/PRs into Taskwarrior, with integrated git worktree and tmux session management for trunk-based development workflows.

## Features

- **Bidirectional Sync**: Pull tasks from GitHub (issues, PRs) and Azure DevOps (work items) into Taskwarrior, push status updates back
- **Git Worktree Integration**: Automatically create and manage git worktrees for tasks
- **Session Management**: Create and switch between tmux sessions for each task (supports `sesh` as preferred backend)
- **Content Management**: View, edit, and comment on issues/PRs directly from the CLI
- **Finish Workflow**: Automated rebase, squash, and conventional commit generation with optional AI assistance
- **Secure Token Storage**: Retrieve API tokens via shell commands (e.g., `pass show github/pat`)
- **Conflict Resolution**: Configurable strategies for handling sync conflicts

## Installation

```bash
# Setup toolchain (Rust 1.83)
mise run setup

# Build
cargo build --release

# Install
cp target/release/wf ~/.local/bin/
```

## Prerequisites

- [Taskwarrior](https://taskwarrior.org/) - Task management
- [tmux](https://github.com/tmux/tmux) - Session management (required)
- [sesh](https://github.com/joshmedeski/sesh) - Session manager (optional, preferred if available)
- [pm](https://github.com/ZengineChris/pm) - Project manager (provides `~/.config/pm/projects.toml`)

### Taskwarrior UDAs

The UDAs are automatically configured on first `wf sync`. Alternatively, add these to your `~/.taskrc`:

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

uda.remote_branch.type=string
uda.remote_branch.label=Remote Branch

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

[finish]
ai_command = "ollama run codellama"  # Optional: AI for commit messages
default_base_branch = "main"
editor = "nvim"  # Defaults to $EDITOR
```

### Conflict Resolution Strategies

- **newest_wins** (default): Most recently updated version wins
- **remote_wins**: Remote version always overwrites local
- **local_wins**: Local version is preserved

## Commands

### Sync Tasks

```bash
# Sync from all configured sources
wf sync
wf sync all

# Sync from specific source
wf sync github
wf sync azure    # or: wf sync ado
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

### Content Management

View, edit, and comment on issues/PRs:

```bash
# Show issue/PR body and comments
wf show GH-123
wf show GH-123 --body-only
wf show GH-123 --comments-only
wf show GH-123 --refresh  # Bypass 5-minute cache

# Edit issue/PR body in $EDITOR
wf edit GH-123
wf edit GH-123 --push  # Push changes immediately

# Add a comment
wf comment GH-123 -m "This is ready for review"
wf comment GH-123  # Opens $EDITOR for comment
```

When inside a task's tmux session, the task filter can be omitted:

```bash
wf show      # Auto-detects from current session
wf edit
wf comment -m "Done!"
```

### Finish Workflow

Complete a task with automated git workflow (fetch, rebase, squash, conventional commit):

```bash
# Basic usage (auto-detects task from tmux session)
wf finish

# With options
wf finish GH-123 -t feat -s auth          # type: feat, scope: auth
wf finish --dry-run                        # Preview without committing
wf finish --no-ai                          # Skip AI message generation
wf finish --base develop                   # Rebase onto develop
wf finish --cleanup                        # Remove worktree and session after
```

**Commit Types**: `feat`, `fix`, `chore`, `docs`, `refactor`, `test`, `perf`, `style`, `ci`

### Cleanup

Remove worktree and tmux session for a task:

```bash
wf cleanup GH-123
wf cleanup --force          # Force even with uncommitted changes
wf cleanup --complete-task  # Also mark task as completed
wf cleanup                  # Auto-detect from current session
```

### Push Changes

```bash
# Push all completed tasks back to remotes
wf push

# Push specific task
wf push GH-123
```

### Status

```bash
wf status  # Show sync status and task counts
```

### Worktree Management

Direct worktree management commands:

```bash
# Create a new worktree
wf worktree add /path/to/main/repo -p my-project -l feature -i 123 -n my-feature
wf worktree add /path/to/repo --branch origin/existing-branch

# List worktrees
wf worktree list
wf worktree list -p my-project           # Filter by project
wf worktree list -f json                 # Output as JSON

# Remove a worktree
wf worktree remove /path/to/worktree
wf worktree remove /path/to/worktree --force --complete-task
```

**Worktree levels**: `feature`, `fix`, `chore`, `docs`, `refactor`, `test`, `perf`, `style`, `ci`

### Configuration Management

```bash
wf config init   # Initialize config file
wf config show   # Display current configuration
wf config edit   # Edit configuration in $EDITOR
```

## Task Filtering

Tasks can be filtered by:

- **Remote ID**: `GH-123`, `ADO-456`
- **Taskwarrior filter**: `+bug`, `project:myproject`, `status:pending`, or any valid filter
- **Auto-detection**: Omit filter when inside a task's tmux session

Examples:

```bash
wf link "status:pending +bug project:myapp"
wf show "remote_source:github priority:H"
wf start "+urgent -blocked"
```

## Workflow Example

A typical development workflow:

```bash
# 1. Configure sources
wf config init
wf config edit

# 2. Sync tasks from GitHub/Azure
wf sync

# 3. View available tasks
task remote_source.any:

# 4. Start work on a task (creates worktree + tmux session)
wf start GH-123

# 5. View issue details
wf show

# 6. Make changes and commit normally
git add . && git commit -m "WIP"

# 7. When ready, finish with squash and conventional commit
wf finish -t feat -s auth

# 8. Push and create PR (standard git flow)
git push -u origin HEAD

# 9. Close the remote issue when done
wf push

# 10. Clean up
wf cleanup
```

## Session Naming

Sessions are named `{pm_project}/{remote_id}` (e.g., `my-project/GH-123`). This enables:

- Auto-detection of current task from session name
- Easy navigation between task sessions
- Consistent naming across `tmux` and `sesh`

## How It Works

1. **Sync**: Fetches issues/PRs from GitHub and work items from Azure DevOps, creates/updates Taskwarrior tasks with UDAs tracking the remote source
2. **Link**: Creates a git worktree for the task's project using `git2`, stores the path in `worktree_path` UDA
3. **Start**: Links the task (if needed) and creates a tmux session at the worktree directory
4. **Switch**: Attaches to an existing tmux session for the task
5. **Show/Edit/Comment**: Fetches content from remote APIs with local caching (5-minute TTL)
6. **Finish**: Rebases onto base branch, squashes commits, generates conventional commit message
7. **Push**: Syncs local task completion status back to the remote source (closes issues/PRs)
8. **Cleanup**: Removes worktree and kills tmux session

## Architecture

```
src/
├── main.rs          # Entry point, command dispatcher
├── cli.rs           # CLI argument parsing (clap)
├── config/          # Config loading (~/.config/wf/config.toml)
│   ├── mod.rs       # Config initialization and loading
│   └── schema.rs    # Config data structures
├── sync/            # Sync engines for remote sources
│   ├── mod.rs       # Public sync API
│   ├── github.rs    # GitHub API (issues/PRs)
│   ├── azure.rs     # Azure DevOps API (WIQL queries)
│   └── engine.rs    # Push/status operations
├── taskwarrior.rs   # Taskwarrior CLI integration
├── worktree.rs      # Git worktree management
├── session.rs       # tmux/sesh session management
├── finish.rs        # Git workflow automation
├── content/         # Issue/PR content management
│   ├── mod.rs
│   ├── storage.rs   # Local caching
│   └── display.rs   # Terminal rendering
├── git.rs           # git2-based operations
└── error.rs         # Error types
```

## License

MIT
