# AI Assistant pane (Claude Code and Antigravity)

The AI Assistant pane runs Claude Code or Google Antigravity CLI (`agy`) in the window of Drydock, below your ship. The assistant works on the design that you have open. You see each change, and you can undo it.

Both assistants are optional. All of Drydock operates without them.

Use the **Claude Code | Antigravity** switcher in the pane header to choose which CLI runs in the pane. You can also set the default assistant (**Auto**, **Claude Code**, or **Antigravity**) in **Edit › Preferences… › AI Assistant**. In **Auto** mode, Drydock picks Antigravity if only `agy` is installed, and Claude Code otherwise.

## Requirements

Drydock does not install either CLI for you. Install whichever assistant you want to use:

- **Claude Code:** install Anthropic's Claude Code CLI and sign in with your account. The Claude desktop app alone does not run inside the pane; to use Claude Desktop instead, connect `Drydock.mcpb` via **Help › Connect AI Assistant…**.
- **Antigravity:** install Google Antigravity CLI (`agy`) and click **Start Antigravity** in the pane (or **Help › Connect AI Assistant…**). Drydock installs a toggleable plugin bundle at `~/.gemini/config/plugins/drydock/` without modifying `~/.gemini/config/config.json`. On Linux AppImages, Drydock copies the launcher files into `server/` inside the plugin folder so upgrades and restarts keep working.

If Drydock does not find a CLI, click **Open Installation Page**, complete setup, then click **Look Again**.

## Start an assistant

1. Open your ship.
2. Press **Ctrl+`** (the key above Tab on a US keyboard), or choose **Help › AI Assistant** (or **Claude**).
3. Select **Claude Code** or **Antigravity** in the header switcher if needed.
4. Click **Start Claude** or **Start Antigravity** and sign in inside the pane if prompted. Drydock does not store your login.

Starting the pane enables the local MCP connection under **Edit › Preferences… › AI Assistant**. After the first time, opening the pane starts your chosen assistant automatically. Each window has its own pane.

## Keys

The ship and the pane are two places for your keys. A line at the top of the pane tells you which one has them.

| Key | Description |
|---|---|
| Ctrl+` | Shows the pane and gives it the keys. If the pane shows but the ship has the keys, the pane takes them. If the pane has the keys, hides it |
| F6, in the pane | Gives the keys to the ship. The pane stays |
| Shift+F6, in the pane | Goes to the buttons of the pane |
| Esc, on a button of the pane | Goes back to the assistant |
| Shift+Enter, in the pane | Starts a new line in your text |
| Ctrl+C, in the pane | Copies selected text, or sends interrupt if nothing is selected |
| Ctrl+V, in the pane | Pastes |
| Ctrl+Tab, Ctrl+Shift+Tab | Next or previous tab of Drydock |

All other keys go to the assistant while the pane has the keys. Click the ship to return keys to the viewport. Rebind the pane key under **Edit › Preferences… › Input**.

## Pane controls

- **Hide** hides the pane while the assistant keeps running.
- **Stop** stops the assistant and child processes it started. The ship stays as it is. **Start Again** starts a fresh session.
- Closing a window stops its pane.
- Drag the top edge of the pane to resize it.

## Access and privacy

- Both assistants change the ship through Drydock's MCP tools. Each edit is an undo step.
- The CLI has the same file access as in a normal terminal and follows its own permission prompts.
- It starts in the window's project folder (or your Documents folder when no project folder is open), never in the folder of an opened `.SoH` file, so an untrusted ship folder cannot supply CLI configuration.
- Your prompts and anything the assistant reads about your ship are sent to that assistant's provider.
- **Ships from other people:** an assistant reads ship names, descriptions, and part text, which could contain instructions. Review permission prompts carefully on untrusted designs.

## Example requests

Ask for one part at a time, and inspect the result before continuing. Give sizes in meters.

1. "Read the Drydock guide. I want to make a small practice ship, one part at a time. Stop after each part so I can look at it."
2. "Make a hull: a box 12 m wide, 26 m long and 8 m high, with its center at the origin."
3. "Make landing gear of two blocks below the hull, 0.8 m wide and 18 m long. The ship must stand 1 m above the ground."
4. "Make one room in the hull, 8 m wide, 24 m long and 3 m high, with plain walls. Its floor is 0.5 m above the bottom of the hull. Name it Cabin."
5. "Put an entrance in the back of the hull, into Cabin, with a ramp to the ground."
6. "Put a helm and an engineer station on the front wall of Cabin, each with a seat. Add two crew berths at the back, and lay the crew paths."
7. "Make it a Spaceship. Give it volumes so that it flies well, and tell me why you chose them."
8. "Paint the hull dark green."
9. "Run the checks. Correct all that blocks Finalize, and explain what you changed."

When it finishes, walk and fly in [Preview](guide/preview.md) yourself.

## Links

Point at a link in the pane to inspect its full path or URL at the bottom of the pane. Click to reveal an open button, or Ctrl+click to open immediately:

- `.SoH` files open in a Drydock tab.
- Images (PNG, JPEG, WebP), text files, and folders open in your system viewer.
- Web links open in your browser.
- Other file types reveal their containing folder instead of launching programs.

## Problems

| Problem | Correction |
|---|---|
| CLI not installed | Install Claude Code or Antigravity CLI (`agy`), confirm it runs in a terminal, then click **Look Again** |
| Assistant did not start | Read the reason shown in the pane, or connect externally via **Help › Connect AI Assistant…** |
| Session ended | Click **Start Again** |
| Assistant reports Drydock is disconnected | Confirm the connection toggle in **Edit › Preferences…** is on, then click **Stop** and **Start Again** |

Do not paste raw terminal output into a bug report without reviewing it first — it may contain local paths. See [Feedback and bug reports](try-a-build.md#report-contents).
