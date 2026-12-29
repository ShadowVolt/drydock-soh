# The Interior workspace: read this first

## How it stands
- **`session.ts` is the working half:** state, open tool, pointer, drawings, the floor's cut. It stands while the tab shows, and on any other tab for as long as a command (`with`), a tool or a form (`openForm`) needs it; then it ends by itself. Off the tab only the open tool has the pointer.
- **Tools and forms stand in the page's slot** (`ctx.slot`, ids `interior.*`), and outlast a change of tab. Two end with the tab, as the card waits for what they draw: `gravityCurve` and `roomPieces`.
- **`actions.ts` runs every command on every tab.** It acts on the picked rooms, else on the rooms the picked parts are of (`aim.ts`). Rooms and parts are never picked together, on any tab; the newest pick counts.
- **The shelf** (`shelf.ts`): a job's buttons with kinds are in `shelf-kinds.ts` (`shelf-layout.ts`, `shelf-furnish.ts`); what has none is in `jobs.ts`. The menu's groups are `shared/interior-menu.ts`.
- **The one column,** from the top: the open tool's options, the scene outliner (`outliner/scene-outliner.ts`; in Crew the crew), the card, and under it the panels of `jobs.ts`.
- **The card** (`column/card.ts`) is the same in every job. Its head is never folded; each row is a file of its own (`column/card-*.ts`) that says in a line what it is while it is closed (`CardRow.says`, null: not there) and works nothing out then (`foldedAway`). `openCardRow(id)` leads to one from elsewhere. A joint picked with no room it is of stands alone (`JointCard`).
- **A new switch on the card** goes through `setRooms` (`column/room-set.ts`), which sets it for every picked room in one step; `ofAll` says what they share.
- **What is drawn on** is a level plane (`level-surface.ts`): the floor shown, else one inside what the pointer is on (`place-tool.ts landOn`). `land-height.ts` has the rules for its height, `land-aim.ts` what the pointer's line passes, the key for the part behind and what shows of it (`LandMarks`). Every tool that begins a drawing lands through it, and `inside: false` leaves it on a floor. A room drawn from empty space stands on a hull that shows whole as well (`hands/new-room.ts`). The cut goes to the floor of the room that is picked (`InteriorState`, `floor-cut.ts`). It goes along that room's up; a room whose down turns isn't cut.
- **Looking in** is `look/`: the hull as glass (`ShipScene.setGlass`, by the button in the view's row), the rooms left out before a closed one, arrows of down, rooms without walls, the person. Which way is up for people is `view/room-down.ts`, and the step for how much is in the view `look/scale.ts`.
- **Standing in a room** is `stand-in.ts`, over `walk-bounds.ts` and `openings.ts`.

## Shared decisions
- **State.** `InteriorState` owns the picked rooms, the picked joint (`link`), the floor shown, the open tool, Snap and the newest list. `onChange` says what changed. Panels and the card's rows get it as `update(what)`; an empty set tells a row that it was opened or closed. Nothing keeps a copy.
- **Rooms or parts.** The picked parts are the window's `Selection`. Picking one kind clears the other.
- **Names.** A room is a `RoomId`: its key, or `read:81` for a found one. `roomRefOf` gives what the api takes.
- **Asking.** The page works nothing out. What stays on screen is followed (`Follower`); a single question is `host().interior({ kind, .. })`. A plain record may be read from `host().companion.rooms`. A new question is a row in `InteriorAsks` and a function in the worker's file for its area.
- **Changing.** Every edit to a room goes through `commitRooms`: it asks about a found room, takes it over in the same step, and says a refusal.
- **A drag** (head of `drag.ts`). Edits are worked out from the start. One preview is in flight; its answer is drawn, then the newest place is asked for. Release sends the same list once; back at the start it sends nothing. Esc, Ctrl+Z, a lost pointer, or anyone's step ends it. The worker lets the trial go (`trialEdits`), the page never holds one. Use `EditDrag`; the ghost ship uses `Newest`, as it has no edit.
- **The hands** (`hands/`). `under.ts` says what of a room the pointer is on (`api.roomGrab`, in the page), `ways.ts` turns the pointer into how far it was pulled, `hands.ts` runs the pull (one `pullRoom`) and picks what it made, `marks.ts` draws. `HeldThing` has what is pointed at, picked, held and made; read it there and keep no copy. Whoever picks a thing picks its room first.
- **Rooms under G, R, S and copies** are `hands/rooms-session.ts`, which the view asks through `view/session-subject.ts`; the window's Duplicate, Group and Unlink on rooms are `hands/room-actions.ts`.
- **Beside a preview**, marks and figures listen to `deps.previews`; ask for figures with `want`.
- **Tools** are opened by `state.openTool(id, with?)`. A path tool hands its path to `with.drawn`.
- **Pointer.** Presses reach the tab through the view's `ToolPointer`. `view-pane.ts` is at its line cap: add nothing there.
- **The game's parts** are one setting for the app (`ctx.gameParts`), off at first. `view/game-parts.ts` says which parts they are; the hull side uses the same.
- **Panels** update in place (`systems/dom.ts`); one with nothing to show sets `element.hidden`, and its group goes with it.
- **Words.** `text.ts` has them all, under `TEXT.interior`.
