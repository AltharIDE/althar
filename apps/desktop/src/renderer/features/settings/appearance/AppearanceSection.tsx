import { useState } from 'react'

import { EdgeSpot } from '@althar/ui/foundations'
import { Choices, Problem, Segmented } from '@althar/ui/primitives'
import { DockPreview, EdgeHere, EdgeMini, EdgePlaces, SettingGroup, SettingList, SettingRow } from '@althar/ui/setup'
import { locales, words } from '@althar/words'

import type { AccentSource, Appearance } from '../../../../main/preferences/appPreferences'
import { useServices } from '../../../data/Services'
import { systemAccentState } from '../../../shared/window/accent'
import { choosing, edgePlaces, edgeWords } from '../../../shared/window/edge'
import { usePreferences } from '../../../shared/window/usePreferences'
import { useDesktopChrome } from '../../../shared/window/useWindowChrome'
import { text } from '../setting/text'
import s from './AppearanceSection.module.css'
import { EXAMPLE, IslandPicture, MenuPicture, shownGlance } from './EdgePicture'
import type { AppIconModel } from './useAppIcon'
import { useEdgeGlance } from './useEdgeGlance'
import type { EdgePlaceModel } from './useEdgePlace'

/*
 * How Althar looks, as three sections. Theme: light or dark, and whose accent colour, a row each on their panel, the
 * system's accent saying at its row when it can't be used. In other apps: where what needs the person shows while they
 * work elsewhere, as the screen would look, each place a picture on its own to choose where a Mac's notch leaves a
 * choice, and otherwise where it is, in words beside the picture; with nothing under way the pictures show a busy
 * moment, which the section says at its end. App icon, where there is a Dock: the Dock as it will look, across the top
 * of the icons' panel, and the icons under it to choose from. A choice shows at once; one that can't be kept goes
 * back, and says so where it was made.
 */

export interface AppearanceSectionProps {
  /** The app's icon, kept by the page so a choice still being kept outlasts a look at another section. */
  readonly appIcon: AppIconModel
  /** Where Althar shows in another app, asked again as the section opens. */
  readonly edge: EdgePlaceModel
}

const own = words.app.settings.appearance

export function AppearanceSection({ appIcon, edge }: AppearanceSectionProps) {
  const { preferences, set, failed } = usePreferences()
  const { host } = useServices()
  const accent = systemAccentState(useDesktopChrome(host)?.accent)
  // What main offers doesn't change while the window is open: read once, not on each frame.
  const [offered] = useState(() => host.languages?.() ?? locales)
  return (
    <>
      <SettingGroup title={own.theme}>
        <SettingList>
          <SettingRow title={text.theme}>
            {() => (
              <Segmented<Appearance>
                label={text.theme}
                value={preferences.appearance}
                onChange={(appearance) => set('appearance', appearance)}
                options={[
                  { value: 'light', label: text.themeLight },
                  { value: 'dark', label: text.themeDark },
                  { value: 'system', label: text.themeSystem },
                ]}
              />
            )}
          </SettingRow>
          <SettingRow
            title={text.accent}
            {...(preferences.accent === 'system' && accent !== 'used'
              ? { note: accent === 'none' ? text.accentNone : text.accentIllegible }
              : {})}
          >
            {() => (
              <Segmented<AccentSource>
                label={text.accent}
                value={preferences.accent}
                onChange={(source) => set('accent', source)}
                options={[
                  { value: 'althar', label: text.accentAlthar },
                  { value: 'system', label: text.accentSystem },
                ]}
              />
            )}
          </SettingRow>
          {offered.length > 1 && (
            <Language value={preferences.language} offered={offered} onChange={(language) => set('language', language)} />
          )}
        </SettingList>
        <Failed when={failed} />
      </SettingGroup>
      <InOtherApps edge={edge} />
      <AppIcon model={appIcon} />
    </>
  )
}

/** A locale by the name its own speakers call it: English, 中文（中国）. */
const nameOf = (tag: string) => new Intl.DisplayNames([tag], { type: 'language' }).of(tag) ?? tag

/** The language Althar's words are in: the system's, or one of the locales there are. Choosing one loads the window again in it. */
export function Language({
  value,
  offered = locales,
  onChange,
}: {
  value: string
  /** The languages to choose between, by tag: the locales there are, unless main offers others. */
  offered?: ReadonlyArray<string>
  onChange: (language: string) => void
}) {
  return (
    <SettingRow title={own.language}>
      {() => (
        <Segmented<string>
          label={own.language}
          value={value}
          onChange={onChange}
          options={[{ value: 'system', label: own.languageSystem }, ...offered.map((tag) => ({ value: tag, label: nameOf(tag) }))]}
        />
      )}
    </SettingRow>
  )
}

/** Where Althar shows while the person is in another app: the places to choose between, or where it is, as the screen would look. */
function InOtherApps({ edge }: { edge: EdgePlaceModel }) {
  const glance = shownGlance(useEdgeGlance())
  const { spot } = edge
  // Until the main process says what this computer has, nothing: a place drawn then would be a guess.
  if (spot === null) return null
  const here = edgeWords(spot)
  return (
    <SettingGroup
      title={text.edge}
      note={text.edgeNote}
      // What the pictures show, where nothing is under way: a moment that has some, said as such.
      {...(glance === EXAMPLE ? { action: <span className={s.example}>{text.examples}</span> } : {})}
    >
      {choosing(spot) && edge.place !== null ? (
        <EdgePlaces
          label={text.edge}
          options={edgePlaces.map((one) => ({
            value: one.value,
            title: one.title,
            note: one.note,
            picture: one.value === 'island' ? <IslandPicture glance={glance} height={260} /> : <MenuPicture glance={glance} height={260} />,
          }))}
          value={edge.place}
          onChange={edge.choose}
        />
      ) : (
        <EdgeHere
          className={s.here}
          title={here.title}
          note={here.note}
          {...(here.why === undefined ? {} : { why: here.why })}
          // A Mac's menu bar as it would be, the sheet open; elsewhere the system's edge, larger.
          picture={spot === EdgeSpot.MenuBar ? <MenuPicture glance={glance} /> : <EdgeMini spot={spot} scale={2.6} />}
        />
      )}
      <Failed when={edge.failed} />
    </SettingGroup>
  )
}

/** The app's icon, where there is a Dock to show it in: the Dock as it will look, and the icons to choose from under it. */
function AppIcon({ model }: { model: AppIconModel }) {
  const icon = model.offered.find((one) => one.value === model.icon)
  if (icon === undefined) return null
  return (
    <SettingGroup title={text.icon} note={own.iconMore}>
      <div className={s.icons}>
        <DockPreview className={s.dock} name={icon.title} picture={<img src={icon.picture} alt="" />} />
        <Choices
          label={text.icon}
          layout="tiles"
          className={s.iconChoices}
          options={model.offered.map((one) => ({ value: one.value, title: one.title, picture: <img src={one.picture} alt="" /> }))}
          value={model.icon}
          onChange={model.choose}
        />
      </div>
      <Failed when={model.failed}>{text.iconFailed}</Failed>
    </SettingGroup>
  )
}

/** What couldn't be kept, said where it was made. */
function Failed({ when, children = text.failed }: { when: boolean; children?: string }) {
  if (!when) return null
  return <Problem className={s.failed}>{children}</Problem>
}
