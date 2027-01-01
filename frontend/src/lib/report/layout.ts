// The grid of the tiles, and what the page looked like last time, so that its placeholder has the same shape.
import type { Report, Tile } from '$lib/api';

export interface Arrangement {
  tiles: Tile[];
  /** Those that take two places. */
  wide: Tile[];
}

export const LABELS: Record<Tile, string> = {
  sold: 'Verkaufte Karten',
  remaining: 'Restzeit',
  comparison: 'Gegenüber früher',
  free: 'Freie Plätze',
  open: 'Noch nicht bezahlt',
  paid: 'Bezahlte Bestellungen',
};

// By the width of the list itself, in rem: one column with large text, two on a phone, three where there is room.
// Four normal tiles stand two by two, so that none is left alone.
export const columns = ({ tiles, wide }: Arrangement) =>
  `grid grid-cols-1 gap-3 @[20rem]:grid-cols-2 ${tiles.length === 4 && wide.length === 0 ? '' : '@[32rem]:grid-cols-3'}`;
export const span = (wide: boolean) => (wide ? '@[20rem]:col-span-2' : '');
export const card = 'flex min-w-0 flex-col rounded-xl bg-card p-4 shadow-sm ring-1 ring-border';
