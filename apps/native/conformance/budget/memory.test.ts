import { deepEqual, equal } from 'node:assert/strict'
import { test } from 'node:test'

import { footprintIn, footprintParts, UNCOUNTED } from './memory'

const SAID = `======================================================================
althar-native [512]: 64-bit    Footprint: 12582912 B (16384 bytes per page)
======================================================================

      Dirty        Clean  Reclaimable    Regions    Category
        ---          ---          ---        ---    ---
  8388608 B          0 B          0 B         12    MALLOC_SMALL
  3145728 B          0 B          0 B          3    IOSurface
  1048576 B    1048576 B          0 B         40    __DATA
        0 B   52428800 B          0 B        310    __TEXT
        0 B    2097152 B          0 B         20    mapped file
        ---          ---          ---        ---    ---
 12582912 B   55574528 B          0 B        385    TOTAL
`

test('a footprint is split by its kinds, and the clean pages of files are said beside it', () => {
  equal(footprintIn(SAID), 12)
  deepEqual(footprintParts(SAID), { MALLOC_SMALL: 8, IOSurface: 3, __DATA: 1, [UNCOUNTED]: 53 })
})
