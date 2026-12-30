# Building Guide and usage log

The Building Guide is an optional in-app checklist that walks you through a complete ship build, from reference images to in-game testing. Every Drydock feature works without it.

If you are new to Drydock, start with [Getting started](getting-started.md) to build and fly a quick starter ship. Come back here when you are designing a full ship and want a clear sequence to follow without locking down your creative choices.

## Open and close the panel

Press **Shift+F1** or choose **Help › Building Guide**. Press **Shift+F1** again to close it (the shortcut is ignored while typing in a text box).

The panel stays open as you switch between workspace tabs and carries over into any new design you open.

## Steps

The guide covers 30 steps organized into 8 stages:

1. **Planning**
2. **Hull**
3. **Colors and materials**
4. **Textures**
5. **Rooms**
6. **Furniture, crew and light**
7. **Systems**
8. **Test flight**

Use **Next** and **Back** to move through the list, or click **All Steps** to jump directly to any step. Steps labeled **Optional** can be skipped for ships that do not need them. The first time you open the panel on a design, it lands on the first incomplete, non-optional step.

Each step lists:

- what to do
- how to tell when you are done
- where to find the relevant controls in Drydock
- why the step matters (where helpful)

**Current design** displays live facts about your open ship that relate to the current step, such as triangle count or share of the memory limit. Those numbers are purely informational and never auto-complete a step.

Nothing is locked — work in any order or skip steps freely.

## Mark a step

Check the **Done** checkbox when you finish a step. Marking is strictly manual: Drydock does not check boxes for you, and no AI tool can toggle them either.

- Each toggle is one undo step (**Ctrl+Z** reverts it).
- Progress is saved inside the `.SoH` file under [Drydock's notes](guide/lost-work.md). Anyone receiving your draft `.SoH` file can see which steps are checked. Finalized copies exported for OpenShores strip those notes out.
- If Drydock cannot read a design's notes, the checkbox is disabled and the panel explains why.

## Notes

Every step has a personal notes field holding up to 4,000 characters.

- Notes stay strictly on your computer — they are never written into the ship file and never passed to an AI assistant.
- Save the design to keep your notes. For an unsaved design, notes remain only while that tab stays open.
- Drydock matches notes to a design by its folder and filename. **Save As** carries them over to the new file, but moving or renaming the file outside Drydock disconnects them.

## AI assistant integration

While the Building Guide panel is open, a connected assistant using Drydock's MCP tools can see which step you are on and which steps you have checked — so you can simply ask, "Help me with this step."

See [AI Assistant pane](claude-pane.md) to run Claude Code or Antigravity directly inside Drydock.

## Usage log

The optional usage log records how a single ship build progresses: time spent per step, edit counts, and MCP tool activity. Use it to compare builds or spot where your time goes.

**Off by default:** Drydock does not record anything until you turn it on for a specific design. Logs stay on your computer and are never transmitted.

### Start the log

1. Open the Building Guide panel.
2. Expand **Usage log** beneath the current step.
3. Optionally enter a label under **Log name (optional)**.
4. Click **Start Log**.

Recording resumes automatically when you reopen the design on another day, and follows the design after **Save As**.

### Log contents

| Record | What is recorded |
|---|---|
| Session start | Drydock version, step-list version, operating system type, a random log ID, and the label you typed |
| Step events | When you opened the step, total open time, active work time, and whether you marked, skipped, or left it |
| Step snapshot | At the end of a step: part count, triangle count, design size, hull volume, and problem count |
| Your edits | Edit categories and counts (for example, "4 moves"), plus undo and redo counts |
| AI tool calls | Tool name, pass/fail status, duration, response size, whether it modified the design, and problems added or removed |
| Token usage | Token counts per model reported by Claude Code |

Every record carries a timestamp. Active work time pauses automatically after 5 minutes with no edits and no tool calls.

**Tokens** are recorded only when you run Claude Code inside the [AI Assistant pane](claude-pane.md). Claude Code counts tokens locally and shares totals with Drydock. If you have custom telemetry settings configured for Claude Code, Drydock leaves them untouched and omits token counts. Unknown counts are recorded as `unknown`, never `0`.

### Excluded data

- Your prompts, assistant replies, and terminal text.
- Tool arguments and return values (only tool names and response sizes are logged).
- Ship, file, folder, and account names.
- Logins, API keys, and passwords.
- Geometry, images, and textures.

The custom log label you enter is the only free-text field in the log. Avoid typing a secret ship name there.

### Log location

Click **Show Log File** in the panel to reveal your logs inside Drydock's `usage` settings folder: `%APPDATA%\Drydock\usage` on Windows and `~/.config/Drydock/usage` on Linux. Each log is a plain-text `.jsonl` file with a random filename that opens in any text editor.

The file builds.json in the same folder maps each log to its design and contains your design folders and filenames. If you share a log, share only the `.jsonl` file — never builds.json.

### Stop or delete the log

- **Turn Off Log** pauses recording and keeps the file. **Turn On Log** resumes it.
- **Delete Log…** permanently removes the `.jsonl` file after confirmation while leaving your ship and notes untouched.
- If you close an unsaved new design, the panel can no longer locate its log. Close Drydock and remove the file from the `usage` folder manually, or delete the entire folder to clear all logs.
