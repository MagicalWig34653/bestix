// All calls to the service. Errors carry a sentence that can be shown as it is.

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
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

export async function api<T = unknown>(path: string, method = 'GET', body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method,
      headers: {
        ...(method === 'GET' ? {} : { 'content-type': 'application/json', 'x-csrf-token': csrf }),
      },
      body: method === 'GET' ? undefined : JSON.stringify(body ?? {}),
      signal: AbortSignal.timeout(20_000),
    });
  } catch {
    throw new ApiError('Keine Verbindung zum Server. Prüfen Sie das Netz und versuchen Sie es erneut.', 0);
  }
  const data = await response.json().catch(() => null);
  if (!response.ok) {
    if (response.status === 401 && path !== '/login') onSignedOut();
    throw new ApiError(data?.error ?? 'Der Server antwortet gerade nicht richtig. Bitte versuchen Sie es erneut.', response.status);
  }
  return data as T;
}

export interface Me {
  id: number;
  email: string;
  name: string;
  group_ids: number[];
  rights: string[];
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
}
export interface Right {
  id: string;
  label: string;
}
export interface Token {
  id: number;
  name: string;
  created_at: string;
  last_used_at: string | null;
}

const dateTime = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' });
export const formatTime = (value: string) => dateTime.format(new Date(value));
