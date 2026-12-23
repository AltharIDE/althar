/** `name` in `place`, with what that computer puts between folders: `~\code\api` on Windows. */
export const under = (place: string, name: string): string => `${place}${place.includes('\\') ? '\\' : '/'}${name}`
