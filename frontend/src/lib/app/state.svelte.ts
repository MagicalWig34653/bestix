// What the whole interface shares: display name, signed-in person, current page, colour scheme.
import { api, setCsrf, whenSignedOut, type Me } from '$lib/api';

export type Theme = 'system' | 'light' | 'dark';
const THEME_KEY = 'bestix-theme';
const ORGANIZER_KEY = 'bestix-organizer';
const darkMedia = window.matchMedia('(prefers-color-scheme: dark)');

function storedTheme(): Theme {
  try {
    const value = localStorage.getItem(THEME_KEY);
    if (value === 'light' || value === 'dark') return value;
  } catch {
    /* no storage */
  }
  return 'system';
}

function storedOrganizer(): number {
  try {
    return Number(localStorage.getItem(ORGANIZER_KEY) ?? 0);
  } catch {
    return 0;
  }
}

class App {
  name = $state('');
  me = $state<Me | null>(null);
  /** Set on an organizer's own domain: this page is their shop. */
  shop = $state<number | null>(null);
  route = $state(location.hash.slice(1) || '/');
  theme = $state<Theme>(storedTheme());
  private chosen = $state(storedOrganizer());
  /** Whose events are shown. */
  organizer = $derived(this.me?.organizers.find((o) => o.id === this.chosen) ?? this.me?.organizers[0] ?? null);
  /** A sentence for the next page, e.g. after publishing. */
  flash = $state('');
  /** Set by a page with input that leaving it would throw away. */
  unsaved: (() => boolean) | null = null;
  /** What waits for the answer whether that input may go. */
  pending = $state<(() => void) | null>(null);

  leave(go: () => void) {
    if (this.unsaved?.()) this.pending = go;
    else go();
  }

  chooseOrganizer(id: number) {
    this.chosen = id;
    try {
      localStorage.setItem(ORGANIZER_KEY, String(id));
    } catch {
      /* only for this page then */
    }
  }

  /** Whether the right holds for the chosen organizer. */
  may(right: string) {
    return this.organizer?.rights.includes(right) ?? false;
  }

  async refresh() {
    this.signedIn(await api<Me>('/me'));
  }

  constructor() {
    window.addEventListener('hashchange', () => {
      const to = location.hash.slice(1) || '/';
      if (to !== this.route && this.unsaved?.()) {
        // The page stays until the question is answered; the address says so too.
        history.replaceState(null, '', `#${this.route}`);
        this.leave(() => (location.hash = to));
      } else this.route = to;
    });
    darkMedia.addEventListener('change', () => this.paint());
    whenSignedOut(() => this.signedIn(null));
  }

  private paint() {
    const dark = this.theme === 'dark' || (this.theme === 'system' && darkMedia.matches);
    document.documentElement.classList.toggle('dark', dark);
  }

  setTheme(theme: Theme) {
    this.theme = theme;
    try {
      localStorage.setItem(THEME_KEY, theme);
    } catch {
      /* only for this page then */
    }
    this.paint();
  }

  rename(name: string) {
    this.name = name;
    document.title = name;
  }

  signedIn(me: Me | null) {
    this.me = me;
    setCsrf(me?.csrf ?? '');
  }

  can(right: string) {
    return this.me?.rights.includes(right) ?? false;
  }

  async start() {
    const meta = await api<{ app_name: string; shop: number | null }>('/meta');
    this.shop = meta.shop;
    // Buyers have no account: the shop asks for nothing about one.
    if (this.shop !== null || this.route.startsWith('/shop/')) return;
    this.rename(meta.app_name);
    try {
      this.signedIn(await api<Me>('/me'));
    } catch (e) {
      if ((e as { status?: number }).status !== 401) throw e;
    }
  }
}

export const app = new App();
