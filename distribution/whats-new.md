<!-- v1.0.3 -->
Changes and Files now show what your agents did in Git worktrees, and a helper opens in a card where you type straight to it.

- **Changes and Files follow the current agent.** Three agents side by side in one tab can work in three repositories: you see the one of the agent you are at, by the folder its program is in now. The header says which repository it is, and comments go to an agent that works there.
- **Worktrees in Changes and Files.** An agent can work in a worktree while its terminal stays in the main folder. Until now you didn't see that work. When a repository has more than one worktree, both have a row with the branch: click it, or press `b`, for the list. One choice counts for both.
- **They open the right one** when it is clear: the one the agent works in, the one you chose before, or the only other one with work. What you see then stays until you choose another one or open Changes again.
- **Comments** can go to an agent in any worktree of the repository, and say which folder and branch they are about. The commit button names the branch.
- **A helper opens in a floating card**, with the rest dimmed. The message box is gone: you type in the agent's own input, and Esc goes there, too. Close the card with ✕, with Cmd+W (Windows: Ctrl+Shift+W), or with a click beside it. The helper runs on.
- **Agents know their name in Apollo** and use `apc` first, for messages and for helpers. Claude Code shows the name you gave it. This needs the hook of the agent; Apollo brings an installed older one up to date when it starts.
- **On Windows**, the name and folder of a terminal follow `cd` after its agent ended.
- **Files** runs no Git while it is hidden.

Apollo can't tell which agent made a change.

It needs apollo-core 0.1.4 or newer on this computer. With an older one, Apollo offers to update it.
