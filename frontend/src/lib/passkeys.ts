// Passkeys in the browser: turns the service's text form into what the WebAuthn API wants and back.

import { api, type Me } from './api';

export const passkeysSupported = () => typeof window.PublicKeyCredential === 'function';

export interface Passkey {
  id: number;
  name: string;
  created_at: string;
  last_used_at: string | null;
}

const bytes = (text: string) => Uint8Array.from(atob(text.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));
const text = (data: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(data)))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');

/** The browser's own errors are technical and English; say what a person can do instead. */
function explain(e: unknown): never {
  const name = e instanceof DOMException ? e.name : '';
  if (name === 'NotAllowedError' || name === 'AbortError') throw new Error('Abgebrochen. Es wurde nichts geändert.');
  if (name === 'InvalidStateError') throw new Error('Auf diesem Gerät gibt es schon einen Passkey für dieses Konto.');
  if (name === 'SecurityError') throw new Error('Passkeys gehen nur, wenn die Seite über ihren Namen mit https geöffnet ist.');
  if (name === 'NotSupportedError') throw new Error('Dieses Gerät kann hier keinen Passkey anlegen.');
  throw e;
}

export async function addPasskey(name: string, password: string) {
  const o = await api<{
    challenge: string;
    rp_id: string;
    rp_name: string;
    user_id: string;
    user_name: string;
    display_name: string;
    exclude: string[];
  }>('/account/passkeys/challenge', 'POST', { password });
  const credential = await navigator.credentials
    .create({
      publicKey: {
        challenge: bytes(o.challenge),
        rp: { id: o.rp_id, name: o.rp_name },
        user: { id: bytes(o.user_id), name: o.user_name, displayName: o.display_name },
        pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
        authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
        excludeCredentials: o.exclude.map((id) => ({ type: 'public-key' as const, id: bytes(id) })),
        timeout: 60_000,
      },
    })
    .catch(explain);
  const response = (credential as PublicKeyCredential).response as AuthenticatorAttestationResponse;
  const publicKey = response.getPublicKey();
  if (!publicKey) throw new Error('Dieses Gerät kann hier keinen Passkey anlegen.');
  await api('/account/passkeys', 'POST', {
    name,
    public_key: text(publicKey),
    authenticator_data: text(response.getAuthenticatorData()),
    client_data_json: text(response.clientDataJSON),
  });
}

export async function signInWithPasskey(): Promise<Me> {
  const o = await api<{ challenge: string; rp_id: string }>('/login/passkey/challenge', 'POST');
  const credential = (await navigator.credentials
    .get({ publicKey: { challenge: bytes(o.challenge), rpId: o.rp_id, userVerification: 'required', timeout: 60_000 } })
    .catch(explain)) as PublicKeyCredential;
  const response = credential.response as AuthenticatorAssertionResponse;
  return api<Me>('/login/passkey', 'POST', {
    credential_id: text(credential.rawId),
    authenticator_data: text(response.authenticatorData),
    client_data_json: text(response.clientDataJSON),
    signature: text(response.signature),
  });
}
