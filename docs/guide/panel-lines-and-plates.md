# Panel lines and plates

Panel lines draw thin strips flush against the hull, while plates add raised armor or trim geometry. Both consume triangles, so place them after the hull shape is final.

## Panel lines

1. On the **Surface** tab under **Detailing**, click **Panel Lines** on the tool shelf.
2. Pick **Draw**: **Panel lines** to trace thin strips, or **Decal from hull** to outline an area and copy what sits inside it as a decal.
3. Click points along the hull (points snap to corners and edges).
4. Press **Enter** to finish, or **Backspace** to undo the last point.

To trace lines along existing mesh edges, select those edges in edit mode, open the tool, and click **Panel Lines from Edges**.

Adjust **Ink width**, **Opacity**, **Color**, and **Mirror** on the right. To revise existing lines later, select them and update those fields, or reopen the tool to drag their control points.

## Lines and their hull

Panel lines stay parented to the hull and move or reshape with it. Clicking once selects both together; double-clicking a line selects only the lines.

Under **Object › Panel Lines**, **Detach from Hull** turns them into an independent object. **Attach to Hull** binds lines—or any custom Mesh or Decal part resting on the hull—back onto it.

## Plates

1. On the **Model** tab in object mode, select the hull and click **Plates** on the tool shelf.
2. Click the hull where each plate belongs (keep clicking to place more).
3. Choose a **Plate shape** (**Rounded box** or **Ellipse**, with **Corner radius** for **Rounded box**) and a **Kind**: **Plate** creates sloped sides (tuned with **Wall angle**), while **Block** creates vertical sides (tuned with **Chamfer**). Set **Width**, **Height**, **Lift**, and **Sink**.
4. Click **Apply**.

Plates are created as a new Hull part so you can color and texture them independently.
