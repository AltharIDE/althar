import { type AttentionRequest, kindWords, plainTitle, type ThreadSnapshot, type WatchEvent } from '@althar/contracts'

/*
 * What happens on the thread, as terminal output, from what the API sends any
 * client: the thread as it reads after each change to it, and what the watch
 * hears before the store has it, an agent's message as it streams and what it
 * left running. The message streams as it arrives; everything else is one
 * line, so the record reads top to bottom as it happened.
 */

export interface Printer {
  /** The text to write for what the watch heard; empty when there is nothing to show. */
  heard(event: WatchEvent): string
  /**
   * The text to write for the thread as it reads now: what is new in it since it was last read. A turn's end waits until the
   * thread says how it went (`holding`), or, read to `settle` it (or all of them), is said as the thread tells it now.
   */
  read(thread: ThreadSnapshot, settle?: boolean | ReadonlyArray<string>): string
  /** The turns whose end waits for the thread to say how they went: read it again, to settle them, a moment after. */
  readonly holding: ReadonlyArray<string>
  /**
   * Whether what the watch heard should wait for the thread to be read, to settle, before it is written: it comes after a
   * turn whose end waits, or it is the first of an item no read has had, which may be a later turn's whose turn before
   * ended unread, as the watch hears what streams before the change that ended it.
   */
  holds(event: WatchEvent): boolean
  /** The text to write once the session was started here, on the agent and model asked for; none for one said already. */
  started(sessionId: string, agentId: string, model?: string): string
  /**
   * The person answers the permission waiting, here, or the answer failed (false): told before it goes, so a read of the
   * thread that finds it gone meanwhile doesn't take it to be withdrawn.
   */
  answering(attentionId: string, asked: boolean, decision?: 'allow' | 'reject'): void
  /** The text to write once the person answered a permission here; none where a read has said it already. */
  answered(decision: 'allow' | 'reject'): string
  /**
   * The person asked here to stop the turn running, or the ask failed (false): the turn holding what the agent said last, or
   * where it had said nothing yet, the next to end in this session, is said to have ended, not completed, unless the thread
   * says it was stopped.
   */
  stopping(asked: boolean): void
  /** A line of the CLI's own, after whatever streams. */
  said(text: string): string
  /** The permission waiting for the person's answer, here, if there is one. */
  readonly waiting: string | undefined
}

/**
 * A call the window answers and this terminal can't, in the word the window names its kind by (its `callKindOf`): an
 * agent's question, a Local task's checkout, or a step that needs the person, out of usage or waiting on them included.
 */
const wordOf = (request: AttentionRequest) =>
  request.kind === 'question'
    ? kindWords.question
    : request.kind === 'checkout'
      ? kindWords.checkout
      : request.stuck?.why === 'usage_limit'
        ? kindWords.limit
        : request.stuck?.why === 'waiting_on_person'
          ? kindWords.waiting
          : kindWords.stuck

export const printer = (threadId: string): Printer => {
  // Whether a message is streaming, and which; and whether the thinking mark is the line's last.
  let streaming = false
  let streamingItem: string | undefined
  let thinking = false
  // How much of each message has been written, by its item; the thoughts said already; and the items a read has had.
  const written = new Map<string, number>()
  const thoughts = new Set<string>()
  const seen = new Set<string>()
  // Each tool call said, whether its end was, and whether a rule's allowing it or its refusal was.
  const tools = new Map<string, { readonly ended: boolean; readonly allowed: boolean; readonly declined: boolean }>()
  // Each plan as it was last said, and the notices said.
  const plans = new Map<string, string>()
  const notices = new Set<string>()
  // The session said to have started, whether a turn of it ran as the thread was last read, and whether it went on its own.
  let session: { readonly id: string; running: boolean; lost: boolean } | undefined
  // The turns whose end has been said, and those whose end waits for the thread to say how they went, by where their last
  // item is; what the agent said that no turn said to have ended holds yet, in order; and what the person stopped here: the
  // turn holding what the agent had said last as they asked, or, where it had said nothing yet of the turn running, the next
  // turn to end.
  const turnsEnded = new Set<string>()
  let held = new Map<string, number>()
  const speaking = new Set<string>()
  let stopAsked: { readonly item: string | undefined } | undefined
  // The calls open as the thread was last read, the person's answers here not yet read back, the newest permission, and the
  // newest not answered here already: one answered isn't asked of the person again before the thread is read.
  const waiting = new Map<string, AttentionRequest>()
  const answers = new Set<string>()
  // A permission allowed here, until it is said: before what a read under way as it was given brings of it, which may be
  // printed first, and then once.
  let allowing: 'unsaid' | 'said' | undefined
  const currentPermission = () => Array.from(waiting.values()).findLast((request) => request.kind === 'permission')
  const unanswered = () => Array.from(waiting.values()).findLast((request) => request.kind === 'permission' && !answers.has(request.id))
  // What it left running that has been said: where it answers, and how it ended.
  const said = new Set<string>()

  /** Starts a line of its own, ending a streamed message or the thinking mark first. */
  const line = (text: string) => {
    const before = streaming || thinking ? '\n' : ''
    streaming = false
    thinking = false
    return `${before}${text}\n`
  }
  /** A call as it waits: a permission, to answer here; anything else in the window's words, to answer there, as `Answer` takes only a permission. */
  const question = (request: AttentionRequest) => {
    if (request.kind === 'permission') return line(`? ${request.title}\n  ${request.reason} Answer with /allow or /reject [reason].`)
    // A stuck step has no title of its own: what went wrong, in the agent's or Althar's words, says it.
    const what = request.title || (request.stuck?.detail ?? '')
    const why = request.reason || (request.question?.why ?? '')
    return line(
      `? ${wordOf(request)}${what === '' ? '' : `: ${what}`}\n  ${why === '' ? '' : `${why} `}Answer it in the Althar window: this terminal can’t.`,
    )
  }

  /** A message's text from `offset`, as far as it hasn't been written. */
  const say = (itemId: string, offset: number, text: string) => {
    const before = written.get(itemId) ?? 0
    if (offset + text.length <= before) return ''
    written.set(itemId, offset + text.length)
    speaking.add(itemId)
    const fresh = text.slice(Math.max(0, before - offset))
    // A message that starts while another streams starts a line of its own.
    const out = streaming ? (streamingItem === itemId ? fresh : `\n${fresh}`) : `${thinking ? '\n' : ''}${fresh}`
    streaming = true
    streamingItem = itemId
    thinking = false
    return out
  }

  /** The thinking mark, once a thought, and once while the agent goes on thinking. */
  const think = (itemId: string) => {
    if (thoughts.has(itemId)) return ''
    thoughts.add(itemId)
    speaking.add(itemId)
    if (thinking) return ''
    thinking = true
    if (!streaming) return '· thinking'
    streaming = false
    return '\n· thinking'
  }

  const started = (sessionId: string, agentId: string, model: string | null, running = false) => {
    if (session?.id === sessionId) return ''
    session = { id: sessionId, running, lost: false }
    return line(`● ${agentId}${model === null ? '' : ` (${model})`} started.`)
  }
  const startedOn = (now: NonNullable<ThreadSnapshot['session']>) => started(now.id, now.agentId, now.model, now.turnRunning)

  const item = (one: ThreadSnapshot['items'][number]): string => {
    switch (one.kind) {
      case 'agent_message':
        return say(one.id, 0, one.content.text)
      case 'agent_thought':
        return think(one.id)
      case 'tool_call': {
        const was = tools.get(one.id)
        const title = plainTitle(one.content.title)
        const ended = one.content.status === 'completed' || one.content.status === 'failed'
        const allowed = one.content.allowedBy !== undefined
        if (was === undefined) speaking.add(one.id)
        let out = was === undefined ? line(`→ ${title}`) : ''
        // Let through by an allow rule, or refused; the option the agent was answered with isn't on its item.
        if (allowed && was?.allowed !== true) out += line('  allowed')
        if (one.content.declined && was?.declined !== true) out += line('  rejected')
        if (ended && was?.ended !== true) out += line(`  ${one.content.status === 'completed' ? '✓' : '✗'} ${title}`.trimEnd())
        tools.set(one.id, {
          ended: ended || was?.ended === true,
          allowed: allowed || was?.allowed === true,
          declined: one.content.declined || was?.declined === true,
        })
        return out
      }
      case 'plan': {
        const plan = [
          'Plan:',
          ...one.content.entries.map((entry) => `  ${entry.status === 'completed' ? '✓' : '·'} ${entry.content}`),
        ].join('\n')
        if (plans.get(one.id) === plan) return ''
        plans.set(one.id, plan)
        return line(plan)
      }
      case 'notice': {
        if (notices.has(one.id)) return ''
        notices.add(one.id)
        // The agent that went on its own says so with no turn of its own: its session ended lost.
        if (one.content.failure === 'agent_exited' && one.turn === undefined && session !== undefined) session.lost = true
        // What the agent warns of, or what went wrong, with a mark of its own; Althar's own news, as the agent moving to
        // another mode, a model changed, the person's stop or another agent taking over, as the session's lines are.
        return line(`${one.content.source === 'runtime' && one.content.severity === 'info' ? '●' : '!'} ${one.content.title}`)
      }
      default:
        // What the person said is theirs already, on their own screen; the rest is the window's to show.
        return ''
    }
  }

  /**
   * How a turn ended, as far as the thread says: failed, where a notice of the turn says why (`failure`); interrupted, where
   * its notice says the person stopped it; failed, where it is the last and could be tried again on the agent still on the
   * thread; completed otherwise. Asked here to stop, where the thread says none of that, it only ended: the runtime says on
   * no item that it stopped it, and it may have ended by itself as the person asked.
   */
  const outcomeOf = (thread: ThreadSnapshot, turnId: string, last: boolean) => {
    const notes = thread.items.flatMap((one) => (one.kind === 'notice' && one.turn === turnId ? [one.content] : []))
    const failure = notes.find((note) => note.failure !== undefined)?.failure
    const asked = stopAsked
    const stoppedHere =
      asked !== undefined && (asked.item === undefined || thread.items.some((one) => one.id === asked.item && one.turn === turnId))
    if (stoppedHere) stopAsked = undefined
    if (failure !== undefined) return `failed (${failure})`
    if (notes.some((note) => note.role === 'interrupted')) return 'interrupted'
    if (last && thread.retryable === true && thread.session?.held === true) return 'failed'
    return stoppedHere ? 'ended' : 'completed'
  }

  /**
   * Whether the thread says how a turn went: a notice of it says it failed or that the person stopped it, or a later turn has
   * begun. The runtime keeps a turn's end a moment before it says either, so a read in between would take a turn that failed,
   * or that the person stopped, to have completed.
   */
  const settledIn = (thread: ThreadSnapshot, turnId: string, last: number) =>
    thread.items.some((one) =>
      one.turn === turnId
        ? one.kind === 'notice' && (one.content.failure !== undefined || one.content.role === 'interrupted')
        : one.turn !== undefined && one.sequence > last,
    )

  /**
   * Each turn that ended since the thread was last read, oldest first, by where its last item is: the thread's turns with
   * their times kept. Its end is said after what it said and before anything after it (`endsBefore`), once the thread says
   * how it went or, to `settle`, as it tells it now; until then it is held.
   */
  const ended = (thread: ThreadSnapshot, settle: boolean | ReadonlyArray<string>) => {
    const at = new Map<string, number>()
    for (const one of thread.items) if (one.turn !== undefined) at.set(one.turn, Math.max(at.get(one.turn) ?? 0, one.sequence))
    const turns = (thread.turns ?? []).map((turn) => turn.id).sort((a, b) => (at.get(a) ?? 0) - (at.get(b) ?? 0))
    const newest = turns.at(-1)
    held = new Map()
    for (const turnId of turns) {
      const last = at.get(turnId) ?? 0
      const settled = settle === true || (Array.isArray(settle) && settle.includes(turnId)) || settledIn(thread, turnId, last)
      if (!turnsEnded.has(turnId) && !settled) held.set(turnId, last)
    }
    /** The end of each turn that ended before `sequence`, or of every one left, said once. */
    return (sequence = Infinity) => {
      let out = ''
      for (const turnId of turns) {
        if (turnsEnded.has(turnId) || held.has(turnId) || (at.get(turnId) ?? 0) >= sequence) continue
        turnsEnded.add(turnId)
        for (const one of thread.items) if (one.turn === turnId) speaking.delete(one.id)
        out += line(`— ${outcomeOf(thread, turnId, turnId === newest)}`)
      }
      return out
    }
  }

  /**
   * Whether a call that went without an answer here was withdrawn: an agent's question says how it went on its item; a
   * permission keeps no record once it goes, so it is taken to be, as only the person answers one here unless the project
   * has the coordinator judge, or its rules change meanwhile. A stuck step or a checkout goes as it is answered in the window
   * or put right, and isn't said to be withdrawn.
   */
  const withdrawn = (thread: ThreadSnapshot, request: AttentionRequest) => {
    if (request.kind === 'stuck' || request.kind === 'checkout') return false
    const asking = thread.items.flatMap((one) => (one.kind === 'question' && one.content.attentionId === request.id ? [one.content] : []))
    return asking.every((one) => one.state === 'withdrawn')
  }

  /** Calls that went, said where they were withdrawn rather than answered, and the permission /allow answers now; then those that came. */
  const asked = (thread: ThreadSnapshot) => {
    const open = new Set(thread.attention.map((request) => request.id))
    let out = ''
    for (const request of waiting.values()) {
      if (open.has(request.id)) continue
      const wasCurrent = currentPermission()?.id === request.id
      waiting.delete(request.id)
      if (!answers.delete(request.id) && withdrawn(thread, request)) out += line('? The question was withdrawn.')
      const next = wasCurrent ? unanswered() : undefined
      if (next !== undefined) out += question(next)
    }
    for (const request of thread.attention) {
      if (waiting.has(request.id)) continue
      waiting.set(request.id, request)
      out += question(request)
    }
    return out
  }

  const read = (thread: ThreadSnapshot, settle: boolean | ReadonlyArray<string> = false): string => {
    if (thread.threadId !== threadId) return ''
    const now = thread.session
    let out = ''
    if (allowing === 'unsaid') {
      allowing = 'said'
      out += line('  allowed')
    }
    if (session === undefined && now !== null) out += startedOn(now)
    // A turn's end goes before what came after it: never inside the next turn's message, read with it. Its session's end
    // says how its turns went as the thread tells it.
    const endsBefore = ended(thread, (session !== undefined && now?.id !== session.id) || settle)
    for (const one of thread.items) {
      seen.add(one.id)
      out += endsBefore(one.sequence) + item(one)
    }
    out += endsBefore()
    if (session !== undefined && now?.id !== session.id) {
      // As the thread tells it: it went on its own, another session took the thread over, or it was stopped.
      const how = session.lost ? 'lost' : now !== null ? 'superseded' : 'completed'
      session = undefined
      speaking.clear()
      stopAsked = undefined
      out += line(`● The session ended: ${how}.`)
      if (now !== null) out += startedOn(now)
    }
    if (session !== undefined && now !== null) session.running = now.turnRunning
    return out + asked(thread)
  }

  const heard = (event: WatchEvent): string => {
    // What Althar runs of the project itself, its terminals, what the plans have left, and other threads are the window's to show.
    if (!('threadId' in event) || event.threadId !== threadId) return ''
    switch (event._tag) {
      case 'Streaming':
        if (event.kind === 'agent_message') return say(event.itemId, event.offset ?? 0, event.text)
        if (event.kind === 'agent_thought') return think(event.itemId)
        return ''
      // What it left running, once each: where it answers, and how it ended by itself.
      case 'Background':
        return event.background
          .flatMap((left) => {
            const serving = left.url !== null && !said.has(`url:${left.id}`)
            const ended = left.ended !== null && !said.has(`ended:${left.id}`)
            if (serving) said.add(`url:${left.id}`)
            if (ended) said.add(`ended:${left.id}`)
            return [
              ...(serving ? [line(`● ${left.command} answers at ${left.url}`)] : []),
              ...(ended ? [line(`● ${left.command} ${left.ended?.code == null ? 'ended' : `exited ${left.ended.code}`}`)] : []),
            ]
          })
          .join('')
      // A change is read again whole (`read`); a command's output and how full the context is are the window's to show.
      default:
        return ''
    }
  }

  return {
    heard,
    read,
    get holding() {
      return [...held.keys()]
    },
    holds: (event) =>
      event._tag === 'Streaming' &&
      event.threadId === threadId &&
      (event.kind === 'agent_message' || event.kind === 'agent_thought') &&
      ([...held.values()].some((last) => event.sequence > last) ||
        !(seen.has(event.itemId) || written.has(event.itemId) || thoughts.has(event.itemId))),
    started: (sessionId, agentId, model) => (sessionId === '' ? '' : started(sessionId, agentId, model ?? null)),
    answering: (attentionId, asked, decision) => {
      if (asked) answers.add(attentionId)
      else answers.delete(attentionId)
      if (asked && decision === 'allow') allowing = 'unsaid'
    },
    // A refusal shows on its tool call, as it is declined.
    answered: (decision) => {
      const early = allowing === 'said'
      allowing = undefined
      return decision === 'allow' && !early ? line('  allowed') : ''
    },
    said: (text) => line(text),
    // A turn runs where the agent has said something no ended turn holds, or where the thread last said one ran.
    stopping: (asked) => {
      const last = [...speaking].at(-1)
      stopAsked = !asked ? undefined : last !== undefined ? { item: last } : session?.running === true ? { item: undefined } : undefined
    },
    get waiting() {
      return unanswered()?.id
    },
  }
}
