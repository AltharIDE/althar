import { useRef, useState } from 'react'

import type { SessionSummary } from '@althar/contracts'

import { type Choice, runningOn, upcomingOn } from '../models/models'

/*
 * Who leads a conversation, as its composer's picker says it, and its header
 * too. Picking changes nothing that runs: with no lead on the thread, the
 * agent picked starts with what the person says next; the lead's own agent's
 * model or effort is set for its next turn, shown from the press until the
 * runtime has it; another agent's waits to take over with what the person
 * says next. From the moment that is sent until the runtime has the switch,
 * the picker keeps saying the agent taking over, rather than going back to
 * the one going out; what is said meanwhile is no second switch, and what is
 * picked on that agent meanwhile is moved to as the switch lands, the last
 * of it (cb1d6b08). A pick holds only while the thread stands as it was made
 * for: one made with no lead on it is spent once a lead is, and one of
 * another agent to take over once the lead stops.
 */

/** What was said, on its way: to the agent picked to take over, or to the lead, and what then becomes of the pick. */
export interface Saying {
  /** The agent it hands the thread to; null where it goes to the lead, or starts one. */
  readonly to: Choice | null
  /** Althar has it: what was picked on the agent taking over since is moved to as the switch lands, not lost with it. */
  readonly kept: () => void
  /** Althar didn't take it: the switch didn't go, and what was picked on the agent since is the pick given back. */
  readonly back: () => void
}

export interface Lead {
  /**
   * What the picker shows while a lead is on the thread, or another session takes it over after the one going out let it
   * go: who leads, or will. Null with neither, where it shows the screen's own pick of who starts.
   */
  readonly leading: Choice | null
  /** Picked with no lead on the thread: the one what the person says next starts. */
  readonly picked: Choice | null
  /** Another agent picked to take over with what the person says next, while a lead is on the thread. */
  readonly waiting: Choice | null
  /** The session taking the thread over after the one going out let it go, as it will lead. */
  readonly taking: Choice | null
  /** A model or effort of the lead's own agent, picked and not yet taken by the runtime. */
  readonly moving: Choice | null
  /** The picker's pick. */
  readonly choose: (next: Choice) => void
  /** No other agent takes over: the lead stays as it is. */
  readonly keep: () => void
  /** Another agent to take over again, as what it was to go with comes back, where none was picked since. */
  readonly giveBack: (choice: Choice) => void
  /** What the person says goes now: to the agent picked to take over, where one is, whose switch is on its way from here. */
  readonly say: () => Saying
}

/** Who leads the conversation `session` holds; `choose` puts its lead on another model, effort or agent (useConversation). */
export const useLead = (session: SessionSummary | null, choose: (choice: Choice) => Promise<boolean>): Lead => {
  const [picked, setPicked] = useState<Choice | null>(null)
  const [moving, setMoving] = useState<Choice | null>(null)
  const [handover, setHandover] = useState<Choice | null>(null)
  // The agent picked to take over, from the moment what the person said to it is sent until the runtime has the switch.
  const [switching, setSwitching] = useState<Choice | null>(null)
  // What was picked on that agent meanwhile, the last of it: moved to as the switch lands. A pick made once it has landed supersedes it.
  const meanwhile = useRef<Choice | null>(null)
  const leadOn = session?.held === true
  if (picked !== null && leadOn) setPicked(null)
  if (handover !== null && !leadOn) setHandover(null)
  // Another session takes it over after the one going out let it go: the picker says who leads as that one will.
  const taking = session !== null && !session.held && session.handover === true ? upcomingOn(session) : null
  const waiting = session === null || !session.held || handover?.agentId === session.agentId ? null : handover
  const leading =
    session === null || !session.held
      ? taking === null
        ? null
        : ((moving === null ? null : { ...moving, agentId: taking.agentId }) ?? taking)
      : // Its lead changed from its next turn, by the picker, the team dialog or a tool: the picker shows who leads it then.
        (waiting ??
        switching ??
        (moving === null ? null : { ...moving, agentId: session.agentId }) ??
        upcomingOn(session) ??
        runningOn(session))

  const move = (next: Choice) => {
    // The last pick stands: one made on the agent before the switch landed is not moved to after this.
    meanwhile.current = null
    setHandover(null)
    setMoving(next)
    // Taken or not, the thread says what the lead is on from here: the choice shown until then goes, and a refusal is said by
    // the line above the composer. Only the last pick's end takes it away: one made after is still on its way.
    void choose(next).then(() => setMoving((now) => (now === next ? null : now)))
  }

  const pick = (next: Choice) => {
    // Another session taking over after the one going out let go is the lead as far as the runtime goes: a pick is moved to there too.
    if (taking !== null) {
      setSwitching(null)
      return move(next)
    }
    // The switch to the agent is still on its way: a pick of its own waits for it, and is moved to as it lands.
    if (switching !== null && next.agentId === switching.agentId) {
      meanwhile.current = next
      return setSwitching(next)
    }
    if (session === null || !session.held) return setPicked(next)
    if (next.agentId !== session.agentId) return setHandover(next)
    move(next)
  }

  const say = (): Saying => {
    const to = waiting
    if (to !== null) {
      setHandover(null)
      setSwitching(to)
      meanwhile.current = null
    }
    return {
      to,
      kept: () => {
        if (to === null) return
        const later = meanwhile.current
        meanwhile.current = null
        setSwitching(null)
        if (later !== null) move(later)
      },
      back: () => {
        if (to === null) return
        setHandover(meanwhile.current ?? to)
        meanwhile.current = null
        setSwitching(null)
      },
    }
  }

  return {
    leading,
    picked,
    waiting,
    taking,
    moving,
    choose: pick,
    keep: () => setHandover(null),
    giveBack: (choice) => setHandover((current) => current ?? choice),
    say,
  }
}
