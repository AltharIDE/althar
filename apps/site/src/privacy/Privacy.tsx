import type { ReactNode } from 'react'

import { LINKS } from '../content/facts'
import { Footer } from '../shared/footer/Footer'
import { Nav } from '../shared/Nav'
import { Night, night as n, Readout, Window } from '../shared/night/Night'
import s from './Privacy.module.css'

/*
 * The privacy policy for Althar on a computer, the phone app and this site
 * (the App Store's and Google Play's policy address): the night window the
 * other pages open on, the date and the two answers people look for first along
 * its top, and the page itself on the thesis's cream paper under it, one
 * reading column. Every claim here is what the code does
 * (apps/desktop/src/main/diagnostics/usageData.ts, crashReports.ts, report/,
 * this site's lib/analytics.ts,
 * apps/relay/PROTOCOL.md section 10, and althar-mobile's src/ and modules/);
 * change this page when that changes, and when the phone app gains a library
 * that talks to anyone. Althar's relay isn't running yet (its names,
 * eu. and na.althar-relay.net, don't exist), and released desktop builds hold
 * it off (apps/desktop/src/main/preferences/heldFeatureFlags.ts): before its
 * first machine answers, for anyone, change what this page says of it, and
 * before a desktop release turns it on, "Accounts: None" at the top too.
 */

/** When this page last changed. */
const UPDATED = '25 Dec 2026'

/** Where privacy questions and deletion requests go. */
const MAIL = 'mailto:hello@althar.ai'

interface Part {
  id: string
  title: string
  body: ReactNode
}

const PARTS: Part[] = [
  {
    id: 'short',
    title: 'The short version',
    body: (
      <>
        <p>
          Althar runs on your computer. Your code, your prompts and what your agents write stay there, or go to the agents’ own providers,
          under your own accounts. Althar has no account of its own and no server that can read your work.
        </p>
        <p>
          The app on your computer sends us two small things, both anonymous and both on until you turn them off:{' '}
          <strong>usage data</strong>, the steps people take, and <strong>crash reports</strong>, what failed in Althar’s own code. A{' '}
          <strong>problem report</strong> goes only when you write one and press send. This site sets no cookies, and counts visits{' '}
          <a href="#site">without telling us who you are</a>.
        </p>
        <p>
          <a href="#phone">Althar for iPhone and Android</a> has no analytics or crash reports of ours. It connects to your own home, the
          computer or server that runs Althar for you. <a href="#relay">Our relay</a>, which can carry that connection without being able to
          read it, isn’t running yet. On Android, Google’s code reader sends Google some figures about itself.
        </p>
      </>
    ),
  },
  {
    id: 'usage',
    title: 'Usage data',
    body: (
      <>
        <p>
          To see whether Althar works for the people who try it, the app records a few steps, each with a few plain properties, and nothing
          else:
        </p>
        <ul className={s.ul}>
          <li>Althar started, whether it opened a window, and which version it updated from</li>
          <li>Setup steps shown and completed, how project creation went, and how many repositories each project has</li>
          <li>An agent signed in or reached its usage limit, by agent kind</li>
          <li>Tasks created, plans proposed or decided, and how work started, ended, merged or reopened</li>
          <li>How the first agent turn on a task went, with the agent kind, model family, rough duration and failure category</li>
          <li>Asks opened and answered, who answered them, and roughly how long they waited</li>
          <li>A service connected, work imported, an automation set up or run, or a problem report successfully sent</li>
          <li>How pairing and connections to other homes went, and when workers connected to or disconnected from the desktop home</li>
        </ul>
        <p>
          Each carries Althar’s version, the system and the processor, and a random id that lets us count return visits to this install.
          Usage events never carry paths, project or repository names, prompts, messages, agent output, files, account details or report
          text.
        </p>
      </>
    ),
  },
  {
    id: 'crashes',
    title: 'Crash reports',
    body: (
      <>
        <p>
          When something in Althar fails, the app sends what failed and where in Althar’s code: the error, the lines of the stack, which of
          its processes, the version and the system. For a native crash, only that it happened, when and in which process; the crash dump
          stays on your computer.
        </p>
        <p>
          Before a report goes, the app masks paths under your home folder, your projects’ and repositories’ names, your name on the
          computer, email addresses and anything that looks like a key or a token. At most a few go each launch, and the same one once.
        </p>
      </>
    ),
  },
  {
    id: 'where',
    title: 'Where they go, and how to stop them',
    body: (
      <>
        <p>
          Usage data and crash reports go to <a href="https://posthog.com">PostHog</a>, in the US, straight from the app. PostHog keeps
          person profiles off and doesn’t use your IP address to look up your location. The same random install id also appears in a problem
          report when you choose to send one.
        </p>
        <p>
          Each has its own switch in Settings, and the first screen shows the crash reports one. With either off, the app sends nothing for
          it. Both stay off while <code>DO_NOT_TRACK</code> is set, and builds you make yourself never send either.
        </p>
      </>
    ),
  },
  {
    id: 'reports',
    title: 'Problem reports',
    body: (
      <>
        <p>
          You can send a problem report from the app. It holds what you write, the email if you give one, and facts about the app: the
          versions, the screen you were on, your agents and the last errors. A screenshot and the tail of the logs go too, unless you leave
          them out, and you can see all of it before sending. The logs are masked like crash reports.
        </p>
        <p>
          It goes through Althar’s report service on Cloudflare into our issue tracker, <a href="https://linear.app">Linear</a>, where only
          the team reads it. We use the email only to reply. Ask, and we’ll delete the report.
        </p>
      </>
    ),
  },
  {
    id: 'others',
    title: 'What else the desktop app talks to',
    body: (
      <>
        <ul className={s.ul}>
          <li>
            <strong>Your agents’ providers.</strong> Claude Code talks to Anthropic, Codex to OpenAI, and so on, under your own account and
            their own terms. Althar sits on your computer beside them and passes nothing to us.
          </li>
          <li>
            <strong>Where your code and tickets live.</strong> GitHub, GitLab or Bitbucket, Linear, Jira, Trello or ClickUp, on their sites
            or your own servers: only the ones you connect, with the access you give them, and git’s own remotes as you push and pull.
          </li>
          <li>
            <strong>GitHub’s releases</strong>, to check for updates to Althar and to the agents it installs.
          </li>
          <li>
            <strong>OpenRouter</strong>, for the public list of models and what they cost. No account, nothing of yours.
          </li>
          <li>
            <strong>Hugging Face</strong>, once, to download the speech model when you first dictate. Dictation itself runs on your
            computer; what you say never leaves it.
          </li>
        </ul>
      </>
    ),
  },
  {
    id: 'phone',
    title: 'The phone app',
    body: (
      <>
        <p>
          The phone app, Althar for iPhone and Android, has no account and no analytics, crash reporting, advertising or tracking of ours.
          We receive nothing from it, and no server of ours is between it and your home today.
        </p>
        <p>
          It connects to the home you pair it with, at the address in that home’s pairing code: on your local network, a private network you
          set up such as <a href="https://tailscale.com">Tailscale</a>, or a server’s own address. The connection is encrypted, and the
          phone accepts only that home’s key. This is what goes over it, so that you can work on your home from your phone:
        </p>
        <ul className={s.ul}>
          <li>To pair: the code’s one-time token, a public key made for that home, and the name “iPhone” or “Android phone”</li>
          <li>
            After that: what you write and choose, such as messages to agents, the photos you add to them, new tasks, and stopping or
            resuming them
          </li>
          <li>
            If you set up approvals: a public key made for them, with proof that it’s kept in the phone’s secure hardware. On an iPhone,
            Apple gives that proof, so the phone asks Apple for it
          </li>
          <li>When the phone last failed to reach your home, sent to that home once it can be reached</li>
          <li>Back to the phone: your projects, tasks, conversations, file changes, what agents made and your plan usage</li>
        </ul>
        <p>
          Your home treats what you send like anything done on it: it keeps it there, your agents’ providers get what is meant for them, and
          the home’s own usage data and crash reports follow the switches above.
        </p>
        <p>It asks your phone for little, and uses it only for this:</p>
        <ul className={s.ul}>
          <li>
            <strong>Camera</strong>, to scan a pairing code or take a photo for a message. The code is read on the phone, and no picture of
            it is kept or sent. You can paste the code instead.
          </li>
          <li>
            <strong>Photos</strong>, only the ones you choose for a message, in the phone’s own picker. Each is made smaller on the phone,
            without its location, and goes to your home with the message.
          </li>
          <li>
            <strong>Local network</strong> (iPhone), to reach your home.
          </li>
          <li>
            <strong>Clipboard</strong>, only when you paste a code or a picture.
          </li>
        </ul>
        <p>
          It never asks for your microphone, contacts, location or your whole photo library. A web link you tap in a conversation opens in
          your browser, under that site’s own terms.
        </p>
      </>
    ),
  },
  {
    id: 'relay',
    title: 'Our relay, not running yet',
    body: (
      <>
        <p>
          Althar’s relay is a server of ours that can carry the connection when your phone is away from your home’s network.{' '}
          <strong>It isn’t running yet</strong>, so nothing goes through it. It’s also off in the Althar we release for computers, and no
          setting there turns it on. A server running <code>althar-host</code> will use it only if whoever runs that server sets it up, with
          a pass from us. We’ll change this page before it starts.
        </p>
        <p>
          The phone is ready for it, and will use it only for a home that has it on, after trying the home’s own address. The connection
          stays encrypted from the phone to the home, and the phone still accepts only that home’s key, so the relay can’t read what passes
          or change it.
        </p>
        <p>
          When you pair, the one-time token and the phone’s public key go straight to the home, never through the relay. The phone then
          connects to the home for the first time, before it says Paired, and that connection can use the relay like any later one.
        </p>
        <p>For a connection it carries, the relay will see:</p>
        <ul className={s.ul}>
          <li>Which home it’s for, by the home’s id, and whether that home is connected</li>
          <li>The internet address the phone connects from</li>
          <li>When the connection opened and closed, and how much data passed</li>
        </ul>
        <p>
          Its logs will keep the home’s id and the amounts of data for 7 days, and the internet address only while we need it to stop abuse.
          It won’t learn who you are, or what you or your agents write.
        </p>
      </>
    ),
  },
  {
    id: 'google',
    title: 'Apple, Google and other companies',
    body: (
      <>
        <p>
          On Android, the camera’s code reader is Google’s <a href="https://developers.google.com/ml-kit">ML Kit</a>. It reads on your
          phone, and neither the pictures nor what they say go to Google. ML Kit does{' '}
          <a href="https://developers.google.com/ml-kit/android-data-disclosure">send Google figures about itself</a>: device and app
          information, identifiers, performance, settings and error codes, encrypted, for diagnostics and usage analytics, under{' '}
          <a href="https://policies.google.com/privacy">Google’s privacy policy</a>. They don’t come to us, and the app has no switch for
          them. The iPhone app has no ML Kit.
        </p>
        <p>
          Apple and Google run the stores, and may show us download counts and crash reports for the app, as your phone’s own settings
          allow. If you reach your home over Tailscale or another network service, it carries the connection under its own terms.
        </p>
        <p>We sell no one’s data, and share none for advertising.</p>
      </>
    ),
  },
  {
    id: 'kept',
    title: 'What the phone keeps',
    body: (
      <>
        <ul className={s.ul}>
          <li>
            <strong>A key for each home</strong>, in the iPhone’s keychain or Android’s keystore. The private half never leaves the phone,
            and isn’t synced or backed up.
          </li>
          <li>
            <strong>Your homes</strong>: their names, addresses (at our relay too, where a home has it on) and certificates, and when the
            phone last couldn’t reach one, until it has told that home. These are in the phone’s secure storage, with which projects you
            pinned.
          </li>
          <li>
            <strong>A copy of what you read</strong>, so it shows when you open the app: projects, tasks, conversations and plan usage, not
            file changes. It’s encrypted. A copy older than 14 days isn’t shown, and is deleted the next time the app saves.
          </li>
          <li>
            <strong>Drafts and anything not yet sent</strong>, encrypted too. A draft stays until you send or erase it, or forget the home.
            Set aside, on something that may not have arrived, stops retrying it and keeps its text as a draft.
          </li>
        </ul>
        <p>On Android none of it is backed up. A backup of an iPhone can’t open the encrypted copy on another phone.</p>
      </>
    ),
  },
  {
    id: 'site',
    title: 'This website',
    body: (
      <>
        <p>
          althar.ai sets no cookies and keeps nothing in your browser. It’s served by Cloudflare, which keeps the usual short-lived request
          logs to run and protect the site. The download button asks GitHub, from your browser, for the latest release.
        </p>
        <p>
          To see which pages people read and how they found us, the site counts visits with <a href="https://posthog.com">PostHog</a>, in
          the US. It sends the pages you open and when you leave them, presses on Download and on links to our GitHub, the site or campaign
          link you came from, and your browser, system, language, time zone and screen size. It doesn’t record your screen or what you type.
        </p>
        <p>
          To count visitors without a cookie, PostHog turns your internet address and browser into a code that changes each day, so we can’t
          tell who you are or follow you from one day to the next. If your browser sends Do Not Track or Global Privacy Control, the site
          sends PostHog nothing.
        </p>
        <p>
          A phone’s pairing link opens <code>althar.ai/pair</code>. The code in it comes after the <code>#</code>, which your browser never
          sends to us, and visits to that page aren’t counted.
        </p>
      </>
    ),
  },
  {
    id: 'delete',
    title: 'How long, and deleting it',
    body: (
      <>
        <ul className={s.ul}>
          <li>
            <strong>One home on your phone:</strong> open the home’s page and press Forget. The phone deletes its key for that home, its
            saved address, the copy and your drafts. The ids of projects you pinned stay.
          </li>
          <li>
            <strong>The whole phone app:</strong> on Android, deleting it removes all it kept. On iPhone, forget each home first: iOS can
            keep keychain entries, such as keys and home addresses, after an app is deleted.
          </li>
          <li>
            <strong>A first pairing that didn’t finish</strong> can leave its key on the phone, with no home to forget and no button to
            remove it. On iPhone it can stay after the app is deleted. Pairing that home and then forgetting it removes it.
          </li>
          <li>
            <strong>Your phone, as your home knows it:</strong> remove it on the home. On a computer, use Pair a phone…; on a server, find
            its id with <code>althar-host devices --profile &lt;path&gt;</code>, then run{' '}
            <code>althar-host revoke-device --profile &lt;path&gt; --device-id &lt;id&gt;</code>. It can no longer connect. Once the phone
            reaches the home and is refused, it tries to clear its copy of what you read; press Forget on the phone to remove what remains.
            The home keeps a record of the removed device, on your own machine.
          </li>
          <li>
            <strong>Permissions:</strong> turn the camera or local network off in your phone’s settings at any time.
          </li>
          <li>
            <strong>Usage data and crash reports:</strong> their switches in Settings stop any more being sent. We haven’t set a time limit
            of our own on what PostHog already holds.
          </li>
          <li>
            <strong>Problem reports:</strong> kept until we delete them. Ask, and we will.
          </li>
          <li>
            <strong>What ML Kit sent from Android:</strong> Google holds it. We can’t delete it and don’t set how long it’s kept. See{' '}
            <a href="https://policies.google.com/technologies/retention">how long Google keeps data</a>, and{' '}
            <a href="https://policies.google.com/privacy">Google’s privacy policy</a> for how to ask Google about it.
          </li>
        </ul>
        <p>
          To ask us to delete anything we hold, or to stop using it, email <a href={MAIL}>hello@althar.ai</a>.
        </p>
      </>
    ),
  },
  {
    id: 'who',
    title: 'Who we are',
    body: (
      <>
        <p>
          Althar is an open-source project, not a company yet, and nothing is sold. Until there is a company, Balazs Otakomaiya publishes
          the Althar apps and althar.ai, and is responsible for the data this page describes.
        </p>
        <p>
          This is the privacy policy for all of them. For a question or a request about your data, email <a href={MAIL}>hello@althar.ai</a>.
          The code of the app on your computer is in the <a href={LINKS.repo}>repository</a>, to read for yourself.
        </p>
      </>
    ),
  },
]

export function Privacy() {
  return (
    <div className={s.page}>
      <Nav dark />

      <main id="main" tabIndex={-1}>
        <Night head>
          <Window
            className={s.window}
            deck={
              <>
                <Readout label="Updated" href={`${LINKS.repo}/commits/main/apps/site/src/privacy/Privacy.tsx`}>
                  <b>{UPDATED}</b>
                </Readout>
                <Readout label="Cookies" href="#site" at="mid">
                  <b>None</b>
                </Readout>
                <Readout label="Accounts" href="#short" at="end">
                  <b>None</b>
                </Readout>
              </>
            }
          >
            <div className={n.head}>
              <p className={n.over}>
                <span className={n.overLit}>Privacy policy</span>
                <span>What Althar sends, and to whom</span>
              </p>
              <h1 className={n.headline}>Your work stays on your own machines.</h1>
            </div>
          </Window>
        </Night>

        <article className={s.article}>
          {PARTS.map((p, i) => (
            <section key={p.id} id={p.id} className={s.part} aria-labelledby={`${p.id}-h`}>
              <h2 id={`${p.id}-h`} className={s.h2}>
                <span className={s.no}>{String(i + 1).padStart(2, '0')}</span>
                {p.title}
              </h2>
              {p.body}
            </section>
          ))}
        </article>
      </main>

      <Footer />
    </div>
  )
}
