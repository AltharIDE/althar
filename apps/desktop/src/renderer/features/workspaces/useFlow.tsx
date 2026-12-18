import { useEffect, useRef, useState } from 'react'
import { Button } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { WorkspacesHost, PairingInfo } from '../../../workspaces/workspaces'
import { useConnect } from './ConnectWorkspace'
import { workspaceProblem, nameFrom } from './useWorkspaces'
import { useWsl, wslText } from './useWsl'

/*
 * What Connect a workspace asks, under one model: the SSH form (useConnect), a pairing code, and a distro in WSL on this
 * PC (useWsl), and where the connection stands as one word (Stage) the drawing draws.
 */

const text = words.app.connections.flow

export type Method = 'pair' | 'ssh' | 'wsl'
export type Stage = 'empty' | 'draft' | 'checking' | 'refused' | 'found' | 'connecting' | 'connected'

/** A code identifies the workspace and its TLS key before the connection credential is exchanged; the name starts as its host's. */
const usePair = (workspaces: WorkspacesHost, onDone: () => void) => {
  const [name, setNameNow] = useState('')
  const [named, setNamed] = useState(false)
  const [code, setCodeNow] = useState('')
  const [info, setInfo] = useState<PairingInfo | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [pending, setPending] = useState(false)
  const live = useRef(true)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])
  useEffect(() => {
    let current = true
    if (code.trim() !== '' && workspaces.pairingInfo !== undefined)
      void workspaces
        .pairingInfo(code.trim())
        .then((next) => {
          if (!current) return
          setInfo(next)
          if (!named) setNameNow(nameFrom(new URL(next.origin).hostname))
        })
        .catch((error: unknown) => {
          if (current) setProblem(workspaceProblem(error))
        })
    return () => {
      current = false
    }
  }, [code, workspaces, named])
  return {
    code,
    name,
    info,
    problem,
    pending,
    setCode: (value: string) => {
      setCodeNow(value)
      setInfo(null)
      setProblem(null)
    },
    setName: (value: string) => {
      setNamed(true)
      setNameNow(value)
    },
    pair: () => {
      if (workspaces.pair === undefined || info === null || pending || name.trim() === '') return
      setPending(true)
      setProblem(null)
      void workspaces
        .pair(code.trim(), name.trim())
        .then(() => {
          if (live.current) onDone()
        })
        .catch((error: unknown) => {
          if (!live.current) return
          setPending(false)
          setProblem(workspaceProblem(error))
        })
    },
  }
}

export const useFlow = (workspaces: WorkspacesHost, onDone: () => void, start: Method = workspaces.pair === undefined ? 'ssh' : 'pair') => {
  const [method, setMethodNow] = useState<Method>(start)
  const [connected, setConnected] = useState(false)
  // Connected: shown as its window opens, and then the dialog goes.
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  useEffect(() => () => clearTimeout(timer.current), [])
  const done = () => {
    setConnected(true)
    timer.current = setTimeout(onDone, 700)
  }
  const ssh = useConnect(workspaces, done)
  const pair = usePair(workspaces, done)
  const wsl = useWsl(workspaces, done)
  const sshStage = (): Stage => {
    if (connected) return 'connected'
    if (ssh.phase === 'connecting') return 'connecting'
    if (ssh.phase === 'checked') return 'found'
    if (ssh.phase === 'checking') return 'checking'
    if (ssh.phase === 'refused') return 'refused'
    return ssh.target.trim() === '' ? 'empty' : 'draft'
  }
  const pairStage = (): Stage => {
    if (connected) return 'connected'
    if (pair.pending) return 'connecting'
    if (pair.info !== null) return 'found'
    if (pair.problem !== null) return 'refused'
    return pair.code.trim() === '' ? 'empty' : 'checking'
  }
  // A distro is set up before it's found (SetUp.tsx): its stage is its identity being read, then connecting under its name.
  const wslStage = (): Stage => {
    if (connected) return 'connected'
    if (wsl.phase === 'connecting') return 'connecting'
    if (wsl.phase === 'checked') return 'found'
    if (wsl.phase === 'checking') return 'checking'
    if (wsl.phase === 'refused') return 'refused'
    return wsl.picked === null ? 'empty' : 'draft'
  }
  const stage = method === 'ssh' ? sshStage() : method === 'wsl' ? wslStage() : pairStage()
  const found =
    method === 'ssh'
      ? ssh.phase === 'checked' || ssh.phase === 'connecting'
        ? ssh.checked
        : null
      : method === 'wsl'
        ? wsl.phase === 'checked' || wsl.phase === 'connecting'
          ? wsl.checked
          : null
        : pair.info === null
          ? null
          : { workspaceId: pair.info.workspaceId, target: pair.info.origin }
  const name = method === 'ssh' ? ssh.name : method === 'wsl' ? wsl.name : pair.name
  const busy = (stage === 'checking' && method !== 'pair') || stage === 'connecting' || stage === 'connected'
  const submit = () => {
    if (method === 'pair') return pair.pair()
    if (method === 'wsl') return stage === 'found' ? wsl.connect() : undefined
    if (stage === 'found') return ssh.connect()
    ssh.check()
  }
  const ready =
    method === 'pair'
      ? pair.info !== null && pair.name.trim() !== ''
      : method === 'wsl'
        ? stage === 'found'
        : stage === 'found'
          ? ssh.name.trim() !== ''
          : ssh.target.trim() !== ''
  const label =
    method === 'pair'
      ? stage === 'connecting' || stage === 'connected'
        ? text.pairing
        : text.pair
      : method === 'wsl'
        ? stage === 'connecting' || stage === 'connected'
          ? wslText.form.opening(wsl.name)
          : stage === 'found'
            ? wslText.form.open(wsl.name)
            : wslText.form.reading
        : stage === 'connecting' || stage === 'connected'
          ? text.connecting
          : stage === 'checking'
            ? text.checking
            : stage === 'found'
              ? text.connect
              : text.check
  const signal = method !== 'ssh' || stage === 'found' || stage === 'connecting' || stage === 'connected'
  return {
    method,
    stage,
    ssh,
    pair,
    wsl,
    found,
    name,
    busy,
    problem:
      method === 'ssh'
        ? ssh.phase === 'refused'
          ? ssh.problem
          : null
        : method === 'wsl'
          ? wsl.phase === 'refused'
            ? wsl.problem
            : null
          : pair.problem,
    /** Where the workspace is, as typed or as found; for a distro, the drawing says it from its WSL. */
    where: method === 'ssh' ? ssh.target.trim() : method === 'wsl' ? '' : (pair.info?.origin ?? ''),
    // A distro's workspace is named after it.
    setName: (value: string) => (method === 'ssh' ? ssh.setName(value) : method === 'pair' ? pair.setName(value) : undefined),
    setMethod: (next: Method) => {
      if (next === method) return
      if (method === 'ssh') ssh.reset(ssh.target, ssh.options)
      else {
        if (method === 'wsl') wsl.reset()
        void workspaces.cancelCheck().catch(() => undefined)
      }
      setMethodNow(next)
    },
    submit,
    action: (
      <Button
        type="submit"
        variant={signal ? 'signal' : undefined}
        busy={stage === 'checking' || stage === 'connecting' || stage === 'connected'}
        disabled={!ready || busy}
      >
        {label}
      </Button>
    ),
  }
}
export type Flow = ReturnType<typeof useFlow>
