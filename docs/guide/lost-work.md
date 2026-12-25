# Lost work

## Crash or power cut

Open the design again. Drydock offers its copy of the unsaved work. Choose **Restore**, look at the ship, then save. The copy is made every 90 seconds, so at most the last moments are missing.

A design that never had a file is on the start page under **Recovered designs**.

You can also open the copy yourself. It is called `Name.recovery.SoH` and lies beside the design.

## Failed save

Leave the tab open and use **File › Save As…** with another folder. Then look for the cause:

- **Read-only file:** turn that off in the file's properties.
- **Folder protection:** controlled folder access in Windows Security can keep Drydock out of Documents. Allow Drydock there, or use a different folder.
- **File in use:** the game, a virus scanner or OneDrive has it open. Wait a moment and save again.

## Missing names and layers

Drydock keeps room names, part names, paint layers and the like inside the ship's file. A save in the game's designer drops them. The ship itself is whole.

Open the ship in Drydock and choose **Restore Notes**. Later, **File › Restore Notes…** lists the copies Drydock keeps on this PC. On another PC there are none, so take the file from before the game saved it.

## Moved design

The `textures` folder beside a design holds its original pictures and paint layers. Move both together. **Save As…** copies them for you.

## File changed outside

If another program changes the open file, Drydock offers two buttons. **Reload** opens the changed file. **Keep Open Version** stays with the ship you see. If you need both, keep the open version and save under another name.

## Unwanted changes

**Edit › Undo History…** lists the steps so far, and a click goes back to any of them. The list is gone once the tab is closed.
