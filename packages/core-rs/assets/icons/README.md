# Drydock's icons for icon parts

Icon parts are the small marker parts in a design: beds, posts, parking spots, lights and the like. Drydock draws them in the 3D view with these icons by default. A Preferences › View switch, off by default, shows the game's own pictures instead.

Every drawing is original: nothing was traced from the game's pictures, from Lucide or from anyone else's art. The icons are under the repository's own licence (MIT, see `LICENSE` at the root).

## Files

Each part type has two files, named by the type's key:

- `<Key>.svg`: the source.
- `<Key>.png`: 128 x 128, RGBA with straight alpha, sRGB, with no gamma or color-profile chunk.

`contact-sheet.png` shows every icon at 32 and 64 px on the app's dark background, at 32 px on a light and a mid hull color, and at 128 px. It also shows spot samples with and without a commodity badge. Drydock doesn't load it.

## Style

- The glyphs follow Lucide's style, the family the app's own icons come from: a 24-unit grid, 2-unit strokes, round caps and joins, and no fills.
- Each glyph sits on a backing tile so it reads on light and dark hulls alike. The tile is a rounded square in `#1d1f22` with a 1-unit `#575b62` rim, and the line is `#f4f5f7`.
- The SVG's view box is `-2 -2 28 28`. The glyph stays on the 0-24 grid, and the tile runs from -1.5 to 25.5.
- Where one line has to pass behind another (the back card on the game table, the troop's shield, the pod in its cradle), the front shape is filled with the tile color. These are the only fills.
- Families share a motif so they can be told apart at a glance:
  - Berths are one bed with a mark above it.
  - The troop berth and the troop post both carry a shield.
  - Parking spots share four corner brackets, with the vehicle inside.
  - Placement spots stand on a floor arc.

## Commodity badge (item and vehicle spots)

An `ItemSpot` or `VehicleSpot` that holds a commodity shows it as a badge over the lower-right edge of its centered glyph. An empty spot shows no badge, so it looks like any other icon. The icon files never include the badge; Drydock's code draws it.

- **Where:** the square from (64, 64) to (124, 124) in the 128 px picture, 60 px across. Its right and bottom edges sit 4 px in from the picture's. As fractions of the icon's size, it runs from 0.5 to 0.969 across and down; on the SVG's grid, from 12 to 25.125.
- **Look:** a `#dfe2e6` backing with a `#1d1f22` rim (1/64 of the icon's size, at least 1 px) and corners rounded to 1/16 of the icon's size.
- **Picture:** the commodity is the game's own picture, scaled to fill 88% of the badge and centered.
- **Why light:** many of the game's pictures are dark and disappear on a dark badge.
- **Size limit:** at 32 px on screen the commodity is only a few pixels across. It reads from about 64 px.

## The icons

| Key | What the part marks | Icon |
| --- | --- | --- |
| `BerthCapt` | The captain's bed | Bed with a star |
| `BerthOfficer` | An officer's bed | Bed with two chevrons |
| `BerthCrew` | A crew member's bed | Plain bed |
| `BerthPassenger` | A passenger's bed | Bed with a suitcase |
| `BerthTroop` | A troop's bed | Bed with a shield |
| `TroopPost` | Where a troop stands guard | Standing person holding a shield |
| `CitizenPost` | Where a citizen stands or sits in a building | Standing person |
| `LivestockPost` | Where livestock stands | Animal, side view |
| `GameTable` | A table where people sit to play cards | Two fanned playing cards |
| `ItemSpot` | A spot that holds an item | Crate on a floor arc, with a commodity badge when it holds one |
| `VehicleSpot` | A spot that holds a vehicle | Steering wheel on a floor arc, with a commodity badge when it holds one |
| `GroundVehicleParkingSpot` | Where a ground vehicle parks | Car inside parking brackets |
| `SpaceVehicleParkingSpot` | Where a space vehicle parks | Small delta fighter inside parking brackets |
| `WaterVehicleParkingSpot` | Where a water vehicle parks | Boat on waves inside parking brackets |
| `RocketParkingSpot` | Where a rocket parks | Upright rocket inside parking brackets |
| `SpacecraftParkingSpot` | Where a spacecraft parks | Winged ship pointing right, inside parking brackets |
| `SpaceVehicleLauncher` | A launch pad for space vehicles | Fighter rising off a pad |
| `SpaceVehicleLandingSystem` | A runway that brings space vehicles back aboard | Runway with an arrow coming down onto it. Not drawn: a runway always shows the game's own runway picture, which is made for its long shape |
| `PodBay` | The base of a pod bay | Pod standing in its cradle |
| `ContrailEmitter` | A point a craft trails a contrail from | Point with three trailing lines |
| `LightBulb` | A light source | Light bulb |
| `Camera` | A remote camera's viewpoint | Security camera on a wall bracket |
| `Tree` | Where a tree grows on a site | Pine tree |
| `Shrub` | Where a shrub grows on a site | Low bush on the ground |
| `OldPlan` | A whole pre-Starship design carried inside the part | Sheet with a folded corner and a deck plan |
