/** How long until the event, or that it is over. */
export const remaining = (days: number) => (days < 0 ? 'Vorbei' : days === 0 ? 'Heute' : days === 1 ? 'Noch 1 Tag' : `Noch ${days} Tage`);
/** A point of the sales curve, named by its distance to the event. */
export const before = (days: number) => (days === 0 ? 'Veranstaltungstag' : days === 1 ? '1 Tag vorher' : `${days} Tage vorher`);
export const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
