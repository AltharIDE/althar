import { useEffect, useRef, useState } from 'react'
import { words } from '@althar/words'

import type { CheckedWorkspace, WorkspacesHost, WslDistro, WslLook, WslWorkspaceTarget } from '../../../workspaces/workspaces'
import { useWorkspacesOverview, workspaceProblem } from './useWorkspaces'

/*
 * WSL on this PC, as Connect a workspace offers it: the distros main reads from the registry, the one picked (WSL's
 * default to start with, where it can be a workspace), and, once Althar has set it up, its identity read and the
 * workspace connected under the distro's name. Its setup is SetUp's, as a server's is: the distro is only where it runs.
 */

export type WslPhase = 'idle' | 'checking' | 'checked' | 'refused' | 'connecting'

/** What the dialog's button does with WSL chosen: set the distro up, start it and set it up, or look for distros again. */
export type WslAction = 'setUp' | 'start' | 'look'

/**
 * WSL's distros on this PC, read as the dialog opens and again on Look again; main keeps what it read for a few seconds,
 * so the parts that ask each have it at once. Read with the dialog's own state, as its checks are: it needs no query cache.
 */
export const useWslLook = (workspaces: WorkspacesHost | undefined) => {
  const asked = workspaces?.wsl
  const [fresh, setFresh] = useState(0)
  const [read, setRead] = useState<{ readonly look: WslLook | null; readonly failed: boolean; readonly looking: boolean }>({
    look: null,
    failed: false,
    looking: asked !== undefined,
  })
  useEffect(() => {
    if (asked === undefined) return
    let current = true
    asked(fresh > 0).then(
      (look) => {
        if (current) setRead({ look, failed: false, looking: false })
      },
      () => {
        if (current) setRead((was) => ({ ...was, failed: true, looking: false }))
      },
    )
    return () => {
      current = false
    }
  }, [asked, fresh])
  return {
    /** Null while first read, and where this PC has no WSL to ask (not Windows). */
    look: asked === undefined ? null : read.look,
    failed: read.failed,
    looking: read.looking,
    again: () => {
      setRead((was) => ({ ...was, looking: true }))
      setFresh((at) => at + 1)
    },
  }
}

/** A distro that can be a workspace: on WSL 2, and not one already. */
export const usableDistro = (distro: WslDistro, saved: ReadonlySet<string>) => distro.version === 2 && !saved.has(distro.name)

export const useWsl = (workspaces: WorkspacesHost, onDone?: () => void) => {
  const { look, failed, looking, again } = useWslLook(workspaces)
  const overview = useWorkspacesOverview(workspaces)
  const saved = new Set((overview?.workspaces ?? []).flatMap((one) => (one.wsl === undefined ? [] : [one.wsl.distro])))
  const distros = look?.distros ?? []
  const usable = distros.filter((one) => usableDistro(one, saved))
  const [chosen, setChosen] = useState<string | null>(null)
  // The one chosen, while WSL has it; else its default, where that can be a workspace; else the first that can.
  const picked =
    distros.find((one) => one.name === chosen) ?? distros.find((one) => one.default && usableDistro(one, saved)) ?? usable[0] ?? null
  const [phase, setPhase] = useState<WslPhase>('idle')
  const [checked, setChecked] = useState<CheckedWorkspace | null>(null)
  // The distro it was set up as: its name, and the user it runs as there (althar, where Althar made it).
  const [target, setTarget] = useState<WslWorkspaceTarget | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const generation = useRef(0)
  const live = useRef(true)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])
  const reset = () => {
    generation.current++
    setChecked(null)
    setProblem(null)
    setPhase('idle')
  }
  /** Reads the identity of the workspace Althar set up in the distro, as it reads a server's. */
  const check = (at: WslWorkspaceTarget) => {
    const now = ++generation.current
    setTarget(at)
    setPhase('checking')
    setProblem(null)
    setChecked(null)
    void workspaces
      .inspect(at)
      .then((value) => {
        if (!live.current || generation.current !== now) return
        setChecked(value)
        setPhase('checked')
      })
      .catch((error: unknown) => {
        if (!live.current || generation.current !== now) return
        setProblem(workspaceProblem(error))
        setPhase('refused')
      })
  }
  const name = target?.distro ?? picked?.name ?? ''
  const action: WslAction | null =
    look === null
      ? failed
        ? 'look'
        : null
      : failed || distros.length === 0
        ? 'look'
        : picked === null || !usableDistro(picked, saved)
          ? null
          : picked.running
            ? 'setUp'
            : 'start'
  return {
    look,
    failed,
    looking,
    distros,
    usable,
    picked,
    /** The distro it's for, as the workspace is named: the one set up, or the one picked. */
    name,
    phase,
    checked,
    problem,
    action,
    isSaved: (distro: string) => saved.has(distro),
    pick: (distro: string) => {
      reset()
      setChosen(distro)
    },
    lookAgain: again,
    check,
    reset,
    /** Connects to the workspace found, under the distro's name; a folder in it, by main's id, opens its window on New project there. */
    connect: (folder?: string) => {
      if (checked === null || name === '') return
      const at = generation.current
      setPhase('connecting')
      setProblem(null)
      void workspaces
        .connect(checked.checkId, name, folder)
        .then(() => {
          if (live.current && generation.current === at) onDone?.()
        })
        .catch((error: unknown) => {
          if (!live.current || generation.current !== at) return
          setProblem(workspaceProblem(error))
          setPhase('refused')
          setChecked(null)
        })
    },
  }
}
export type Wsl = ReturnType<typeof useWsl>

/** The words for WSL, where the dialog's parts say it. */
export const wslText = words.app.connections.wsl
