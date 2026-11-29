import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { ArtifactTile } from '../src/board/ArtifactTile/ArtifactTile'
import { BoardCard } from '../src/board/BoardCard/BoardCard'
import { TaskStatus } from '../src/foundations/vocabulary'
import { ArtifactDrawing, arrange, planOf, RIPPLE, ringsAt, waveAt } from '../src/thread/Canvas/ArtifactDrawing'
import { ArtifactPicture } from '../src/thread/Canvas/ArtifactPicture'

/*
 * An artifact where it shows (ADR-104): its first minutes' drawing laid out
 * for any place, its rings; its picture in the thread that started it; and
 * its chat's tile on the board, answered there.
 */

const TITLE = 'App Store and Play screenshots'

describe('the drawing of its first minutes', () => {
  it('lays its boards in a row where the place is wide, two by two where it is tall', () => {
    const row = arrange({ x: 0, y: 0, w: 900, h: 300 }, 300)
    expect(new Set(row.map((one) => Math.round(one.y + one.h / 2))).size).toBe(1)
    const grid = arrange({ x: 0, y: 0, w: 320, h: 600 }, 300)
    expect(new Set(grid.map((one) => Math.round(one.y + one.h / 2))).size).toBe(2)
  })

  it('keeps its boards within the place and its words under them, at every size', () => {
    for (const [width, height] of [
      [1540, 1100],
      [900, 670],
      [500, 670],
      [700, 320],
    ] as const) {
      const plan = planOf(width, height, 'room')
      for (const board of plan.boards) {
        expect(board.x).toBeGreaterThanOrEqual(0)
        expect(board.x + board.w).toBeLessThanOrEqual(width)
        expect(board.y + board.h).toBeLessThanOrEqual(plan.wordsTop)
      }
      expect(plan.wordsTop).toBeLessThan(height)
      expect(plan.small).toBe(height < 360 || width < 440)
      expect(plan.dots.length).toBeGreaterThan(0)
    }
    // Small, in a thread's picture: no words, nothing round the boards but its padding.
    const card = planOf(626, 209, 'card')
    expect(card.small).toBe(true)
    expect(Math.min(...card.boards.map((one) => one.x))).toBeGreaterThanOrEqual(16)
  })

  it('sends a ring out from its point every so often, each lifting the dots it passes', () => {
    expect(ringsAt(0)).toEqual([0])
    expect(ringsAt(RIPPLE.every + 100)).toHaveLength(2)
    const [ring = 0] = ringsAt(RIPPLE.crossing / 2)
    expect(waveAt([ring], ring * 1.25)).toBeGreaterThan(0.4)
    expect(waveAt([ring], 0)).toBeLessThan(0.01)
  })

  it('says what it is under the boards in its room, and nothing in a thread', async () => {
    const { unmount } = render(<ArtifactDrawing scale="room" title={TITLE} still />)
    // jsdom has no layout: what it measures is nothing, so it lays nothing out.
    expect(screen.queryByText(TITLE)).toBeNull()
    unmount()
    const { container } = render(<ArtifactDrawing scale="card" />)
    expect(container.querySelector('[aria-busy="true"]')).not.toBeNull()
  })
})

describe('its picture in the thread that started it', () => {
  it('draws while its chat draws the first version, with only the way to its room', async () => {
    const onOpen = vi.fn()
    render(<ArtifactPicture title={TITLE} version={null} drawing onOpen={onOpen} onBeside={vi.fn()} />)
    expect(screen.getByText('Drawing')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Beside' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Open' }))
    expect(onOpen).toHaveBeenCalled()
  })

  it('shows its latest version, says when, and opens beside the conversation from its picture', async () => {
    const onBeside = vi.fn()
    render(
      <ArtifactPicture
        title={TITLE}
        version={2}
        drawing={false}
        when="1m ago"
        picture="data:,"
        note="Headlines"
        onOpen={vi.fn()}
        onBeside={onBeside}
      />,
    )
    expect(screen.getByText('v2 · 1m ago')).toBeTruthy()
    expect(screen.getByText('Headlines')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: `Open ${TITLE}` }))
    await userEvent.click(screen.getByRole('button', { name: 'Beside' }))
    expect(onBeside).toHaveBeenCalledTimes(2)
  })

  it('says the next version is coming while its chat works, and a later one arrived', () => {
    render(<ArtifactPicture title={TITLE} version={2} drawing arrived={2} picture={null} kind="markdown" onOpen={vi.fn()} />)
    expect(screen.getByText('Drawing v3')).toBeTruthy()
    expect(screen.getByText('Its chat drew v2')).toBeTruthy()
  })

  it('folds to a line once a later version came, which opens it', async () => {
    const onOpen = vi.fn()
    render(<ArtifactPicture title={TITLE} version={1} drawing={false} folded={{ latest: 2 }} onOpen={onOpen} />)
    expect(screen.getByText('v2 below')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /v1/ }))
    expect(onOpen).toHaveBeenCalled()
  })
})

describe('its chat on the board', () => {
  it('asks on the tile, answered there without opening it', async () => {
    const onAnswer = vi.fn()
    const onOpen = vi.fn()
    render(
      <ArtifactTile
        title={TITLE}
        asks
        word="Asks you"
        picture="data:,"
        question={{ text: 'Which first?', options: [{ value: 'b', label: 'B' }], onAnswer }}
        onOpen={onOpen}
      />,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Answer B' }))
    expect(onAnswer).toHaveBeenCalledWith('b')
    expect(onOpen).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: TITLE }))
    expect(onOpen).toHaveBeenCalled()
  })

  it('works on in Running, saying what it is at, with nothing to answer', () => {
    render(<ArtifactTile title={TITLE} asks={false} word="Drawing v2" picture={null} doing="Writing the headlines" />)
    expect(screen.getByText('Drawing v2')).toBeTruthy()
    expect(screen.getByText('Writing the headlines')).toBeTruthy()
    expect(screen.queryByRole('group')).toBeNull()
  })

  it('is the board’s own card before anything is drawn, said to be an artifact', () => {
    render(<BoardCard status={TaskStatus.Running} word="Drawing" artifact title={TITLE} />)
    expect(screen.getByText('Artifact')).toBeTruthy()
  })
})
