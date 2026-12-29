import { useEffect, useRef, useState } from 'react'
import { Icon } from '@althar/ui/foundations'
import { Button, LinkButton, Problem } from '@althar/ui/primitives'
import { SetupSource, SetupZone } from '@althar/ui/setup'
import { words } from '@althar/words'

import { isWslTarget, type WorkspacesHost, type WslFolder } from '../../../workspaces/workspaces'
import { usePress } from '../../data/press'
import { device } from '../../shared/words/device'
import { Term } from './Distros'
import { installActions, InstallSteps, useSetup } from './SetUp'
import { useFlow } from './useFlow'
import { useWorkspacesOverview, workspaceProblem } from './useWorkspaces'
import { wslText } from './useWsl'
import s from './WslFolderOffer.module.css'

/*
 * A folder chosen on this PC that is in a WSL distro, answered where it was chosen, on New project: its code is in Linux,
 * so its project belongs in the distro, where tasks, git and terminals run beside it, not here through Windows' file
 * share. Where the distro is a workspace already, its window opens on New project with the folder in it; where it isn't,
 * Althar sets it up first, its steps here in the offer's place (the same run Connect a workspace shows, SetUp.tsx), then
 * opens it so. Or another folder, or this one kept on this PC after all.
 */

const offer = wslText.folder
/** WSL's command that moves a distro to WSL 2, which a workspace needs: typed, not words. */
const toVersionTwo = (distro: string) => `wsl --set-version ${distro} 2`

export function WslFolderOffer({
  workspaces,
  folder,
  onChooseAgain,
  onKeepHere,
  onDone,
}: {
  workspaces: WorkspacesHost
  /** The folder, as main granted it: its distro, where it is there, and the id that opens it. */
  folder: WslFolder
  onChooseAgain: () => void
  onKeepHere: () => void
  /** Its window is open, on New project with the folder: the offer has done what it was for. */
  onDone: () => void
}) {
  const flow = useFlow(workspaces, onDone, 'wsl')
  const install = useSetup(workspaces, flow)
  const overview = useWorkspacesOverview(workspaces)
  const same = (name: string) => name.toLowerCase() === folder.distro.toLowerCase()
  // The distro as WSL names it (a path's case is Windows' to ignore), and whether it's a workspace already.
  const distro = flow.wsl.distros.find((one) => same(one.name)) ?? null
  const name = distro?.name ?? folder.distro
  const saved = overview?.workspaces.find((one) => one.wsl !== undefined && same(one.wsl.distro)) ?? null
  const picked = flow.wsl.picked
  useEffect(() => {
    if (distro !== null && picked?.name !== distro.name) flow.wsl.pick(distro.name)
  }, [distro, picked, flow.wsl])

  // Its setup, where main runs one for this distro; another under way (a server, another distro) is said, and waits.
  const setup = install.setup
  const ours = setup !== null && isWslTarget(setup.target) && same(setup.target.distro)
  const elsewhere = setup !== null && !ours
  const going = ours && install.phase !== 'idle'

  // Set up and found: it opens at once, in this window's place, on New project with the folder; that's what was pressed.
  const opened = useRef(false)
  useEffect(() => {
    if (flow.stage === 'refused') opened.current = false
    if (flow.stage !== 'found' || install.stranger || opened.current) return
    opened.current = true
    flow.wsl.connect(folder.id)
  }, [flow.stage, flow.wsl, install.stranger, folder.id])

  // A distro that's a workspace already: its window, on New project with the folder.
  const press = usePress()
  const [opening, setOpening] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const open = () => {
    if (saved === null || opening) return
    void press({
      show: () => {
        setProblem(null)
        setOpening(true)
      },
      send: () => workspaces.openNew(saved.id, folder.id),
      kept: () => {
        setOpening(false)
        onDone()
      },
      back: (failure) => {
        setOpening(false)
        setProblem(workspaceProblem(failure))
      },
    })
  }
  const another = () => {
    if (ours && install.phase !== 'running' && install.phase !== 'reconnecting') install.dismiss()
    onChooseAgain()
  }

  const usable = distro !== null && distro.version === 2
  const ready = saved !== null || (usable && picked?.name === name && flow.wsl.action !== null && flow.wsl.action !== 'look')
  const run = going ? installActions(install) : null
  const connecting = flow.stage === 'checking' || flow.stage === 'connecting' || flow.stage === 'connected'
  const busy = opening || connecting || install.phase === 'running' || install.phase === 'reconnecting'
  const said = problem ?? (going ? null : (install.refused ?? flow.problem))
  return (
    <SetupZone>
      <div className={s.offer}>
        <SetupSource
          mark={<Icon name="folder" size={18} />}
          name={folder.name}
          where={folder.where}
          line={{ tone: 'fine', icon: 'terminal', said: offer.inDistro(name) }}
          {...(busy ? {} : { onChange: another })}
        />
        {going ? (
          <InstallSteps install={install} />
        ) : (
          <div className={s.offerHead}>
            <p className={s.offerTitle}>{offer.title(name)}</p>
            <p className={s.offerLine}>{elsewhere ? offer.elsewhere(install.target) : offer.line(name, saved !== null, folder.where)}</p>
          </div>
        )}
        {!going && saved === null && distro?.version === 1 && (
          <>
            <p className={s.offerLine}>{wslText.form.versionOne(name)}</p>
            <Term command={toVersionTwo(name)} />
          </>
        )}
        {said !== null && <Problem size="small">{said}</Problem>}
        {!elsewhere && (
          <div className={s.offerActions}>
            {connecting || opening ? (
              <Button variant="signal" size="small" busy disabled>
                {offer.opening(name)}
              </Button>
            ) : run !== null ? (
              <>
                {run.primary !== null && (
                  <Button
                    variant="signal"
                    size="small"
                    busy={run.busy === true}
                    disabled={run.busy === true}
                    onClick={
                      install.phase === 'stopped'
                        ? install.resume
                        : install.problem?.other === 'systemd' || install.problem?.other === 'restart'
                          ? install.systemd
                          : install.phase === 'done'
                            ? install.reread
                            : install.retry
                    }
                  >
                    {run.primary}
                  </Button>
                )}
              </>
            ) : install.phase === 'done' && (flow.stage === 'refused' || install.stranger) ? (
              <Button variant="signal" size="small" onClick={install.reread}>
                {words.app.connections.setUp.tryAgain}
              </Button>
            ) : (
              <Button variant="signal" size="small" disabled={!ready} onClick={saved !== null ? open : install.start}>
                {saved !== null ? offer.open(name) : offer.setUp(name)}
              </Button>
            )}
            {!busy && (
              <Button variant="quiet" size="small" onClick={another}>
                {offer.another}
              </Button>
            )}
          </div>
        )}
        {!busy && !going && (
          <p className={s.offerHere}>
            <LinkButton onClick={onKeepHere}>{offer.here(device.this)}</LinkButton>
          </p>
        )}
      </div>
    </SetupZone>
  )
}
