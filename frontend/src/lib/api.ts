import type { Paper, Shape } from './ticket/design';
// All calls to the service. Errors carry a sentence that can be shown as it is.

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
    /** The field a rule is about, and whose it is. */
    readonly field?: string,
    readonly organizer?: number,
  ) {
    super(message);
  }
}

let csrf = '';
let onSignedOut = () => {};

export function setCsrf(value: string) {
  csrf = value;
}

export function whenSignedOut(handler: () => void) {
  onSignedOut = handler;
}

/** `buyer`: the token of a shop account, which is a session of its own next to the administration's. */
export async function api<T = unknown>(path: string, method = 'GET', body?: unknown, buyer?: string): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method,
      headers: {
        ...(method === 'GET' ? {} : { 'content-type': 'application/json', 'x-csrf-token': buyer ?? csrf }),
      },
      body: method === 'GET' ? undefined : JSON.stringify(body ?? {}),
      signal: AbortSignal.timeout(20_000),
    });
  } catch {
    throw new ApiError('Keine Verbindung zum Server. Prüfen Sie das Netz und versuchen Sie es erneut.', 0);
  }
  const data = await response.json().catch(() => null);
  if (!response.ok) {
    // A shop account that ended says nothing about the administration.
    if (response.status === 401 && path !== '/login' && !path.startsWith('/shop/')) onSignedOut();
    throw new ApiError(data?.error ?? 'Der Server antwortet gerade nicht richtig. Bitte versuchen Sie es erneut.', response.status, data?.field, data?.organizer ?? undefined);
  }
  return data as T;
}

/** A file: a GET, or a POST with a body. */
export async function apiFile(path: string, body?: unknown): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method: body === undefined ? 'GET' : 'POST',
      headers: body === undefined ? {} : { 'content-type': 'application/json', 'x-csrf-token': csrf },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(20_000),
    });
  } catch {
    throw new ApiError('Keine Verbindung zum Server. Prüfen Sie das Netz und versuchen Sie es erneut.', 0);
  }
  if (!response.ok) {
    if (response.status === 401) onSignedOut();
    const data = await response.json().catch(() => null);
    throw new ApiError(data?.error ?? 'Der Server antwortet gerade nicht richtig. Bitte versuchen Sie es erneut.', response.status);
  }
  return response;
}

export interface Me {
  id: number;
  email: string;
  name: string;
  group_ids: number[];
  rights: string[];
  organizers: Organizer[];
  csrf: string;
  mcp_url: string;
}
export interface User {
  id: number;
  email: string;
  name: string;
  disabled: boolean;
  has_password: boolean;
  group_ids: number[];
}
export interface Group {
  id: number;
  name: string;
  rights: string[];
  members: number;
  organizer_id: number | null;
  organizer_name: string | null;
}
export interface Right {
  id: string;
  label: string;
  /** Whether a group of a single organizer may carry it. */
  organizer: boolean;
}
export interface Token {
  id: number;
  name: string;
  created_at: string;
  last_used_at: string | null;
  /** Connected by signing in, not with a copied key. */
  connection: boolean;
}

export interface Organizer {
  id: number;
  name: string;
  rights: string[];
}
export interface TicketType {
  id: number;
  name: string;
  price_cents: number;
  capacity: number | null;
  sold: number;
  description: string;
  early_price_cents: number | null;
  /** Empty without an early price. */
  early_until: string;
  add_on: boolean;
}
export interface EventSummary {
  paper: Paper;
  punch: Shape;
  id: number;
  name: string;
  starts_at: string;
  location: string;
  status: 'draft' | 'published';
  past: boolean;
  secret: boolean;
  sold: number;
  capacity: number | null;
}
export interface EventDetail {
  paper: Paper;
  punch: Shape;
  id: number;
  organizer_id: number;
  name: string;
  starts_at: string;
  location: string;
  status: 'draft' | 'published';
  past: boolean;
  max_per_order: number;
  summary: string;
  description: string;
  ends_at: string;
  address: string;
  secret: boolean;
  /** Where the shop shows it; for a secret event the only way in. */
  shop_link: string;
  ticket_types: TicketType[];
}

const euro = new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' });
export const formatPrice = (cents: number) => (cents === 0 ? 'kostenlos' : euro.format(cents / 100));
/** "129", "129,50" or "1.290,00 €" in cents; null when it is no amount. */
export function parsePrice(text: string): number | null {
  const plain = text.replace(/[€\s]/g, '');
  const match = plain.match(/^(\d{1,3}(?:\.\d{3})+|\d+)(?:,(\d{1,2}))?$/);
  if (!match) return null;
  return Number(match[1].replace(/\./g, '')) * 100 + Number((match[2] ?? '').padEnd(2, '0'));
}
const day = new Intl.DateTimeFormat('de-DE', { weekday: 'short', day: 'numeric', month: 'long', year: 'numeric' });
/** An event's start is the local time at its venue. */
export const formatStart = (value: string) => {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? '' : `${day.format(date)}, ${value.slice(11, 16)} Uhr`;
};

const longDay = new Intl.DateTimeFormat('de-DE', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
const hour = (value: string) => value.slice(11, 16).replace(/^0/, '');
/** The day of an event and its hours, e.g. "Samstag, 13. März 2027" and "9:00 bis 17:00 Uhr". */
export function eventTime(start: string, end: string): { day: string; hours: string } {
  const day = longDay.format(new Date(start));
  if (!end) return { day, hours: `${hour(start)} Uhr` };
  if (end.slice(0, 10) === start.slice(0, 10)) return { day, hours: `${hour(start)} bis ${hour(end)} Uhr` };
  return { day, hours: `${hour(start)} Uhr bis ${longDay.format(new Date(end))}, ${hour(end)} Uhr` };
}

const dateTime = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' });
export const formatTime = (value: string) => dateTime.format(new Date(value));

export interface MailTemplate {
  kind: string;
  label: string;
  when: string;
  subject: string;
  body: string;
  changed: boolean;
  placeholders: string[];
}
export interface Mails {
  configured: boolean;
  failed: number;
  templates: MailTemplate[];
}
export interface OrderRow {
  order_id: number;
  number: string;
  name: string;
  event: string;
  status: 'reserved' | 'paid' | 'cancelled' | 'expired';
  total_cents: number;
  received_cents: number;
  due_cents: number;
  reserved_until: string;
  paid_at: string | null;
  reminded_at: string | null;
  manage: boolean;
}
export interface Suggestion {
  order_id: number;
  number: string;
  name: string;
  total_cents: number;
  status: OrderRow['status'];
}
export interface Booking {
  id: number;
  booked_on: string;
  amount_cents: number;
  payer: string;
  purpose: string;
  kind: 'check' | 'unmatched';
  reason: string;
  suggestions: Suggestion[];
}
export interface Payments {
  open: OrderRow[];
  paid: OrderRow[];
  refunds: OrderRow[];
  review: Booking[];
  dismissed: Booking[];
  can_manage: boolean;
  can_import: boolean;
  mails: boolean;
}
export interface Imported {
  matched: number;
  review: number;
  unmatched: number;
  duplicates: number;
  ignored: number;
}
export interface InvoiceEntry {
  id: number;
  number: string;
  kind: 'invoice' | 'cancellation';
  total_cents: number;
  cancels: string | null;
  issued_at: string;
  buyer_name: string;
  event: string;
}

const money = new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' });
/** An amount of money; unlike `formatPrice`, nothing is "0,00 €". */
export const formatMoney = (cents: number) => money.format(cents / 100);
const shortDay = new Intl.DateTimeFormat('de-DE', { day: '2-digit', month: '2-digit', year: 'numeric', timeZone: 'Europe/Berlin' });
export const formatDay = (value: string) => shortDay.format(new Date(value));

export interface Point {
  /** Days before the event. */
  days: number;
  sold: number;
}
export interface ReportEvent {
  id: number;
  name: string;
  starts_at: string;
  past: boolean;
}
export interface Earlier {
  id: number;
  name: string;
  starts_at: string;
  capacity: number | null;
  sold: number;
  sold_same_time: number;
}
export type Tile = 'sold' | 'remaining' | 'comparison' | 'free' | 'open' | 'paid';
export interface CampaignLink {
  id: number;
  name: string;
  code: string;
  url: string;
  orders: number;
  tickets: number;
  /** Missing for who may not see orders. */
  cents: number | null;
}
export interface Report {
  events: ReportEvent[];
  event:
    | (ReportEvent & {
        days_left: number;
        sold: number;
        capacity: number | null;
        week: number | null;
        series: Point[];
        money: { open_cents: number; open_orders: number; paid_cents: number; paid_orders: number } | null;
      })
    | null;
  comparison: (Earlier & { series: Point[] }) | null;
  earlier: Earlier[];
  tiles: Tile[];
  /** The shown tiles that take two places. */
  wide: Tile[];
  available: Tile[];
  links: CampaignLink[];
  manage: boolean;
  weekly: { enabled: boolean; configured: boolean };
}
