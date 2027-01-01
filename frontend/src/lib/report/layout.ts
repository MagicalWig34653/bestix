// The grid of the tiles, and what the page looked like last time, so that its placeholder has the same shape.
import { formatDay, type Report, type ReportEvent, type Tile } from '$lib/api';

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

/** What the placeholder needs to know; kept in this browser only. */
export interface Shape extends Arrangement {
  /** The name of the next event; none while there is nothing to report. */
  name: string | null;
  /** What the lists to choose from showed: a long entry takes two lines. */
  picks: string[];
}

export const eventLabel = (e: Pick<ReportEvent, 'name' | 'starts_at'> & { past?: boolean }) =>
  `${e.name} · ${formatDay(e.starts_at)}${e.past ? ' (vorbei)' : ''}`;

const key = (organizer: number) => `bestix-report-${organizer}`;

export function remember(organizer: number, report: Report): Report {
  const shape: Shape = {
    tiles: report.tiles,
    wide: report.wide,
    name: report.event?.name ?? null,
    picks: [
      ...(report.event ? [eventLabel(report.event)] : []),
      ...(report.earlier.length ? [report.comparison ? eventLabel({ ...report.comparison, past: false }) : 'ohne Vergleich'] : []),
    ],
  };
  try {
    localStorage.setItem(key(organizer), JSON.stringify(shape));
  } catch {
    /* the placeholder takes the usual shape then */
  }
  return report;
}

export function recall(organizer: number, money: boolean): Shape {
  try {
    const shape = JSON.parse(localStorage.getItem(key(organizer))!) as Shape;
    if (Array.isArray(shape.tiles) && Array.isArray(shape.wide) && Array.isArray(shape.picks)) return shape;
  } catch {
    /* nothing kept */
  }
  const tiles = (Object.keys(LABELS) as Tile[]).slice(0, money ? 6 : 4);
  return { tiles, wide: [], name: '', picks: ['', ''] };
}
