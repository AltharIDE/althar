/* An agent's accounts and signing them in (features/accounts). */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

export const accounts = {
  agentAccounts: {
    /** The way to sign in with a folder already on that computer, by its name. */
    folderOn: (home: string) => `A folder on ${home}`,
    connectingGitHub: 'Connecting to GitHub…',
  },
  accountSignIn: {
    /** A new account's name until the person gives it one. */
    newName: (n: number) => `Account ${n}`,
    enterpriseHost: 'Enter your GitHub Enterprise hostname, such as company.ghe.com.',
    /** How long a one-time code still works. */
    minutes: (n: number) => `${number(n)} min`,
    /** A provider within an agent and what pays for it: OpenCode Go on a plan. */
    providerPaid: (provider: string, paid: string) => `${provider} ${paid}`,
  },
}
