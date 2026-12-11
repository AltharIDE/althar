import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { Section } from '../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { fakeClient, fakeHost } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * Appearance, Editor and browser, and About Althar as the settings system draws them: each page its sections by name,
 * a section's rows or modules on its panel, and a picture to choose from on its own. What each setting does is
 * settings.test.tsx's; here, where each sits.
 */

function Settings({ at, onWhatsNew }: { at: Section; onWhatsNew?: () => void }) {
  const [section, setSection] = useState<Section>(at)
  return (
    <SettingsPage
      start={useStart({ recheck: true })}
      section={section}
      onSection={setSection}
      {...(onWhatsNew === undefined ? {} : { onWhatsNew })}
    />
  )
}

const region = (name: string) => screen.getByRole('region', { name })

describe('Appearance, on the settings system', () => {
  it('is three sections: the theme’s rows, where Althar shows in other apps, and the app’s icon over its Dock', async () => {
    withServices(<Settings at="appearance" />, fakeClient().client, fakeHost())
    await screen.findByRole('radiogroup', { name: 'App icon' })
    expect(screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent)).toEqual([
      'Theme',
      'In other apps',
      'App icon',
    ])
    // Light or dark and the accent, a row each in Theme.
    expect(within(region('Theme')).getByRole('radiogroup', { name: 'Light or dark' })).toBeTruthy()
    expect(within(region('Theme')).getByRole('radiogroup', { name: 'Accent colour' })).toBeTruthy()
    // The places as pictures, in their own section, which says at its end that they show an example; what it is for under its ⓘ.
    const edge = region('In other apps')
    expect(within(edge).getByRole('radiogroup', { name: 'In other apps' })).toBeTruthy()
    expect(within(edge).getByText('An example, until work is under way')).toBeTruthy()
    expect(within(edge).getByRole('button', { name: 'About in other apps' })).toBeTruthy()
    expect(within(region('App icon')).getByRole('radio', { name: 'Cobalt' }).getAttribute('aria-checked')).toBe('true')
  })

  it('leaves App icon out where there is no Dock, and In other apps out until the main process says where Althar can show', async () => {
    type Room = { place: string; notch: boolean; platform: string; tray: boolean }
    let room: (answer: Room) => void = () => undefined
    const edge = vi.fn(() => new Promise<Room>((resolve) => (room = resolve)))
    withServices(<Settings at="appearance" />, fakeClient().client, fakeHost({ edge, appIcon: vi.fn(async () => null) }))
    await screen.findByRole('radiogroup', { name: 'Light or dark' })
    expect(screen.queryByRole('heading', { name: 'In other apps' })).toBeNull()
    room({ place: 'island', notch: false, platform: 'win32', tray: true })
    expect(await screen.findByRole('heading', { name: 'In other apps' })).toBeTruthy()
    expect(within(region('In other apps')).getByText('In the system tray')).toBeTruthy()
    expect(screen.queryByRole('heading', { name: 'App icon' })).toBeNull()
  })
})

describe('Editor and browser, on the settings system', () => {
  it('has the editors in a section of their own with its ⓘ, and the pages beside conversations as rows in theirs', async () => {
    const { client } = fakeClient({
      listEditors: vi.fn(async () => [
        { id: 'zed', name: 'Zed' },
        { id: 'finder', name: 'Finder' },
      ]),
    })
    withServices(<Settings at="editor-and-browser" />, client, fakeHost())
    const editors = await screen.findByRole('radiogroup', { name: 'Open files in' })
    expect(region('Open files in').contains(editors)).toBe(true)
    expect(within(region('Open files in')).getByRole('button', { name: 'About open files in' })).toBeTruthy()
    expect(screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent)).toEqual([
      'Open files in',
      'Pages beside conversations',
    ])
    const pages = region('Pages beside conversations')
    expect(within(pages).getByRole('radiogroup', { name: 'Links from threads' })).toBeTruthy()
    expect(within(pages).getByRole('combobox', { name: 'Keep cookies' })).toBeTruthy()
    expect(within(pages).getByRole('button', { name: 'Clear all' })).toBeTruthy()
  })
})

describe('About Althar, on the settings system', () => {
  it('heads the page with which Althar this is, then Storage as a module a place, then Help improve Althar as rows', async () => {
    withServices(<Settings at="about" />, fakeClient().client, fakeHost())
    expect(await screen.findByText('Althar 0.0.0')).toBeTruthy()
    expect(screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent)).toEqual(['Storage', 'Help improve Althar'])
    // The place that can be freed leads; each says where it is from ~, and its size at its end.
    const places = within(region('Storage')).getByRole('list', { name: 'Storage' })
    await waitFor(() => expect(within(places).getAllByText('3.0 GB')).toHaveLength(3))
    expect(
      within(places)
        .getAllByRole('listitem')
        .map((place) => place.textContent),
    ).toEqual([
      expect.stringMatching(/^Task folders~\/Althar33%3\.0 GB/),
      expect.stringMatching(/^Profile~\/\.local\/share\/althar33%/),
      expect.stringMatching(/^Logs~\/\.local\/share\/althar\/logs33%/),
    ])
    // Copy path beside Show, for each place.
    expect(within(places).getByRole('button', { name: 'Copy path, Logs' })).toBeTruthy()
    // Usage data and crash reports, a row each, both described by the one line in sight under them.
    const help = region('Help improve Althar')
    const usage = within(help).getByRole('switch', { name: 'Usage data' })
    const crashes = within(help).getByRole('switch', { name: 'Crash reports' })
    expect(usage.getAttribute('aria-describedby')).toBe(crashes.getAttribute('aria-describedby'))
    expect(within(help).getByText('Anonymous. Never your code or any name.').id).toBe(usage.getAttribute('aria-describedby'))
  })

  it('opens What’s new in the window from the head where the window has it', async () => {
    const onWhatsNew = vi.fn()
    withServices(<Settings at="about" onWhatsNew={onWhatsNew} />, fakeClient().client, fakeHost())
    await userEvent.click(await screen.findByRole('button', { name: 'What’s new' }))
    expect(onWhatsNew).toHaveBeenCalledOnce()
    expect(screen.queryByRole('link', { name: /What’s new/ })).toBeNull()
  })
})
