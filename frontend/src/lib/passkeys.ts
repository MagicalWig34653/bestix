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

export interface CreationOptions {
  challenge: string;
  rp_id: string;
  rp_name: string;
  user_id: string;
  user_name: string;
  display_name: string;
  exclude: string[];
}
export interface RequestOptions {
  challenge: string;
  rp_id: string;
}

/** Lets the device create a passkey; the answer goes back to the service as it is, with a name added. */
export async function createPasskey(o: CreationOptions) {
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
  return {
    public_key: text(publicKey),
    authenticator_data: text(response.getAuthenticatorData()),
    client_data_json: text(response.clientDataJSON),
  };
}

/** Lets the person pick a passkey and signs the challenge with it. */
export async function usePasskey(o: RequestOptions) {
  const credential = (await navigator.credentials
    .get({ publicKey: { challenge: bytes(o.challenge), rpId: o.rp_id, userVerification: 'required', timeout: 60_000 } })
    .catch(explain)) as PublicKeyCredential;
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    credential_id: text(credential.rawId),
    authenticator_data: text(response.authenticatorData),
    client_data_json: text(response.clientDataJSON),
    signature: text(response.signature),
  };
}

export async function addPasskey(name: string, password: string) {
  const options = await api<CreationOptions>('/account/passkeys/challenge', 'POST', { password });
  await api('/account/passkeys', 'POST', { name, ...(await createPasskey(options)) });
}

export async function signInWithPasskey(): Promise<Me> {
  const options = await api<RequestOptions>('/login/passkey/challenge', 'POST');
  return api<Me>('/login/passkey', 'POST', await usePasskey(options));
}
