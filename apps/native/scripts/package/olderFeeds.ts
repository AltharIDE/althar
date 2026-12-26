import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { entriesOf } from '../../../desktop/scripts/feed.ts'
import { FEEDS } from '../../../desktop/scripts/feeds.ts'
import { assetOf, lastElectronOut } from './storeKnown.ts'

/*
 * What a native release says to an Althar that reads no feed of ours: that the last Electron version is the newest. Those read `latest*.yml`
 * on the latest release and nothing else (apps/desktop/src/main/updates/channel.ts), can't tell that a Linux is too old for the
 * native app, and couldn't open its store again. So a native release carries the last Electron release's own feeds under those
 * names, each file named where it is, in that release. They update to that version, which reads `althar*.yml` and goes on from there.
 *
 *   node scripts/package/olderFeeds.ts <folder>   # adds them to the release's files, together
 */

/** A feed of `tag`'s release, as another release carries it: its files are still that one's. */
export const from = (tag: string, feed: string): string => {
  const { files, path } = entriesOf(feed)
  if (files.length === 0 || path === null) throw new Error(`${tag} has a feed that names no file:\n${feed}`)
  if (!feed.startsWith(`version: ${tag.replace(/^v/, '')}\n`)) throw new Error(`${tag} has another version's feed:\n${feed}`)
  if ([path, ...files.map(({ url }) => url)].some((name) => name.includes('/')))
    throw new Error(`${tag}'s feed names a file elsewhere:\n${feed}`)
  // The updater puts the release's own address before a name, and `..` takes it to the other's.
  return feed.replace(/^(\s+- url|path): (\S+)$/gm, (_whole, key: string, name: string) => `${key}: ../${tag}/${name}`)
}

if (import.meta.main) {
  const [folder] = process.argv.slice(2)
  if (folder === undefined) throw new Error('Say the folder that holds every system’s files.')
  const last = lastElectronOut()
  const tag = last.tag_name
  // Every one is read before any is written.
  const said = FEEDS.map((name) => [name, from(tag, assetOf(last, name))] as const)
  for (const [name, feed] of said) writeFileSync(join(folder, name), feed)
  process.stdout.write(`An Althar older than ${tag}, the last Electron release, is told of that one.\n`)
}
