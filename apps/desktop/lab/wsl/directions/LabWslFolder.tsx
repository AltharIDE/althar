import { Icon } from '@althar/ui/foundations'
import { Button, Segmented } from '@althar/ui/primitives'
import { SetupSource, SetupSteps, SetupZone } from '@althar/ui/setup'
import type { ReactNode } from 'react'

import { lab } from '../state'
import { API, INFRA } from '../world'
import { stepsOf } from './WslDialog'
import { goHome } from './wslHomes'
import { useWsl, wsl } from './wsl'
import s from './Wsl.module.css'

/*
 * C and D: a folder in WSL, picked on New project. C says where it is and offers its distro as a home; D keeps it on
 * This PC's home and asks where it runs. Drawn by the seams in SetupSide.tsx and ProjectList.tsx (vite.config.ts).
 */

const pick = () => lab.get().pick

/** The UNC path's distro and Linux path: \\wsl.localhost\Ubuntu\home\maya\code\api → Ubuntu, /home/maya/code/api. */
const parts = (unc: string) => {
  const [, , , distro = '', ...rest] = unc.split('\\')
  return { distro, linux: `/${rest.join('/')}`, name: rest.at(-1) ?? '' }
}

/** The folder way's room, with a folder in WSL picked (C, D): what it says in place of the folder's card. */
export function LabWslFolder({ onChoose, children }: { onChoose: () => void; children: ReactNode }): ReactNode {
  const { folder, ubuntu, at, runsInWsl } = useWsl()
  if (folder === null || (pick() !== 'c' && pick() !== 'd')) return children
  const { distro, linux, name } = parts(folder)
  if (pick() === 'd')
    return (
      <SetupZone>
        <div className={s.offer}>
          <SetupSource mark={<Icon name="folder" size={18} />} name={name} where={folder} facts="git · main" onChange={onChoose} />
          <div className={s.runsIn}>
            <span className={s.runsInWords}>
              <span className={s.runsInTitle}>Runs in</span>
              <span className={s.runsInLine}>
                {runsInWsl
                  ? `Its agents, git and terminals run in ${distro}, through WSL.`
                  : 'Its agents, git and terminals run in Windows.'}
              </span>
            </span>
            <Segmented
              label="Runs in"
              value={runsInWsl ? 'wsl' : 'windows'}
              onChange={(next) => wsl.set({ runsInWsl: next === 'wsl' })}
              options={[
                { value: 'windows', label: 'Windows' },
                { value: 'wsl', label: distro },
              ]}
            />
          </div>
        </div>
      </SetupZone>
    )
  const setting = ubuntu === 'setting'
  return (
    <SetupZone>
      <div className={s.offer}>
        <SetupSource
          mark={<Icon name="folder" size={18} />}
          name={name}
          where={folder}
          line={{
            tone: 'fine',
            icon: 'terminal',
            said: `In ${distro}, under WSL`,
          }}
          {...(setting ? {} : { onChange: onChoose })}
        />
        {setting ? (
          <SetupSteps className={s.offerSteps} label={`Setting up ${distro}`} steps={stepsOf(wsl.get().distros[0], at)} />
        ) : (
          <div className={s.offerHead}>
            <span>
              <p className={s.offerTitle}>Make it a project in {distro}</p>
              <p className={s.offerLine}>
                {ubuntu === 'home'
                  ? `It opens in ${distro}’s window, at ${linux}, where its tasks, git and terminals run in Linux.`
                  : `Althar sets ${distro} up as a home, so tasks, git and terminals run in Linux beside the code. From Windows they’d go through a file share, many times slower.`}
              </p>
            </span>
          </div>
        )}
        {!setting && (
          <div className={s.offerActions}>
            <Button variant="signal" size="small" onClick={() => wsl.setUp(distro, () => goHome(true))}>
              {ubuntu === 'home' ? `Open in ${distro}` : `Set up ${distro} and open it`}
            </Button>
            <Button variant="quiet" size="small" onClick={onChoose}>
              Choose another folder
            </Button>
          </div>
        )}
      </div>
    </SetupZone>
  )
}

/** D: a project of This PC's home whose agents, git and terminals run in Ubuntu, on its row in the projects' list. */
export const labRowNote = (projectId: string, said: ReactNode): ReactNode =>
  pick() === 'd' && !lab.get().onWsl && (projectId === API || projectId === INFRA) ? <>In Ubuntu · {said}</> : said

/** The host's folder picker, in the lab: in C and D it comes back with a folder in Ubuntu, which the seam above takes. */
export const labPickFolders = async (): Promise<ReadonlyArray<string>> => {
  if (pick() === 'c' || pick() === 'd') wsl.set({ folder: '\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api' })
  return []
}
