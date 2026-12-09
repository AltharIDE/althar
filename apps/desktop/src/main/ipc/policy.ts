import type { WindowWorkspace } from '../../workspaces/workspaces'

export const workspacePartition = (workspace: WindowWorkspace): string | undefined => {
  if (workspace.kind === 'local') return undefined
  if (!/^home_[0-9a-f]{32}$/.test(workspace.workspace.workspaceId)) throw new Error('This workspace identity is invalid.')
  return `persist:althar-home-${workspace.workspace.workspaceId}`
}
/** What a permission is asked for, as Electron says it: a request names its media types, a check its one. */
export interface PermissionAsked {
  readonly mediaTypes?: ReadonlyArray<string>
  readonly mediaType?: string
}

/**
 * What a workspace's window may ask its session for, as this computer's own window may: to write the clipboard, so copying
 * its terminal's selection or a message works there too, and the microphone for audio alone, as dictation turns speech
 * into words on this computer before anything reaches the workspace. Never to read the clipboard, a camera or anything else.
 */
export const workspaceWindowAllows = (permission: string, asked: PermissionAsked = {}): boolean =>
  permission === 'clipboard-sanitized-write' ||
  (permission === 'media' &&
    (asked.mediaTypes !== undefined
      ? asked.mediaTypes.length > 0 && asked.mediaTypes.every((type) => type === 'audio')
      : asked.mediaType === 'audio'))
export const localServicesUnavailable =
  'This connection cannot use files, previews or credentials on this computer. Use a local window for them.'

/** A remote localhost URL names the host, never the desktop. Preview forwarding is a separate capability. */
export const remoteExternalUrl = (text: string): string | null => {
  try {
    const url = new URL(text)
    if (url.protocol !== 'https:' || url.username !== '' || url.password !== '') return null
    const host = url.hostname.toLowerCase().replace(/^\[|\]$/g, '')
    if (
      host === 'localhost' ||
      host.endsWith('.localhost') ||
      host.endsWith('.local') ||
      host === '::' ||
      host === '::1' ||
      (!host.includes('.') && !host.includes(':')) ||
      (host.startsWith('fc') && host.includes(':')) ||
      (host.startsWith('fd') && host.includes(':')) ||
      host.startsWith('fe80:') ||
      host.startsWith('::ffff:')
    )
      return null
    const ipv4 = host.split('.').map(Number)
    if (ipv4.length === 4 && ipv4.every((part) => Number.isInteger(part) && part >= 0 && part <= 255)) {
      const [a, b] = ipv4
      if (a === 0 || a === 10 || a === 127 || (a === 169 && b === 254) || (a === 172 && b! >= 16 && b! <= 31) || (a === 192 && b === 168))
        return null
    }
    return url.toString()
  } catch {
    return null
  }
}
