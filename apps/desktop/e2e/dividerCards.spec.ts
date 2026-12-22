import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { dragDivider } from './driver/internals'

/*
 * The board's cards stay in their lanes while the divider beside the
 * conversation moves (DEV-222). The board draws itself again on its own while
 * a drag goes on: its clock ticks each second, its tasks change, a lane turns
 * to a rail. React draws that in the same commit as the divider's next width,
 * so in that commit the whole board moves, and its cards with it. They used to
 * slide from where the board had been, each such commit setting them off again
 * from where they showed, until they stood off their lanes, cut off by them,
 * behind the lane beside. Here the board draws itself again with each step of
 * the drag, as the pointer going from lane to lane has it do (which lane it is
 * in is the board's state), so every step is such a commit: a slow drag, three
 * pixels a frame, narrowing the board until a lane turns to a rail, then
 * widening it past where it began. Slow, as the person's was: where a step
 * changes a card's width by a pixel or more, the card is taken for laid out
 * afresh and nothing slides, fixed or not, so it is three pixels shared by four
 * lanes. Without the fix, a card stood some 90 px off its lane.
 */

test('the board’s cards stay in their lanes while the divider moves', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 860)
    await openFirstProject(app, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    // A card running, and one that needs the person: a lane each.
    await startTask(page, 'Keep the session alive', '[lead:wait]')
    await startTask(page, 'Cache the rates', '[lead:finish]')
    await page.getByRole('radio', { name: 'Tasks' }).click()
    const work = page.getByRole('region', { name: 'The project’s work' })
    const running = work.marked('data-lane', 'running').marked('data-move')
    const yours = work.marked('data-lane', 'you').marked('data-move')
    await expect(running).toHaveCount(1)
    await expect(yours).toHaveCount(1)
    await page.still()
    await work.screenshot({ path: 'test-results/divider-cards-before.png' })

    const divider = page.getByRole('separator', { name: 'Width of the conversation' })
    const box = (await divider.boundingBox())!
    const x = box.x + box.width / 2
    await page.mouse.move(x, box.y + box.height / 2)
    await page.mouse.down()

    // Narrowing the board, slowly, until a lane turns to a rail; then widening it past where it began.
    const narrowed = await dragDivider(app, { by: 3, frames: 80, from: x })
    const widened = await dragDivider(app, { by: -3, frames: 150, from: narrowed.at, hold: true })
    await work.screenshot({ path: 'test-results/divider-cards-mid-drag.png' })
    await widened.go()
    await page.mouse.up()
    expect(narrowed.worst).toBeLessThanOrEqual(1)
    expect(widened.worst).toBeLessThanOrEqual(1)
    await page.still()
    await work.screenshot({ path: 'test-results/divider-cards-after.png' })
  } finally {
    await app.close()
  }
})
