// What the whole interface shares: display name, signed-in person, current page, colour scheme.
import { api, setCsrf, whenSignedOut, type Me } from '$lib/api';

export type Theme = 'system' | 'light' | 'dark';
const THEME_KEY = 'bestix-theme';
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

class App {
  name = $state('');
  me = $state<Me | null>(null);
  route = $state(location.hash.slice(1) || '/');
  theme = $state<Theme>(storedTheme());

  constructor() {
    window.addEventListener('hashchange', () => (this.route = location.hash.slice(1) || '/'));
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
    this.rename((await api<{ app_name: string }>('/meta')).app_name);
    try {
      this.signedIn(await api<Me>('/me'));
    } catch (e) {
      if ((e as { status?: number }).status !== 401) throw e;
    }
  }
}

export const app = new App();
