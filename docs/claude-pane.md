# AI Assistant pane (Claude Code and Antigravity)

The built-in AI Assistant pane runs **Claude Code** or **Google Antigravity CLI (`agy`)** right below your viewport inside Drydock. Whichever assistant you pick works directly on your open design — you see every change live, and every edit is a normal undo step.

Both assistants are completely optional. Drydock works fully without either one.

Use the **Claude Code | Antigravity** switcher in the pane header to pick which CLI runs in the pane. You can also set your default (**Auto**, **Claude Code**, or **Antigravity**) in **Edit › Preferences… › AI Assistant**. In **Auto** mode, Drydock chooses Antigravity when only `agy` is installed, and Claude Code otherwise.

## Requirements

Drydock does not install either CLI automatically. Install whichever assistant you plan to use:

- **Claude Code:** Install Anthropic's Claude Code CLI and sign in with your account. The Claude desktop app alone cannot run inside the pane. On Windows, you can connect Claude Desktop externally by installing `Drydock.mcpb` (**Show Extension File**) via **Help › Connect AI Assistant…**. On Linux, **Help › Connect AI Assistant…** provides the CLI command (**Copy command**), **Other ways to connect…** (**Copy command** / **Copy MCP JSON**), and Antigravity plugin install, update, and remove controls.
- **Antigravity:** Install Google Antigravity CLI (`agy`) and click **Start Antigravity** in the pane (or open **Help › Connect AI Assistant…**). Drydock installs a toggleable plugin bundle at `~/.gemini/config/plugins/drydock/` without touching `~/.gemini/config/config.json`. On Linux AppImages, Drydock copies the launcher files into `server/` inside that plugin folder so restarts and upgrades continue to work cleanly.

If Drydock cannot detect an installed CLI, click **Open Installation Page**, complete setup, and then click **Check Again**.

## Start an assistant

1. Open your ship.
2. Press Ctrl+` (the key above Tab on a US keyboard), or choose **Help › AI Assistant**.
3. Choose **Claude Code** or **Antigravity** in the pane header switcher if needed.
4. Click **Start Claude** or **Start Antigravity** and sign in inside the pane if prompted. Drydock never stores your credentials.

Launching the pane turns on the local MCP connection under **Edit › Preferences… › AI Assistant**. After the first launch, opening the pane starts your selected assistant automatically. Each Drydock window has its own independent pane.

## Keys

The viewport and the pane share your keyboard. A status line at the top of the pane shows which side currently has focus.

| Key | Action |
|---|---|
| Ctrl+` | Shows the pane and focuses it; focuses the pane if visible while the ship has focus; hides the pane if the pane already has focus |
| F6 (in the pane) | Returns focus to the viewport while keeping the pane open |
| Shift+F6 (in the pane) | Moves focus to the pane's header buttons |
| Esc (on a pane button) | Returns focus to the assistant |
| Shift+Enter (in the pane) | Inserts a new line in your message |
| Ctrl+C, Ctrl+Shift+C, Ctrl+Insert (in the pane) | Copies selected text; plain Ctrl+C sends interrupt when nothing is selected |
| Ctrl+V, Shift+Insert (in the pane) | Pastes from the clipboard |
| Ctrl+Tab / Ctrl+Page Down, Ctrl+Shift+Tab / Ctrl+Page Up | Switches to the next or previous Drydock tab |

While the pane has focus, all other keys go directly to the assistant. Click the viewport to return focus to your ship. You can rebind the pane shortcut under **Edit › Preferences… › Input**.

## Pane controls

- **Hide** conceals the pane while leaving the assistant running in the background.
- **Stop** terminates the assistant and any child processes it launched, leaving your design as is. Click **Start Again** to begin a fresh session.
- Closing a Drydock window stops its pane.
- Drag the top border of the pane to resize it.

## Access and privacy

- Both Claude Code and Antigravity edit your ship exclusively through Drydock's MCP tools. Each edit creates one undo step.
- Each CLI runs with normal terminal file access and enforces its own permission prompts.
- The pane starts in the window's project folder (or your Documents folder when no project folder is open) — never in the folder of an opened `.SoH` file — so an untrusted ship folder cannot supply local CLI configuration.
- Your prompts and any ship information the assistant reads are sent to that assistant's provider (Anthropic for Claude Code, Google for Antigravity).
- **Untrusted ships:** Because assistants read ship names, descriptions, and part text, a shared `.SoH` file could contain hidden instructions. Review permission prompts carefully when working on designs from other people.

## Example requests

Ask for one piece at a time, give exact dimensions in meters, and inspect the result before moving on:

1. "Read the Drydock guide. Let's build a small practice ship one part at a time. Stop after each part so I can look at it."
2. "Make a hull: a box 12 m wide, 26 m long, and 8 m high, centered at the origin."
3. "Make landing gear from two blocks below the hull, 0.8 m wide and 18 m long. The ship should rest 1 m above the ground."
4. "Add one room inside the hull, 8 m wide, 24 m long, and 3 m high, with plain walls. Set its floor 0.5 m above the bottom of the hull and name it Cabin."
5. "Put an entrance in the back of the hull leading into Cabin, with a ramp down to the ground."
6. "Place a helm and an engineer station on the front wall of Cabin, each with a seat. Add two crew berths at the back and lay the crew paths."
7. "Set it to a Spaceship. Configure volumes so it flies well and explain why you chose them."
8. "Paint the hull dark green."
9. "Run the checks. Fix everything blocking Finalize and summarize what you changed."

When the build is done, walk through and fly the ship yourself in [Preview](guide/preview.md).

## Links

Hover over a link in the pane to view its full path or URL at the bottom. Click to show an open button, or **Ctrl+click** to open directly:

- `.SoH` files open inside a Drydock tab.
- Images (PNG, JPEG, WebP), text files, and folders open in your system viewer.
- Web links open in your default browser.
- Other file types open their containing folder instead of launching executables.

## Problems

| Problem | Fix |
|---|---|
| CLI not installed | Install Claude Code or Antigravity CLI (`agy`), confirm it runs in a terminal, then click **Check Again** |
| Assistant did not start | Read the message shown in the pane, or connect externally via **Help › Connect AI Assistant…** |
| Session ended | Click **Start Again** |
| Assistant reports Drydock is disconnected | Confirm the connection toggle in **Edit › Preferences… › AI Assistant** is on, then click **Stop** and **Start Again** |

Review raw terminal output before pasting it into a bug report — it may include local paths. See [Feedback and bug reports](try-a-build.md#report-contents).
