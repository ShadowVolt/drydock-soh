# AI Assistant pane (Claude Code and Antigravity)

The AI Assistant pane runs Claude Code or Google Antigravity CLI (`agy`) in the window of Drydock, below your ship. The assistant works on the design that you have open. You see each change, and you can undo it.

Both assistants are optional. All of Drydock operates without them.

Use the **Claude Code | Antigravity** switcher in the pane header to choose which CLI runs in the pane. You can also set the default assistant (**Auto**, **Claude Code**, or **Antigravity**) in **Edit › Preferences… › AI Assistant**. In **Auto** mode, Drydock picks Antigravity if only `agy` is installed, and Claude Code otherwise.

<!-- Picture: the Drydock window with the Claude pane below a design. Claude has changed a part. Labels: the line that tells who has the keys, Hide, Stop. -->

## Requirements

You need Claude Code on your computer, and an account that can use it. Claude Code is a program from Anthropic. It is not a part of Drydock, and Drydock does not install it. The Claude desktop app alone is not sufficient for the pane.

If Drydock does not find Claude Code, the pane tells you. Click **Open Installation Page**, do the steps on that page, then come back and click **Look Again**.

If you use the Claude desktop app, connect it as in [Connect Claude Code to the app](claude-tools.md#connect-claude-code-to-the-app). You then work with Claude in its own window.

For Antigravity, install Google Antigravity CLI (`agy`) yourself and click **Start Antigravity** in the pane (or **Help › Connect AI Assistant…**). Drydock installs a toggleable plugin bundle at `~/.gemini/config/plugins/drydock/` without changing `~/.gemini/config/config.json`. On Linux AppImages, Drydock copies the launcher files into `server/` inside the plugin folder and points at the AppImage path so upgrades and restarts keep working.

## Start Claude

1. Open your ship.
2. Press **Ctrl+`** (the key above Tab on a US keyboard), or use **Help › Claude**.
3. The first time, read the text in the pane.
4. Click **Start Claude**.
5. If Claude Code asks you to sign in, do this in the pane. This is between you and Claude Code. Drydock does not keep your login.

When you start Claude in the pane, this also switches on **Edit › Preferences… › Claude Code connection**. You can switch it off there.

After the first time, Claude starts when you open the pane. Each window has its own pane with its own Claude.

## Keys

The ship and the pane are two places for your keys. A line at the top of the pane tells you which one has them.

| Key | Description |
|---|---|
| Ctrl+` | Shows the pane and gives it the keys. If the pane shows but the ship has the keys, the pane takes them. If the pane has the keys, hides it |
| F6, in the pane | Gives the keys to the ship. The pane stays |
| Shift+F6, in the pane | Goes to the buttons of the pane |
| Esc, on a button of the pane | Goes back to Claude |
| Shift+Enter, in the pane | Starts a new line in your text |
| Ctrl+C, in the pane | Copies the selected text. If no text is selected, the key goes to Claude |
| Ctrl+V, in the pane | Pastes |
| Ctrl+Tab, Ctrl+Shift+Tab | The next or previous tab of Drydock, as usual |

All other keys go to Claude while the pane has the keys. A click on the ship gives the keys to the ship.

You can change the key for the pane in **Edit › Preferences…**, under **Input**.

## Pane controls

- **Hide** hides the pane. Claude continues its work.
- **Stop** stops Claude and all the programs that it started. The ship stays as it is. **Start Again** starts a new Claude.
- When you close the window, its Claude stops too.
- To change the height, drag the top edge of the pane.

## Access and privacy

- Claude changes the ship with the [tools of Drydock](claude-tools.md). Each change is an undo step.
- Claude Code has the same access to your files as in a different terminal. It asks you before it uses this access, by its own settings.
- Claude starts in the project folder of the window. If there is no project folder, it starts in your Documents folder. It does not start in the folder of the ship, because a folder from a different person can contain settings for Claude Code.
- Claude Code sends your messages, and what it reads, to Anthropic. This includes what it reads about your ship. If a ship is a secret, think about this before you start Claude.
- **Ships from other persons.** Claude reads the text in a ship, for example its name and description. This text can contain instructions to Claude. If you do not know who made the ship, read what Claude asks to do before you permit it.

## Example requests

Ask for one part at a time, and look at the result before you continue. Give sizes in meters. For example, you can make the ship of the [getting-started guide](getting-started.md) in this way. Start with a new design.

1. "Read the Drydock guide. I want to make a small practice ship, one part at a time. Stop after each part, so that I can look at it."
2. "Make a hull: a box 12 m wide, 26 m long and 8 m high, with its center at the origin."
3. "Make landing gear of two blocks below the hull, 0.8 m wide and 18 m long. The ship must stand 1 m above the ground."
4. "Make one room in the hull, 8 m wide, 24 m long and 3 m high, with plain walls. Its floor is 0.5 m above the bottom of the hull. Name it Cabin."
5. "Put an entrance in the back of the hull, into Cabin, with a ramp to the ground."
6. "Put a helm and an engineer station on the front wall of Cabin, each with a seat. Add two crew berths at the back, and lay the crew paths."
7. "Make it a Spaceship. Give it volumes so that it flies well, and tell me why you chose them."
8. "Paint the hull dark green."
9. "Run the checks. Correct all that blocks Finalize, and explain what you changed."

You can also ask about something that you see. Select a part, then ask: "What is this part, and what is wrong with it?" Claude knows what you selected.

When Claude is done, walk and fly in [Preview](guide/preview.md) yourself. Only you can tell if the ship is good to walk in.

## Links

Claude can write links. Point at a link to see its full address or path at the bottom of the pane. Click the link to get a button that opens it. Ctrl+click opens it immediately, after its address has shown.

- A `.SoH` file opens in a tab of Drydock.
- A picture (PNG, JPEG, WebP), a text file or a folder opens in the program of your system.
- A web address opens in your browser.
- For other files, Drydock shows the file in its folder and does not open it. Thus a link never starts a program.

## Problems

| Problem | Correction |
|---|---|
| "Claude Code not installed" | Install Claude Code, then click **Look Again**. If it is installed, make sure that the command `claude` operates in a terminal |
| "Claude not started" | Read the reason below it. You can use Claude Code in a terminal of your own: **Help › Connect AI Assistant…** shows how |
| "Claude has ended." | Click **Start Again** |
| Claude tells you that Drydock is not connected | Make sure that **Edit › Preferences… › Claude Code connection** has a tick. Then click **Stop** and **Start Again** |

If you report a problem with the pane, do not copy the text of the terminal without reading it. It can hold your files and folders. Refer to [Try a build](try-a-build.md#report-contents).
