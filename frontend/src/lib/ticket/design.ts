/** Paper and punch of an event. The same names are accepted by `src/events.rs`. */
export const PAPERS = { mint: 'Mint', yellow: 'Gelb', rose: 'Rosa', blue: 'Blau' } as const;

export const PUNCHES = {
  star: { label: 'Stern', path: 'M12 1.8l3 6.7 7.3.8-5.4 4.9 1.5 7.2L12 17.8l-6.4 3.6 1.5-7.2L1.7 9.3 9 8.5z' },
  moon: { label: 'Mond', path: 'M15.5 2A10.5 10.5 0 1 0 22 15.7 8.8 8.8 0 0 1 15.5 2z' },
  leaf: { label: 'Blatt', path: 'M21.5 2.5C10 2 2.5 6.5 3 14.5c.1 2 .8 3.5 1.7 4.5L2.5 21.5l1.5 1 2-2.3c1 .7 2.5 1.2 4.3 1.2C18.5 21.5 22 13.5 21.5 2.5z' },
  heart: { label: 'Herz', path: 'M12 21.5C4 15.5 1.5 11.8 1.5 8A5.5 5.5 0 0 1 12 5.8 5.5 5.5 0 0 1 22.5 8c0 3.8-2.5 7.5-10.5 13.5z' },
  drop: { label: 'Tropfen', path: 'M12 1.5c5 6.3 7.5 9.8 7.5 13.2a7.5 7.5 0 0 1-15 0C4.5 11.3 7 7.8 12 1.5z' },
  bolt: { label: 'Blitz', path: 'M14.5 1.5 3.5 13.8h7L8.5 22.5l12-13h-7.3z' },
} as const;

export type Paper = keyof typeof PAPERS;
export type Shape = keyof typeof PUNCHES;

/** The paper and punch a new event gets when nobody chooses: the next ones in line. */
export const nextDesign = (events: number) => ({
  paper: (Object.keys(PAPERS) as Paper[])[events % Object.keys(PAPERS).length],
  punch: (Object.keys(PUNCHES) as Shape[])[events % Object.keys(PUNCHES).length],
});
