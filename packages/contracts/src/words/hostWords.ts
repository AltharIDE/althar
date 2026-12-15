import { words } from '@althar/words'

import type { CodeOf } from '../versions/errorCodes'

/*
 * What a client says of the codes about a code host or a tracker that carry facts into their words: a service that
 * said no, and a push its remote didn't take (errorWords.ts looks up the rest: accounts and the drafts of issues and
 * reviews). Each in the words the runtime said before codes.
 */

/** What a code host or tracker said no to, or why it couldn't be asked, by why, with the last line it said. */
export const connectorFailed = ({ why, service, said = '' }: CodeOf<'ConnectorFailed'>): string | undefined =>
  words.errors.host.connectorFailed[why]({ service, said })

/** A push its remote didn't take, by why. One a connection's sign-in pushed and its host refused, its home says. */
export const pushRefused = ({ why, remote, said = '', host = '', needs }: CodeOf<'PushRefused'>): string | undefined =>
  // Where the person's own git pushed, the host by name: GitLab, not origin/a-long-branch-name.
  words.errors.host.pushRefused[why]({ remote, said, host, where: host === '' ? remote : host, needs })
