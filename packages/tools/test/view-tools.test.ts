// SPDX-License-Identifier: MIT
// What the user's window shows, for Claude: get_selection, and render_view from the window's camera.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session, type WindowView } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools, viewTools } from '../src/index';
import { TAB_CUT_REFUSAL } from '../src/tools/see';

/** The app's sample design: Hull #1, a 20 x 40 x 10 ft box, and Mesh #2 "Fin", a 2 x 4 x 4 ft box beside it. */
function sampleBytes(): Uint8Array {
  const { design } = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
    api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }, undefined, { group: 'Fin' }),
  ]);
  return api.saveDesign(design);
}
const sample = sampleBytes();

/** The tool list on this branch before the view tools came, with the tools later plans added (Surface B Task 1: the UV edits and uv_islands; Task 2: the UV edits on islands and corners, render_u_v and atlas_textures). */
const BEFORE = [
  'new_design', 'open_design', 'save_design', 'undo', 'redo', 'history', 'get_design_summary', 'list_parts', 'get_part', 'list_faces', 'measure', 'check_rooms_in_hull', 'check',
  'explain_problem', 'list_part_types', 'describe_part_type', 'measure_surface', 'list_cuts', 'check_crew_route', 'list_routes', 'list_station_sets', 'list_crew_spots', 
  'set_station_set', 'save_route', 'delete_route', 'delete_broken_records', 'bake_room_light', 'clear_baked_light', 'fix_dim_room',
  // Interior I1: rooms, joints and what rooms are used for, by name. add_room, edit_room, delete_room, add_lift and generate_walk_paths are theirs now.
  'list_rooms', 'preview_room', 'add_room', 'add_room_from_hull', 'add_platform', 'set_room_edges', 'set_room_shape', 'set_room', 'set_part_room', 'regenerate_inner_walls', 'move_rooms', 'resize_room', 'split_room', 'merge_rooms', 'delete_room', 'take_over_room', 'fix_room', 'fit_walked_space', 'try_ship_in_room', 'pull_room_wall', 'convert_room_to_shape', 'duplicate_rooms', 'array_rooms', 'arrange_in_room', 'room_cost',
  'join_rooms', 'set_room_joint', 'delete_room_joint', 'rejoin_rooms', 'add_corridor', 'add_steps', 'add_lift', 'set_lift', 'add_entrance', 'add_station_or_berth', 'set_firing_point', 'attach_to_object', 'set_collision', 'generate_walk_paths',
  'render_view', 'see_section', 'see_join', 'see_before_after', 'see_loft_sections', 'see_beside_reference', 'measure_between_parts', 'unite_parts', 'replace_loft', 'add_raw_part', 'duplicate_part', 'duplicate_linked',
  'transform_parts', 'transform_design', 'move_turret_piece', 'set_part_settings', 'set_door_or_gear_state', 'hide_or_lock_parts', 'set_path_ends', 'set_operator_place', 'set_face_attributes',
  'replace_geometry', 'shade_parts_smooth', 'shade_parts_flat', 'project_part_u_v', 'set_design_properties', 'set_palette_slot', 'rename_texture', 'set_texture_kind', 'move_palette_slot', 'merge_palette_slots', 'free_palette_slot', 'pin_palette_slot', 'start_texture_layers', 'remove_layer', 'move_layer', 'resize_texture_layers', 'commit_texture', 'commit_all_textures', 'unwrap', 'mark_seams', 'seams_from_angle', 'clear_pending_seams', 'pin_u_vs', 'pack_islands', 'stitch_u_vs', 'weld_u_vs', 'flip_u_vs', 'align_u_vs', 'snap_u_vs_to_texel', 'project_u_v', 'strip_u_v', 'set_texel_detail', 'set_follows_hull', 'set_own_texels', 'make_vanishing_door', 'make_canopy_window', 'set_canopy_window', 'wrap_rooms_in_hull', 'make_door', 'add_vanishing_door',
  'add_vanishing_gear', 'add_part_of_type', 'add_screen_plate', 'add_barrier_box', 'rebuild_room_void',
  'set_raw_lift_stops', 'add_door_to_raw_rooms', 'add_boarding_ramp', 'add_ramp_path', 'add_window', 'add_windscreen', 'fix_problem', 'revert_prop_overrides', 'duplicate_placed_props', 'scale_ship', 'fit_volumes', 'set_station_pads',
  'auto_u_v', 'transform_u_v', 'split_faces_lengthwise', 'set_u_vs', 'atlas_u_v', 'set_effect_u_v', 'apply_look', 'paint_faces', 'set_corner_glow', 'set_effect_intensity', 'set_system_effect', 'add_section_loft', 'add_loft_by_corners', 'edit_loft', 'remake_from_sections', 'set_follows_loft', 'keep_on_both_sides', 'add_shape', 'set_primitive', 'convert_to_loft', 'set_shape_points', 'set_shape_lines', 'set_shape_areas', 'set_line_default', 'change_or_remove_cut', 'slice_part', 'cut_part',
  'add_plates', 'loop_cut', 'push_pull', 'inset', 'subdivide_parts', 'bevel_edges', 'fillet_parts', 'symmetrize_part', 'array_part', 'bridge_openings', 'deform_part',
  'decimate_parts', 'shell_part', 'move_elements', 'merge_points', 'merge_by_distance', 'dissolve', 'delete_elements', 'extrude_edges', 'join_faces', 'join_flat_faces', 'slide_elements', 'knife_cut', 'conform_to_surface', 'join_parts', 'separate_parts', 'edit_with_symmetry', 'detach_room_part', 'sync_room_groups', 'shade_faces', 'mark_edges', 'group_rooms', 'group_parts', 'set_group', 'ungroup', 'make_gear', 'set_gear_motion', 'take_gear_apart', 'put_back_gear', 'set_gear_step', 'mirror_gear', 'place_on', 'set_prop_foot', 'change_part_type', 'extract_face_to_part', 'set_part_group', 'apply_edits', 'list_assemblies', 'delete_part', 'copy_parts_to_point', 'import_mesh', 'compare_with_reference', 'place_kit', 'plan_textures', 'paint_atlas_sheet',
  'hull_volume', 'memory_breakdown', 'find_shape_faults', 'add_texture', 'preview_texture_import', 'apply_texture', 'pack_palette', 'replace_texture_image', 'palette_report', 'add_layer', 'set_layer', 'set_layer_image',
  'list_sheets_and_marks', 'set_trim_sheet', 'mark_strips', 'map_to_strip', 'snap_u_vs_to_strip', 'copy_to_other_side', 'add_screen', 'set_screen_style', 'design_colors', 'render_texture', 'add_lettering', 'set_lettering', 'place_decal', 'copy_to_decal', 'make_ship_light', 'add_panel_lines', 'edit_panel_lines', 'draw_picture', 'uv_islands', 'render_u_v', 'atlas_textures', 'measure_reference', 'list_references', 'read_reference', 'add_or_change_reference', 'add_reference_from_url', 'list_sketches', 'set_sketch', 'remove_sketch', 'keep_symmetric', 'systems_report', 'set_parts_quality', 'set_volumes', 'list_modules', 'swap_module', 'list_crew_roles', 'suggest_hull_volume', 'finalize_design', 'gear_info', 'preview_gear', 'find_hinge_line', 'make_turret', 'set_turret', 'edit_turret_piece', 'check_turret_arcs', 'unlink_part', 'list_props', 'place_prop', 'make_prop_local', 'reload_library', 'relocate_library', 'define_prop', 'save_room_to_library', 'place_saved_room', 'name_part', 'hide_elements', 'walk_crew', 'run_script', 'get_guide', 'tool_help',
];

const camera: WindowView['camera'] = { eye: [0, -100, 20], target: [0, 0, 0], up: [0, 0, 1], fovDeg: 60, orthoHeight: null };

let base: string;
let doc: ReturnType<typeof api.DesignDocument.load>;
let s: Session;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-view-'));
  doc = api.DesignDocument.load(sample);
  s = new Session(rootedFiles(base));
  s.attach(doc, null, { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const run = (name: string, args: unknown) => {
  const t = [...tools, ...viewTools].find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(s, args);
};

describe('render_view and surface effects', () => {
  /** The sample with a maneuver strip over the hull's top, its effect frame laid over it, on a fresh session. */
  function withStrip(): void {
    let d = api.loadDesign(sample);
    const r = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.box([-6, -6, 5], [6, 6, 5.5]) }));
    const id = (r.change as unknown as { added: number[] }).added[0]!;
    d = api.applyEdit(r.design, api.tieToSystem([{ part: id }], 'maneuver')).design;
    doc = api.DesignDocument.load(api.saveDesign(d));
    s = new Session(rootedFiles(base));
    s.attach(doc, null, { companionUnreadable: false });
  }

  it('render_view takes effects and effect_time', async () => {
    withStrip();
    const o = { view: 'top', look: 'edit', size: 128 } as const;
    const high = await run('render_view', { ...o, effects: 'high', effect_time: 7.2 });
    expect(high.images![0]!.png).toEqual(api.render(doc.design, { ...o, effects: 'high', effectTime: 7.2 }));
    const off = await run('render_view', { ...o, effects: 'off' });
    expect(off.images![0]!.png).toEqual(api.render(doc.design, { ...o, effects: 'off' }));
    expect(Buffer.compare(Buffer.from(high.images![0]!.png), Buffer.from(off.images![0]!.png))).not.toBe(0);
    await expect(run('render_view', { ...o, effects: 'bright' })).rejects.toThrow(/effects/);
    await expect(run('render_view', { ...o, effect_time: -2 })).rejects.toThrow(/effect_time/);
  });

  it('render_view draws the furniture and the ship states the game shows', async () => {
    const d = api.applyEdit(api.loadDesign(sample), api.addPartOfType('ConsoleHelm' as never, { at: [0, 0, 30], facing: [0, 1, 0] } as never)).design;
    doc = api.DesignDocument.load(api.saveDesign(d));
    s = new Session(rootedFiles(base));
    s.attach(doc, null, { companionUnreadable: false });
    const o = { view: 'top', size: 128 } as const;
    const plain = await run('render_view', o), png = (r: typeof plain): Uint8Array => r.images![0]!.png;
    expect(png(await run('render_view', { ...o, models: false }))).toEqual(png(plain));
    expect(plain.text).not.toContain('ConsoleHelm');
    expect((await run('render_view', { ...o, models: true })).text).toContain('ConsoleHelm');
    // Both have the drive on and no surface effect shown, so the bubble alone tells them apart.
    const [damaged, shields] = [await run('render_view', { ...o, effects: 'off', ship_state: 'damaged' }), await run('render_view', { ...o, effects: 'off', ship_state: 'shields' })];
    expect(png(shields)).not.toEqual(png(damaged));
    expect((await run('render_view', { ...o, look: 'edit', models: true })).text).toMatch(/show on a ship only/);
    await expect(run('render_view', { ...o, damage: 2 })).rejects.toThrow(/damage/);
    await expect(run('render_view', { ...o, alert: 'blue' })).rejects.toThrow(/alert/);
    await expect(run('render_view', { ...o, ship_state: 'landed' })).rejects.toThrow(/ship_state/);
  });

  it("render_view names a Sketch's miss reason", async () => {
    let d = api.loadDesign(sample);
    d = api.applyEdit(d, api.addPartOfType('Sketch' as never, { at: [0, 0, 30], facing: [0, 0, 1] } as never)).design;
    const id = d.parts.at(-1)!.id, stored = join(base, 'gone.png');
    const text = new Uint8Array(4 + 2 * stored.length);
    const v = new DataView(text.buffer);
    v.setUint32(0, 2 * stored.length);
    [...stored].forEach((c, i) => v.setUint16(4 + 2 * i, c.charCodeAt(0)));
    d = { ...d, parts: d.parts.map((p) => (p.id === id ? { ...p, suffix: text } : p)) } as api.Design;
    doc = api.DesignDocument.load(api.saveDesign(d));
    s = new Session(rootedFiles(base));
    s.attach(doc, null, { companionUnreadable: false });
    const r = await run('render_view', { view: 'top', look: 'edit', size: 64 });
    expect(r.text).toContain(api.sketchMissWhy('missing'));
  });
});

describe('the window tools', () => {
  it('get_selection names the parts and refuses without a window', async () => {
    s.view = { selection: { parts: [1, 2, 99], active: 2 }, camera };
    expect((await run('get_selection', {})).text).toBe('The user has selected parts 1 (Hull) and 2 (Mesh, group "Fin"); the last one picked is 2.');
    s.view = { selection: { parts: [], active: null }, camera }; expect((await run('get_selection', {})).text).toBe('Nothing is selected in the window.');
    s.view = { selection: { parts: [99], active: 99 }, camera }; expect((await run('get_selection', {})).text).toBe('Nothing is selected in the window.');
    s.view = { selection: { parts: [2], active: 2 }, camera };
    expect((await run('get_selection', {})).text).toBe('The user has selected part 2 (Mesh, group "Fin"); the last one picked is 2.');
    s.view = null; await expect(run('get_selection', {})).rejects.toThrow("get_selection: there is no window here; it works when Claude Code is connected to the Drydock app.");
  });

  it('render_view window uses the user\'s camera and highlights their selection', async () => {
    s.view = { selection: { parts: [2], active: 2 }, camera: { eye: [0, -120, 30], target: [0, 0, 0], up: [0, 0, 1], fovDeg: 50, orthoHeight: null } };
    const r = await run('render_view', { view: 'window' });
    expect(r.text.startsWith("Rendered the user's view.")).toBe(true);
    expect(r.images![0]!.png).toEqual(api.render(doc.design, { view: { eye: [0, -120, 30], target: [0, 0, 0], up: [0, 0, 1], fovDeg: 50 }, highlight: [2], look: 'flight' }));
  });

  it('render_view takes a camera of its own and a look', async () => {
    const r = await run('render_view', { camera: { eye: [0, -120, 30], target: [0, 0, 0], orthoHeight: 60 }, look: 'edit', size: 256 });
    expect(r.images![0]!.png).toEqual(api.render(doc.design, { view: { eye: [0, -120, 30], target: [0, 0, 0], orthoHeight: 60 }, look: 'edit', size: 256 }));
  });

  it('render_view refuses window with views, camera with view, and an unknown look', async () => {
    s.view = { selection: { parts: [], active: null }, camera };
    await expect(run('render_view', { views: ['front', 'window'] })).rejects.toThrow(/render_view/);
    await expect(run('render_view', { view: 'front', camera: { eye: [0, -1, 0], target: [0, 0, 0] } })).rejects.toThrow(/render_view/);
    await expect(run('render_view', { views: ['front'], camera: { eye: [0, -1, 0], target: [0, 0, 0] } })).rejects.toThrow(/render_view/);
    await expect(run('render_view', { camera: { eye: [0, -1], target: [0, 0, 0] } })).rejects.toThrow(/render_view: camera/);
    await expect(run('render_view', { look: 'sunset' })).rejects.toThrow(/look/);
    s.view = null; await expect(run('render_view', { view: 'window' })).rejects.toThrow('render_view: there is no window to take the camera from; name a view');
  });

  it('render_view draws the design its problems are of, even when a hand edit lands during the check', async () => {
    const held: { resolve?: (r: api.CheckResult) => void } = {};
    s.checker = () => new Promise((r) => (held.resolve = r));
    const asked = doc.design;
    const p = run('render_view', { view: 'front', overlays: ['problems'] });
    doc.apply(api.commandOfEdits([api.transformParts([1], api.translation([5, 0, 0]))], 'Move'));   // the user, while the check runs
    const result = api.allChecks(asked);
    held.resolve!(result);
    const r = await p;
    expect(r.images![0]!.png).toEqual(api.render(asked, { view: 'front', overlays: ['problems'], problems: result.problems }));
  });

  it('get_selection keeps a long group name short', async () => {
    const d = api.applyEdits(doc.design, [api.addPartOfType('Mesh', { faces: api.box([30, 0, 0], [31, 1, 1]) }, undefined, { group: `${'G'.repeat(200)}` })]).design;
    const big = api.DesignDocument.load(api.saveDesign(d));
    s.attach(big, null, { companionUnreadable: false });
    s.view = { selection: { parts: [3], active: 3 }, camera };
    const text = (await run('get_selection', {})).text;
    expect(text.length).toBeLessThan(120);
    expect(text).toMatch(/^The user has selected part 3 \(Mesh, group "G+\.\.\."\); the last one picked is 3\.$/);
  });

  it('render_view says the look changes the lighting', () => {
    const t = [...tools].find((x) => x.name === 'render_view')!;
    expect(t.description).not.toMatch(/^Draws the open design as it looks in the game's Preview \(textured\)/);
    expect(t.description).toMatch(/unless look says otherwise/);
  });

  it('render_view with the problems overlay takes the problems from checkNow', async () => {
    let asked = 0; s.checker = async () => (asked++, api.allChecks(doc.design));
    await run('render_view', { view: 'front', overlays: ['problems'] }); expect(asked).toBe(1);
    await run('render_view', { views: ['front', 'top'], overlays: ['problems'] }); expect(asked).toBe(2);
    await run('render_view', { view: 'front' }); expect(asked).toBe(2);
  });

  it('render_view as_user leaves hidden parts out and says how many', async () => {
    doc.apply(api.commandOf(api.setPartFlags([2], { hidden: true })));
    const drawn = await run('render_view', { view: 'top', size: 96 });
    expect(drawn.text).toMatch(/Mesh: 1/);
    expect(drawn.text).not.toMatch(/left out/);
    const mine = await run('render_view', { view: 'top', size: 96, as_user: true });
    expect(mine.text).not.toMatch(/Mesh: 1/);
    expect(mine.text).toMatch(/1 hidden part was left out/);
    expect((await run('render_view', { view: 'top', size: 96, as_user: false })).text).toMatch(/Mesh: 1/);
  });

  it("render_view as_user follows the window's local view: the parts outside it are left out and counted", async () => {
    s.view = { selection: { parts: [1], active: 1 }, camera, localView: [1] };
    const mine = await run('render_view', { view: 'window', size: 96, as_user: true });
    expect(mine.text).not.toMatch(/Mesh: 1/);
    expect(mine.text).toMatch(/1 part outside the user's local view was left out/);
    // Without as_user, or with local view off, every part is drawn.
    expect((await run('render_view', { view: 'window', size: 96 })).text).toMatch(/Mesh: 1/);
    s.view = { selection: { parts: [1], active: 1 }, camera, localView: null };
    expect((await run('render_view', { view: 'window', size: 96, as_user: true })).text).toMatch(/Mesh: 1/);
  });

  it("render_view draws in wireframe or face orientation when asked, and as_user takes the window's display (X-Ray as solid)", async () => {
    const wire = await run('render_view', { view: 'top', size: 96, display: 'wireframe' });
    expect(wire.text).toMatch(/wireframe/);
    expect((await run('render_view', { view: 'top', size: 96, display: 'face_orientation' })).text).toMatch(/face orientation/);
    expect((await run('render_view', { view: 'top', size: 96 })).text).not.toMatch(/wireframe|face orientation/);
    await expect(run('render_view', { view: 'top', size: 96, display: 'xray' })).rejects.toThrow(/display/);
    s.view = { selection: { parts: [], active: null }, camera, display: { shading: 'wireframe', xray: false, faceOrientation: false } };
    expect((await run('render_view', { view: 'window', size: 96, as_user: true })).text).toMatch(/wireframe/);
    expect((await run('render_view', { view: 'window', size: 96 })).text).not.toMatch(/wireframe/);
    s.view = { selection: { parts: [], active: null }, camera, display: { shading: 'solid', xray: true, faceOrientation: true } };
    const fo = (await run('render_view', { view: 'window', size: 96, as_user: true })).text;
    expect(fo).toMatch(/face orientation/);
    expect(fo).not.toMatch(/x-ray/i);
    s.view = { selection: { parts: [], active: null }, camera, display: { shading: 'solid', xray: true, faceOrientation: false } };
    expect((await run('render_view', { view: 'window', size: 96, as_user: true })).text).not.toMatch(/wireframe|face orientation|x-ray/i);
    // A display given wins over the window's.
    s.view = { selection: { parts: [], active: null }, camera, display: { shading: 'wireframe', xray: false, faceOrientation: false } };
    expect((await run('render_view', { view: 'window', size: 96, as_user: true, display: 'solid' })).text).not.toMatch(/wireframe/);
  });

  it("render_view's cut_height cuts with a level plane, and is refused with cutaway", async () => {
    let d = api.newDesign('spacecraft', 'Two floors');
    d = api.applyEdit(d, api.addRoom({ box: [[0, 0, 0], [20, 20, 10]] }, { name: 'Lower' })).design;
    d = api.applyEdit(d, api.addRoom({ box: [[10, 0, 12], [30, 20, 22]] }, { name: 'Upper' })).design;
    const two = api.DesignDocument.load(api.saveDesign(d));
    s.attach(two, null, { companionUnreadable: false });
    const h = await run('render_view', { view: 'top', size: 96, cut_height: 7.5 });
    expect(h.images![0]!.png).toEqual(api.render(two.design, { view: 'top', size: 96, clip: [{ normal: [0, 0, 1], offset: 7.5 }] }));
    await expect(run('render_view', { view: 'top', cut_height: 5, cutaway: true })).rejects.toThrow(/^render_view: give cut_height or cutaway/);
    // cutaway: false asks for no cut, so it goes with a height.
    expect((await run('render_view', { view: 'top', size: 96, cut_height: 7.5, cutaway: false })).images![0]!.png).toEqual(h.images![0]!.png);
    s.attach(doc, null, { companionUnreadable: false });
  });

  it("render_view window as_user follows the window's clip", async () => {
    const clip = [{ normal: [0, 0, 1] as api.Vec3, offset: 0 }];
    s.view = { selection: { parts: [], active: null }, camera, clip };
    const view = { eye: camera.eye, target: camera.target, up: camera.up, fovDeg: camera.fovDeg };
    const mine = await run('render_view', { view: 'window', size: 96, as_user: true });
    expect(mine.images![0]!.png).toEqual(api.render(doc.design, { view, size: 96, highlight: [], look: 'flight', clip }));
    expect(mine.images![0]!.png).not.toEqual(api.render(doc.design, { view, size: 96, highlight: [], look: 'flight' }));
    // Without as_user, or with no clip, nothing is cut.
    expect((await run('render_view', { view: 'window', size: 96 })).images![0]!.png).toEqual(api.render(doc.design, { view, size: 96, highlight: [], look: 'flight' }));
    s.view = { selection: { parts: [], active: null }, camera };
    expect((await run('render_view', { view: 'window', size: 96, as_user: true })).images![0]!.png).toEqual(api.render(doc.design, { view, size: 96, highlight: [], look: 'flight' }));
  });

  it("render_view refuses cut_height with window as_user while the tab is cut, and takes them otherwise", async () => {
    const clip = [{ normal: [0, 0, 1] as api.Vec3, offset: 0 }];
    s.view = { selection: { parts: [], active: null }, camera, clip };
    await expect(run('render_view', { view: 'window', size: 96, as_user: true, cut_height: 3 })).rejects.toThrow(TAB_CUT_REFUSAL);
    const view = { eye: camera.eye, target: camera.target, up: camera.up, fovDeg: camera.fovDeg };
    // Without as_user the tab's cut isn't used, so Claude's own is the only one.
    expect((await run('render_view', { view: 'window', size: 96, cut_height: 3 })).images![0]!.png)
      .toEqual(api.render(doc.design, { view, size: 96, highlight: [], look: 'flight', clip: [{ normal: [0, 0, 1], offset: 3 }] }));
    // A tab with no cut takes one.
    s.view = { selection: { parts: [], active: null }, camera, clip: [] };
    expect((await run('render_view', { view: 'window', size: 96, as_user: true, cut_height: 3 })).images![0]!.png)
      .toEqual(api.render(doc.design, { view, size: 96, highlight: [], look: 'flight', clip: [{ normal: [0, 0, 1], offset: 3 }] }));
  });

  it('the standalone tool list is as it was', () => {
    expect(tools.map((t) => t.name)).toEqual(BEFORE); expect(viewTools.map((t) => t.name)).toEqual(['get_selection']);
  });
});
