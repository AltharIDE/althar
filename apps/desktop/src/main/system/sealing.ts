import { safeStorage } from 'electron'

import { keyringIsSafe, keyringUnavailable, sealFailure, sealWithPortal } from './keyring'
import type { Heard, RuntimeProcess } from '../runtimeProcess/runtimeProcess'

/*
 * The runtime's secrets, such as a code host's token, sealed and opened with
 * Electron's safeStorage as the runtime asks (`seal`, `open`): the runtime
 * keeps them sealed and never holds the key. In a Flatpak the app-specific
 * Secret portal key is preferred (`portal`), falling back only to a safe
 * session keyring; where there is no keyring, it fails as a missing keychain
 * would, rather than keep a secret in plain text (keyring.ts).
 */

export const answerSeals = (runtime: Pick<RuntimeProcess, 'hear'>, portal: boolean) => {
  /** Seals a secret for the runtime, or opens one it kept, and answers with the result or why not. */
  const seal: Heard = (message, child) => {
    if (message.requestId === undefined || typeof message.value !== 'string') return
    const { requestId, value } = message
    if (portal)
      return void sealWithPortal(message.type === 'seal', value, safeStorage, process.platform).then((reply) =>
        child.postMessage({ type: 'sealed', requestId, ...reply }),
      )
    // On Linux a keyring may be missing: Electron would fall back to plain text (basic_text), which is no seal at all, so it fails like a missing keychain would.
    const backend = process.platform === 'linux' ? safeStorage.getSelectedStorageBackend() : 'keychain'
    if (!safeStorage.isEncryptionAvailable() || !keyringIsSafe(process.platform, backend)) {
      // Marked: these words are the person's — the window shows them verbatim, and nothing else from here (words.ts).
      return child.postMessage({ type: 'sealed', requestId, error: keyringUnavailable(process.platform), keyring: true })
    }
    try {
      child.postMessage({
        type: 'sealed',
        requestId,
        value:
          message.type === 'seal'
            ? safeStorage.encryptString(value).toString('base64')
            : safeStorage.decryptString(Buffer.from(value, 'base64')),
      })
    } catch (error) {
      child.postMessage({ type: 'sealed', requestId, ...sealFailure(message.type === 'seal' ? 'seal' : 'open', error) })
    }
  }
  runtime.hear('seal', seal)
  runtime.hear('open', seal)
}
