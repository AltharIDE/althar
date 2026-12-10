import { useEffect, useState } from 'react'

import { Icon } from '@althar/ui/foundations'

import s from './Ideas.module.css'

/*
 * M · Ideas, over E's composer: something to ask, at random from a large pool, as the end of "Ask Althar to …". One is
 * picked each time the home is shown, and it stays: another takes its place only after a few minutes with nothing
 * written, with a slow fade, or at once when asked for. Pressing it puts it in the composer, as Tab does; the pool
 * follows where it goes, This Mac or a project.
 */

/** On This Mac, with no project: the Mac itself, files, a one-off bit of code, something to learn, write or sort out. */
export const ON_THIS_MAC: readonly string[] = [
  // The Mac
  'free up space on this Mac',
  'find what’s holding port 6196',
  'work out why this Mac is slow',
  'find out what’s using my battery',
  'find the biggest files I haven’t opened this year',
  'clear out the Xcode simulators I no longer use',
  'prune the Docker images nothing uses',
  'list the apps that start when I log in',
  'see which apps I haven’t opened in six months',
  'check my backups are actually running',
  'find out what’s been writing to the disk all day',
  'find the launch agents I forgot I installed',
  'see what’s listening on the network on this Mac',
  'list my browser extensions and what each can read',
  'check whether this Mac needs any updates',
  'find leftovers from apps I’ve deleted',
  'clear the caches that are safe to clear',
  'find out why the fans keep spinning up',
  'find what’s using the GPU',
  'list the apps that are still Intel-only',
  'find the fonts I installed and never use',
  'check whether Time Machine has room for another month',
  'turn off notifications from apps I never open',
  'check my disk’s health',
  'see how much space Mail takes and what to do about it',
  // Files
  'tidy my desktop into folders by kind',
  'rename the screenshots on my desktop by date',
  'archive last year’s screenshots into one folder',
  'empty Downloads of installers I’ve already run',
  'sort my Downloads folder by what each file is',
  'find duplicate photos in my Pictures folder',
  'convert the HEIC photos on my desktop to JPEG',
  'shrink the PDFs in Documents that are over 20 MB',
  'merge the scans on my desktop into one PDF',
  'gather this year’s invoices into one folder',
  'turn the receipts in Downloads into a spreadsheet',
  'find every document that mentions my lease',
  'find the newest version of my CV',
  'rename the trip photos by where they were taken',
  'pull the tables out of a PDF into a CSV',
  'turn a voice memo into notes',
  'turn photos of whiteboards into text',
  'compare two versions of a document and say what changed',
  'give the files in Documents names that sort sensibly',
  // The developer's Mac
  'find the folders with the most node_modules',
  'clean up old Homebrew versions',
  'list the Homebrew packages that are out of date',
  'make a Brewfile of everything installed',
  'check which Python versions are installed and where',
  'find out which Node version each repo expects',
  'remove worktrees whose branches are gone',
  'find repos with work I never pushed',
  'find branches across my repos that merged long ago',
  'find out which of my repos are behind their remote',
  'find large files I committed to a repo by mistake',
  'check my SSH keys and which hosts use them',
  'check my git config for anything odd',
  'find what makes my shell slow to start',
  'tidy my .zshrc',
  'make aliases for the commands I type most',
  'set up a new machine’s dotfiles from this one',
  'find why npm install fails on this Mac',
  'check which dev servers clash on a port',
  'check whether any of my certificates expire soon',
  'find which of my repos use an old React',
  // A bit of code
  'explain what a command does before I run it',
  'explain a stack trace I paste in',
  'write a script that resizes every image in a folder',
  'write a regex for UK postcodes',
  'turn a curl command into a fetch call',
  'turn a JSON file into TypeScript types',
  'write a git hook that stops me committing secrets',
  'write a weekly job that tidies Downloads',
  'write a small CLI to search my notes',
  'benchmark JSON parsing in Bun and Node',
  'convert a screen recording into a GIF for a pull request',
  'make a favicon from an SVG',
  'check a website for broken links',
  'find out why a page loads slowly',
  'download a site’s docs to read offline',
  'explain what a GitHub Action is doing',
  'read a library’s changelog before I upgrade it',
  'find a library for parsing dates in Rust',
  'check what a library’s licence lets me do',
  // Learn
  'explain how CRDTs work, with a small example',
  'explain SQLite’s WAL like I build apps',
  'explain colour spaces like I build UIs',
  'teach me enough Swift to read an app’s source',
  'plan a week of learning Rust, an hour a day',
  'read a paper and give me the one idea worth keeping',
  'explain a macOS error code',
  'find out what a process with an odd name is',
  'find a good talk on designing calm software',
  'find out how other apps design an empty home screen',
  'find writing on good error messages',
  'summarise what changed in TypeScript this year',
  'compare Bun and pnpm for a monorepo like mine',
  'compare note-taking apps for someone who writes in Markdown',
  // Write
  'draft a reply to a tricky email',
  'tighten a paragraph I’ve written',
  'proofread a post in British English',
  'turn rough notes into an agenda',
  'summarise a long thread into its decisions',
  'write release notes anyone can follow from a list of commits',
  'write alt text for a few screenshots',
  'write a cover letter from my CV and a job post',
  'find a better word than “seamless”',
  'write a polite no to a meeting',
  'turn a talk’s transcript into a blog post',
  // Around it
  'plan a weekend in Lisbon',
  'compare broadband deals for my postcode',
  'research standing desks under £500',
  'find a quiet keyboard with a UK layout',
  'work out a budget from a bank statement',
  'split a bill between friends from a receipt',
  'find trains from London to Edinburgh on Friday',
  'make a packing list for a week of hiking',
  'turn a recipe for four into one for two',
  'plan the week’s meals from what’s in the fridge',
  'find a time for a call across London and San Francisco',
  'remind me what I was working on last Friday',
  'count the hours I spent in meetings this week',
  'find out when my passport expires from its scan',
]

/** In a project: its code, its tests, its build, its issues and pull requests. */
export const IN_A_PROJECT: readonly string[] = [
  'find the slowest tests',
  'find the tests that flake, and why',
  'list the TODOs worth doing',
  'find code nothing calls any more',
  'update the dependencies that are safe to update',
  'find what makes the build slow',
  'explain how it’s put together, with a diagram',
  'write the setup steps the README is missing',
  'find the biggest things in the bundle',
  'check the dependencies for known vulnerabilities',
  'find where errors are swallowed quietly',
  'add tests where coverage is thinnest',
  'clear the lint warnings',
  'find copy that narrates what’s on screen',
  'check the app for accessibility problems',
  'find what blocks the main thread',
  'look for queries run once per row',
  'review what changed since the last release',
  'draft release notes since the last tag',
  'find the pull requests waiting longest for review',
  'list the issues nobody has touched in a month',
  'find duplicate issues',
  'explain the last week of commits',
  'find the riskiest file to change',
  'find components that belong in the kit',
  'check the dark theme for contrast',
  'find colours that should be tokens',
  'check every screen at the narrowest window',
  'find words that aren’t British English',
  'find environment variables nothing reads',
  'make the dev server start faster',
  'check the migrations for anything that can’t be undone',
  'find feature flags that are always on',
  'draw how a request flows through it',
  'find functions longer than a screen',
  'find where types fall back to any',
  'look for secrets committed by mistake',
  'find CI steps that could run side by side',
  'find where one thing is done three ways',
  'check the error messages say what to do next',
  'find packages it could drop',
  'see what the next major React would take',
  'profile startup and say what’s slow',
  'find memory that grows in long sessions',
  'write the docs its public API is missing',
  'find errors that repeat in the logs',
  'find tests that test the mock, not the code',
  'check the keyboard shortcuts still work',
  'find animations that ignore reduced motion',
  'find screens with no empty state',
  'find the slowest queries',
  'find dead links in the docs',
]

/** How long an idea stands before another takes its place, while nothing is written. */
const EVERY = 150_000

const draw = () => Math.random()

/** The idea standing now: one at random each time it's shown, another now and then while nothing is written, or when asked. */
export function useIdea(pool: readonly string[], resting: boolean) {
  const [seed, setSeed] = useState(draw)
  const at = (value: number) => Math.floor(value * pool.length)
  const idea = pool[at(seed)]!
  const another = () => {
    let next = Math.random()
    while (at(next) === at(seed)) next = Math.random()
    setSeed(next)
  }
  useEffect(() => {
    if (!resting) return
    const every = window.setInterval(() => {
      // Not while the window is away or the composer has the person's attention.
      if (document.hidden || document.activeElement instanceof HTMLTextAreaElement) return
      setSeed(Math.random())
    }, EVERY)
    return () => window.clearInterval(every)
  }, [resting])
  return { idea, another }
}

/** "Ask Althar to …", the idea pressable into the composer, and another at once. */
export function Ideas({ idea, onTake, onAnother }: { idea: string; onTake: () => void; onAnother: () => void }) {
  return (
    <p className={s.line}>
      <span className={s.ask}>Ask Althar to</span> {/* A span, not a button, so the sentence wraps as one line of words. */}
      <span
        key={idea}
        role="button"
        tabIndex={0}
        className={s.idea}
        onClick={onTake}
        onKeyDown={(event) => {
          if (event.key !== 'Enter' && event.key !== ' ') return
          event.preventDefault()
          onTake()
        }}
      >
        {idea}
      </span>
      <button type="button" className={s.another} aria-label="Another idea" title="Another idea" onClick={onAnother}>
        <Icon name="reload" size={15} />
      </button>
    </p>
  )
}
