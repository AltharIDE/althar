import type { Scenario } from '../src/index'

/*
 * The command line on this computer (ADR-048): over the profile's private socket while the person lets it in, where what is
 * the person's own stays in the window.
 */

const over = { over: 'the command line' } as const

export const commandLine: ReadonlyArray<Scenario> = [
  {
    name: 'the command line let in, doing what a client may and nothing that is the person’s, shut out, and let in afresh',
    seed: 'opened',
    steps: [
      { commandLine: true },
      { call: 'GetConnectionInfo', ...over },
      { call: 'ListProjects', keep: 'listed', ...over },
      { call: 'SetPostTeamReviews', with: { on: true }, refused: true, ...over },
      // What lets others in is made in the window alone, whoever asks here.
      { call: 'SetPhoneAccess', with: { on: true }, refused: true, ...over },
      { call: 'CreatePairingCode', with: {}, refused: true, ...over },
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, refused: true, ...over },
      { call: 'CreateTask', with: { projectId: '$listed.projects.0.id', title: 'Round it' }, ...over },
      // Said again, it is the same socket, and the client on it stays.
      { commandLine: true },
      { call: 'ListProjects', ...over },
      { commandLine: false },
      { commandLine: false },
      { commandLine: true },
      { call: 'ListProjects', ...over },
      { relaunch: 'quit' },
      // Off until the app says: nothing of the last launch's is left.
      { commandLine: false },
      { commandLine: true },
      { relaunch: 'crash' },
      { commandLine: false },
      { call: 'ListProjects' },
    ],
  },
]
