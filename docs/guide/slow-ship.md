# Slow ship

Increase your **Maneuver drive** volume under **Systems** › **Volumes and modules**. The readout directly beneath the slider shows acceleration. OpenShores classifies acceleration below 200 m/sec² as **SLOW** and 500 m/sec² or above as **FAST**.

Allocating roughly a quarter of your hull volume works well for most ships. If you already meet that mark and still feel sluggish, check your armor first.

## Slow in space

- **Power:** A larger drive draws more power. Open **Full report**; if any line reads **NEEDED to Meet Idle Demand**, add at least that much volume to **Power plant**.
- **Framework:** Extra drive volume pulls from **Framework** first, lowering structural hit points. Lower another slider by the same amount to keep your current hits.
- **Armor:** Armor multiplies empty hull weight. Putting 5% of volume into armor doubles the empty hull weight; 10% triples it.
- **FTL drive:** Weight penalty hits small ships hardest. An FTL drive needs roughly a quarter of a 1,400 m³ hull, compared to about a tenth of a 5,000 m³ hull.

Turn rate scales with acceleration, so increasing maneuver drive volume also fixes sluggish turning.

## Enlarged hull

Enlarging a hull slows the ship down because the bigger hull is heavier and added volume starts unassigned. Clicking **Apply** puts all newly gained volume into **Framework**, so raise **Maneuver drive** afterward.

**Set starter volumes** allocates every system at once, but only appears while no system has any volume assigned.

## Slow in air

In the **Ship** section of **Systems**, set **Streamlining** to **Atmospheric** or better. In a home world's atmosphere, OpenShores brakes an **Unstreamlined** hull above 152 m/s and an **Atmospheric** hull above 215 m/s regardless of drive strength. Exceeding those speeds damages your ship.

## Slow lift-off

Vertical lift-off thrust is 16% of main acceleration. A report warning of **WEAK** lift-off means under 10 m/sec², which can prevent takeoff under standard gravity. Enlarge **Maneuver drive** to clear it.

## Fading thrust

When **Power plant** and **Maneuver drive** together exceed 100 m³, engines drift out of tune unless someone actively tunes them at an engineer station. Add an engineer station with a [berth and crew path](stations-and-crew.md).

## Ship quality

All performance numbers assume the tier selected in **Chosen quality**, and Preview flies at that same tier. Ships built from lower-quality components run slower, so set **Chosen quality** to match what you actually build with.
