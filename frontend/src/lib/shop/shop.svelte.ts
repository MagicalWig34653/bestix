// The public shop: its data, the buyer's selection and the task of the bot protection.
import type { Paper, Shape } from '../ticket/design';
import { api } from '$lib/api';

export interface ShopOrganizer {
  id: number;
  name: string;
  imprint_url: string;
  privacy_url: string;
}
export interface Front {
  organizer: ShopOrganizer;
  events: { id: number; name: string; starts_at: string; location: string; from_cents: number | null; sold_out: boolean; paper: Paper; punch: Shape }[];
}
export interface ShopTicket {
  id: number;
  name: string;
  price_cents: number;
  /** What a guest pays; differs for early buyers and members of a customer group. */
  regular_cents: number;
  remaining: number | null;
  description: string;
  /** Set while the price is the early one: its last day. */
  early_until: string | null;
  /** Sold only once per normal ticket. */
  add_on: boolean;
}
export interface ShopEvent {
  paper: Paper;
  punch: Shape;
  id: number;
  name: string;
  starts_at: string;
  location: string;
  summary: string;
  description: string;
  ends_at: string;
  address: string;
  max_per_order: number;
  /** False while the organizer cannot issue invoices yet. */
  open: boolean;
  address_from_cents: number;
  organizer: ShopOrganizer;
  ticket_types: ShopTicket[];
}
export interface Confirmation {
  status: 'reserved' | 'paid' | 'expired' | 'cancelled';
  total_cents: number;
  reserved_until: string;
  email: string;
  items: { name: string; quantity: number; unit_price_cents: number }[];
  event: { id: number; name: string; starts_at: string; location: string; paper: Paper; punch: Shape };
  organizer: ShopOrganizer;
  has_invoice: boolean;
  payment: { recipient: string; iban: string; bic: string; reference: string; qr_svg: string | null } | null;
}

const blank = () => ({
  event: 0,
  quantities: {} as Record<number, number>,
  name: '',
  email: '',
  company: false,
  companyName: '',
  street: '',
  postalCode: '',
  city: '',
  newsletter: false,
  /** 0: ordered privately. */
  companyId: 0,
  /** Codes of the links to secret events, so a reload on a later step still finds them. */
  codes: {} as Record<number, string>,
  /** Link of an earlier order, to buy an add-on afterwards. */
  earlierOrder: '',
});

const STORE = 'bestix-cart';
function stored() {
  try {
    return { ...blank(), ...JSON.parse(sessionStorage.getItem(STORE) ?? '{}') } as ReturnType<typeof blank>;
  } catch {
    return blank();
  }
}

/** What the buyer has chosen and typed; survives the steps and a reload, and ends with the browser tab. */
export const cart = $state(stored());

$effect.root(() => {
  $effect(() => {
    const value = JSON.stringify(cart);
    try {
      sessionStorage.setItem(STORE, value);
    } catch {
      // Storage is switched off: a reload then starts over.
    }
  });
});

/** Forgets choice and inputs after an order. */
export function emptyCart() {
  Object.assign(cart, { ...blank(), codes: cart.codes });
}

let firstHeading = true;
/** For the heading of a shop page: names the tab and, after a change of step, takes the focus there. */
export function pageHeading(node: HTMLElement, title: string) {
  document.title = title;
  if (!firstHeading) {
    node.tabIndex = -1;
    node.focus({ preventScroll: true });
  }
  firstHeading = false;
}

// Which campaign link led here. Only held in memory: no cookie and nothing stored on the device.
let link = { event: 0, code: '' };
export function cameThrough(event: number, code: string) {
  link = { event, code };
}
export function campaignFor(event: number) {
  return link.event === event ? link.code : '';
}

export function chooseEvent(id: number) {
  if (cart.event !== id) {
    cart.event = id;
    cart.quantities = {};
  }
}

export function selected(event: ShopEvent) {
  return event.ticket_types.map((t) => ({ ...t, quantity: cart.quantities[t.id] ?? 0 })).filter((t) => t.quantity > 0);
}

interface Task {
  challenge: string;
  nonce: number;
  solved: number;
}
let pending: Promise<Task> | null = null;

async function solve(): Promise<Task> {
  if (!crypto.subtle) throw new Error('Die Sicherheitsprüfung braucht eine sichere Verbindung (https).');
  const { challenge, bits } = await api<{ challenge: string; bits: number }>('/shop/challenge');
  const encoder = new TextEncoder();
  for (let n = 0; ; n += 128) {
    const hashes = await Promise.all(
      Array.from({ length: 128 }, (_, i) => crypto.subtle.digest('SHA-256', encoder.encode(`${challenge}:${n + i}`))),
    );
    const i = hashes.findIndex((h) => Math.clz32(new DataView(h).getUint32(0)) >= bits);
    if (i !== -1) return { challenge, nonce: n + i, solved: Date.now() };
  }
}

/** Starts the check early, so ordering does not have to wait for it. */
export function prepareTask(): Promise<Task> {
  pending ??= solve().catch((e) => {
    pending = null;
    throw e;
  });
  return pending;
}

export async function task(): Promise<Task> {
  let done = await prepareTask();
  // A task is valid for five minutes.
  if (Date.now() - done.solved > 4 * 60_000) {
    pending = null;
    done = await prepareTask();
  }
  return done;
}

export function dropTask() {
  pending = null;
}
