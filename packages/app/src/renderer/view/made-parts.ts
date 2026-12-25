// SPDX-License-Identifier: MIT
// What a step made, for what picks it afterward: without the parts that the core made for the other side of the ship, as what the user added stands on a
// form that is on both (ChangeEvent.across). Picked with the others they would be moved the same way, and not the mirrored way.
import type * as api from '@drydock-soh/core/api';

/** Those of `ids` that `change` made on the user's own side. */
export const onOwnSide = (change: api.ChangeEvent, ids: readonly number[]): number[] => ids.filter((id) => !change.across?.includes(id));

/** What `change` added, or changed where it added nothing, on the user's own side. */
export const madeParts = (change: api.ChangeEvent): number[] => onOwnSide(change, change.added?.length ? change.added : (change.changed ?? []));
