// The buyer's account at the organizer of this shop: who is signed in and the calls made as them.
import { api, ApiError } from '$lib/api';
import { createPasskey, usePasskey, type CreationOptions, type RequestOptions } from '$lib/passkeys';

export interface Address {
  name: string;
  street: string;
  postal_code: string;
  city: string;
}
export interface Member {
  id: number;
  email: string;
  name: string;
  role: 'admin' | 'member' | 'invited';
  me: boolean;
}
export interface Company extends Address {
  id: number;
  /** The own number among the members, also before accepting. */
  me: number;
  role: 'admin' | 'member' | 'invited';
  members: Member[];
}
export interface Account extends Address {
  email: string;
  newsletter: boolean;
  group: string | null;
  csrf: string;
  /** Signed in just now: a passkey can be added. */
  fresh: boolean;
  companies: Company[];
  passkeys: { id: number; name: string; created_at: string; last_used_at: string | null }[];
}
export interface Payment {
  recipient: string;
  iban: string;
  bic: string;
  reference: string;
  qr_svg: string | null;
}
export interface AccountOrder {
  id: number;
  status: 'reserved' | 'paid' | 'expired' | 'cancelled';
  total_cents: number;
  reserved_until: string;
  created_at: string;
  event: { id: number; name: string; starts_at: string; location: string };
  company: string | null;
  items: { name: string; quantity: number; unit_price_cents: number }[];
  invoice: string | null;
  cancellation: string | null;
  payment: Payment | null;
}

class Buyer {
  organizer = $state(0);
  /** null: a guest. */
  account = $state<Account | null>(null);
  /** Whether the service has been asked. */
  known = $state(false);
  private asking: Promise<void> | null = null;

  private path = (rest: string) => `/shop/${this.organizer}/account${rest}`;

  /** Asks who is signed in at this organizer. */
  load(organizer: number): Promise<void> {
    if (organizer !== this.organizer) {
      this.organizer = organizer;
      this.account = null;
      this.known = false;
      this.asking = null;
    }
    this.asking ??= this.refresh().catch((e) => {
      this.asking = null;
      throw e;
    });
    return this.asking;
  }

  async refresh() {
    try {
      this.account = await api<Account>(this.path(''));
    } catch (e) {
      if (!(e instanceof ApiError) || e.status !== 401) throw e;
      this.account = null;
    }
    this.known = true;
  }

  /** A call as the signed-in buyer; a session that ended shows the sign-in again. */
  async call<T = unknown>(rest: string, method = 'GET', body?: unknown): Promise<T> {
    try {
      return await api<T>(this.path(rest), method, body, this.account?.csrf);
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) this.account = null;
      throw e;
    }
  }

  file = (order: number, name: 'invoice' | 'cancellation' | 'tickets') => `/api${this.path(`/orders/${order}/${name}`)}`;

  private signedIn(account: Account) {
    this.account = account;
    this.known = true;
    this.asking = Promise.resolve();
  }

  async requestMail(email: string): Promise<string> {
    return (await api<{ request: string }>(this.path('/login'), 'POST', { email })).request;
  }

  async signInWithCode(request: string, code: string) {
    this.signedIn(await api<Account>(this.path('/login/code'), 'POST', { request, code }));
  }

  async signInWithLink(token: string) {
    this.signedIn(await api<Account>(this.path('/login/link'), 'POST', { token }));
  }

  async signInWithPasskey() {
    const options = await api<RequestOptions>(this.path('/login/passkey/challenge'), 'POST');
    this.signedIn(await api<Account>(this.path('/login/passkey'), 'POST', await usePasskey(options)));
  }

  async addPasskey(name: string) {
    const options = await this.call<CreationOptions>('/passkeys/challenge', 'POST');
    await this.call('/passkeys', 'POST', { name, ...(await createPasskey(options)) });
    await this.refresh();
  }

  async signOut() {
    await this.call('/logout', 'POST');
    this.account = null;
  }

  async remove() {
    await this.call('', 'DELETE', { confirm: true });
    this.account = null;
  }
}

export const buyer = new Buyer();
