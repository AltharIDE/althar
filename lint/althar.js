import { definePlugin } from 'vite-plus/lint/plugins'

import { noAgentIds } from './agents.js'
import { callRules, callsInAreas } from './areas.js'
import { specTime, testTime } from './budget.js'
import { oneClock } from './clock.js'
import { noFutureDates } from './dates.js'
import { exportedWhereMade } from './exports.js'
import { noHostNames } from './hosts.js'
import { systemKeys } from './keys.js'
import { layers } from './layers.js'
import { macOnly } from './mac.js'
import { fileNames } from './names.js'
import { pressAtOnce } from './press.js'
import { oneRemoval } from './removal.js'
import { structure } from './structure.js'
import { offTheThread } from './thread.js'
import { worded } from './worded.js'
import { statusWords } from './words.js'

/* Althar's own lint rules, one file each; vite.config.ts says where each applies. */
export default definePlugin({
  meta: { name: 'althar' },
  rules: {
    'one-clock': oneClock,
    'one-removal': oneRemoval,
    'off-the-thread': offTheThread,
    'press-at-once': pressAtOnce,
    'test-time': testTime,
    'spec-time': specTime,
    'system-keys': systemKeys,
    'mac-only': macOnly,
    'no-future-dates': noFutureDates,
    layers,
    'exported-where-made': exportedWhereMade,
    'calls-in-areas': callsInAreas,
    'call-rules': callRules,
    'status-words': statusWords,
    worded,
    'no-host-names': noHostNames,
    'no-agent-ids': noAgentIds,
    'file-names': fileNames,
    structure,
  },
})
