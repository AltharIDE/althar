import { codexLikeMeanings, fakeAgent, scenarios } from '../src/testing'
import { contract } from './contract'

contract({
  name: 'fake agent',
  transport: () => ({ _tag: 'InProcess', agent: fakeAgent({ steers: true }) }),
  cwd: '/tmp',
  modes: { ask: 'ask', readOnly: 'read-only' },
  permissions: codexLikeMeanings,
  model: { optionId: 'model', switchTo: 'large' },
  prompts: { short: scenarios.hello, long: scenarios.slow, command: scenarios.commandChoices, question: scenarios.questions },
  asks: 'form',
  steers: { prompt: scenarios.steered, words: 'Say the word steered.', answer: 'steered' },
})
