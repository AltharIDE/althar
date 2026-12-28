/*
 * How much work one question of the rules may take. A line can be written so that reading it would take hours (`xargs
 * xargs xargs …`, a hundred `cd`s to folders that aren't there) or run out of stack (`eval eval eval …`), on the thread
 * that answers the person. So what goes back over a line counts what it does here, and a question that runs out stops
 * and is refused. A line a person or an agent writes in earnest comes nowhere near these. The Rust rules count the same
 * (apps/runtime/crates/rules/src/effort.rs).
 *
 * Nothing in a question waits, so the one being answered is all there is to know: it is kept here rather than handed to
 * everything that reads a word.
 */

/** How much one question may take, in characters read or folders looked at. */
const MOST = 16 * 1024 * 1024

/** How deep a line may hand another to a shell, or a command another command. */
const DEEPEST = 64

/** What a look at the disk counts for beside its path, in characters. */
const LOOK = 256

/** Why a request that would take too much to read is refused. */
export const TOO_MUCH = "Althar can't read all of this command: it is too long, or hands itself on too many times. Run it in smaller parts."

/** What stops a question that ran out: one for every time, as it may be thrown at each thing the question goes on to look at. */
const RAN_OUT = new Error(TOO_MUCH)

/** What is left of the question being answered. */
let asked: { left: number; depth: number; over: boolean } | undefined

const runOut = (question: { over: boolean }): never => {
  question.over = true
  throw RAN_OUT
}

/** Answers a question with work of its own to spend: `refused` where it ran out, even where something in it caught that. */
export const bounded = <A>(refused: () => A, question: () => A): A => {
  const before = asked
  const own = { left: MOST, depth: 0, over: false }
  asked = own
  try {
    const answer = question()
    return own.over ? refused() : answer
  } catch (error) {
    if (error === RAN_OUT) return refused()
    throw error
  } finally {
    asked = before
  }
}

/** Takes some of what is left; the question stops where it is more than that, or it ran out before. */
export const spend = (amount: number): void => {
  if (asked === undefined) return
  if (asked.over || amount > asked.left) runOut(asked)
  asked.left -= amount
}

/** Counts one look at the disk, at a path. */
export const spendLook = (path: string): void => spend(LOOK + path.length)

/** Does some work one level down; the question stops where that is too deep. */
export const deeper = <A>(work: () => A): A => {
  const question = asked
  if (question === undefined) return work()
  if (question.over || question.depth >= DEEPEST) runOut(question)
  question.depth += 1
  try {
    return work()
  } finally {
    question.depth -= 1
  }
}
