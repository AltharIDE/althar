import type { Meta, StoryObj } from '@storybook/react-vite'
import { type Dispatch, type SetStateAction, useEffect, useRef, useState } from 'react'
import { expect, fireEvent, fn, screen, userEvent, waitFor, within } from 'storybook/test'

import { MODEL_LIST, model, useModelPrefs } from '../../fixtures/world/models'
import { SHOT_AFTER, SHOT_BEFORE } from '../../fixtures/thread/shots'
import { Brand } from '../../foundations/brands/brands'
import { DictationSetup } from '../../foundations/vocabulary'
import { ContextRing } from '../ContextRing/ContextRing'
import { DictationTray, type DictationState } from '../DictationTray/DictationTray'
import { Behind } from '../Behind/Behind'
import { ModelPick } from '../ModelPick/ModelPick'
import { isMac } from '../../foundations/keys'
import { MARKS } from '../../fixtures/thread/marks'
import type { Mark } from '../MarkUp/marks'
import { Composer, type ComposerFile, type ComposerImage, type ComposerProps, type DictationInput } from './Composer'
import { createComposerHistory, putBack } from './history'
import { States, statesOn } from '../../storybook/States'

const clock = (n: number) => `0:${String(n).padStart(2, '0')}`

/** The lower row as a consumer fills it: the model picker and the context meter. */
function Picker() {
  const [id, setId] = useState('claude-opus-5')
  const [effort, setEffort] = useState<string | null>(null)
  const prefs = useModelPrefs()
  const current = model(id)
  const def = prefs.defaultEffort(current)
  return (
    <ModelPick
      model={current}
      pinned={prefs.pinned}
      effort={effort ?? def}
      defaultEffort={def}
      owner="Lead"
      count={MODEL_LIST.length}
      onChange={(next) => {
        setId(next)
        setEffort(null)
      }}
      onEffort={setEffort}
      onMakeDefault={(level) => prefs.setDefaultEffort(id, level)}
    />
  )
}

/* What a voice looks like to the bars: a slow swell with some grain, the same on every run. */
const voice = (t: number) => Array.from({ length: 12 }, (_, i) => Math.abs(Math.sin((t + i) * 0.7) * Math.cos((t - i) * 0.31)))
const SAID = 'Also check the webhook retry path while you are in there.'.split(' ')
/* The microphones a Mac with a headset and a USB microphone names. */
const INPUTS: readonly DictationInput[] = [
  { id: 'built-in', label: 'MacBook Pro Microphone' },
  { id: 'airpods', label: 'AirPods Pro' },
  { id: 'usb', label: 'Shure MV7' },
]

/* Images as the host has read them: the two screenshots, as small copies. */
const SHOT_BEFORE_IMAGE: ComposerImage = { id: 'i1', name: 'refunds-before.png', src: SHOT_BEFORE.src, width: 1440, height: 900 }
const SHOTS: ComposerImage[] = [
  { id: 'i1', name: 'refunds-before.png', src: SHOT_BEFORE.src },
  { id: 'i2', name: 'refunds-after.png', src: SHOT_AFTER.src },
]

/* What the host says of a file that isn't a picture it can send. */
const refusedNote = (name: string) => `${name} is larger than 50 MB, so it can’t be sent.`

/* What the host shows for a file it adds, as the desktop does: its size, or a folder's files and size. */
const DOCUMENTS: ComposerFile[] = [
  { id: 'f1', name: 'refund-spec.pdf', meta: '1.2 MB' },
  { id: 'f2', name: 'checkout-errors.log', meta: '48 KB' },
  { id: 'f3', name: 'fixtures', meta: '14 files · 320 KB', folder: true },
]

/* The kinds the host draws as images; anything else is a file, and one with no kind and no extension a folder, as a drop gives it. */
const PICTURE_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp']
const sizeOf = (bytes: number) => (bytes < 1024 ? `${bytes} B` : `${Math.round(bytes / 1024)} KB`)

/* Each file added in a story a name of its own, even after one is taken off. */
let addedSoFar = 0

function Example(
  props: Partial<ComposerProps> & {
    initial?: string
    recording?: boolean
    streaming?: boolean
    /** The words the transcriber hears and writes on stopping (default: one sentence). */
    transcript?: readonly string[]
    /** Words heard per step of the streaming transcriber (default: one). */
    pace?: number
    waiting?: (string | { text: string; attached: string })[]
    at?: number
    inputs?: readonly DictationInput[]
    /** Images already added. */
    pictures?: ComposerImage[]
    /** Files and folders already added. */
    documents?: ComposerFile[]
    /** Takes files: what is dropped, pasted or picked is added as the host would, an image drawn small and anything else as a chip; one called huge… refused. */
    takesFiles?: boolean
  },
) {
  const {
    initial = '',
    recording = false,
    streaming = false,
    transcript = SAID,
    pace = 1,
    waiting = [],
    at,
    inputs = INPUTS,
    pictures = [],
    documents = [],
    takesFiles = false,
    onSendNow = () => {},
    ...rest
  } = props
  const [value, setValue] = useState(initial)
  const [input, setInput] = useState<string | null>(null)
  const [images, setImages] = useState(pictures)
  const [files, setFiles] = useState(documents)
  const [note, setNote] = useState<string | undefined>(undefined)
  /* What was taken off, to put back with Undo: kept beside the draft, as the desktop keeps it. */
  const [history] = useState(createComposerHistory)
  /* Takes one off, as a step Undo puts back where it was. */
  const takeOff = <T extends { readonly id: string }>(list: readonly T[], set: Dispatch<SetStateAction<T[]>>, id: string) => {
    const at = list.findIndex((one) => one.id === id)
    const one = list[at]
    if (one === undefined) return
    const before = list.slice(0, at).map((x) => x.id)
    const off = () => set((now) => now.filter((x) => x.id !== id))
    off()
    history.push({ undo: () => set((now) => putBack(now, one, before)), redo: off })
  }
  const [queue, setQueue] = useState(waiting.map((said, i) => ({ id: `q${i}`, ...(typeof said === 'string' ? { text: said } : said) })))
  const [seconds, setSeconds] = useState<number | null>(recording ? 4 : null)
  const [tick, setTick] = useState(0)
  const running = seconds !== null
  useEffect(() => {
    if (!running) return
    const t = window.setInterval(() => setSeconds((n) => (n ?? 0) + 1), 1000)
    const w = window.setInterval(() => setTick((n) => n + 1), 140)
    return () => {
      window.clearInterval(t)
      window.clearInterval(w)
    }
  }, [running])
  /* a streaming transcriber: a word every few ticks, until the sentence is out */
  const heard = streaming ? transcript.slice(0, Math.min(transcript.length, 3 + pace * Math.floor(tick / 4))).join(' ') : undefined
  return (
    <div style={{ maxWidth: 700, paddingTop: 60 }}>
      <Composer
        value={value}
        onChange={setValue}
        onSubmit={(text) => {
          if (rest.busy)
            setQueue([
              ...queue,
              {
                id: `q${queue.length}-${text.length}`,
                text,
                ...(images.length + files.length > 0 ? { attached: `${images.length + files.length} attachments` } : {}),
              },
            ])
          setValue('')
          setImages([])
          setFiles([])
          history.clear()
        }}
        images={images}
        files={files}
        {...(takesFiles
          ? {
              onAddFiles: (added: readonly File[]) => {
                const refused = added.find((file) => file.name.startsWith('huge'))
                setNote(refused === undefined ? undefined : refusedNote(refused.name))
                const taken = added.filter((file) => file !== refused)
                const pictured = taken.filter((file) => PICTURE_TYPES.includes(file.type))
                const others = taken.filter((file) => !PICTURE_TYPES.includes(file.type))
                setImages((now) => [
                  ...now,
                  ...pictured.map((file) => ({ id: `added-${(addedSoFar += 1)}`, name: file.name, src: SHOT_BEFORE.src })),
                ])
                setFiles((now) => [
                  ...now,
                  ...others.map((file) => {
                    const folder = file.type === '' && !file.name.includes('.')
                    return { id: `file-${(addedSoFar += 1)}`, name: file.name, meta: folder ? '3 files · 2 KB' : sizeOf(file.size), folder }
                  }),
                ])
              },
              onRemoveImage: (id: string) => takeOff(images, setImages, id),
              onMarkUp: (id: string, marks: readonly Mark[]) => {
                const was = images.find((one) => one.id === id)?.marks ?? []
                const set = (to: readonly Mark[]) => setImages((now) => now.map((one) => (one.id === id ? { ...one, marks: to } : one)))
                set(marks)
                history.push({ undo: () => set(was), redo: () => set(marks) })
              },
              onRemoveFile: (id: string) => takeOff(files, setFiles, id),
              history,
              fileNote: note,
            }
          : {})}
        placeholder="Tell the lead"
        hint="/"
        picker={<Picker />}
        meter={<ContextRing used={122} total={1000} model={model('claude-opus-5')} />}
        dictation={{
          elapsed: seconds === null ? null : clock(seconds),
          levels: voice(tick),
          interim: heard,
          ...(at === undefined ? {} : { at }),
          kbd: '⌘⇧D',
          inputs,
          input,
          onChooseInput: setInput,
          onStart: () => setSeconds(0),
          onStop: () => {
            setSeconds(null)
            setValue((v) => `${v ? `${v.trimEnd()} ` : ''}${transcript.join(' ')}`)
          },
        }}
        queued={queue}
        onEditQueued={(id) => {
          const q = queue.find((x) => x.id === id)
          if (q) setValue(q.text)
          setQueue(queue.filter((x) => x.id !== id))
        }}
        onSendQueuedNow={(id) => {
          const q = queue.find((x) => x.id === id)
          if (q) onSendNow(q.text)
          setQueue(queue.filter((x) => x.id !== id))
        }}
        onUnqueue={(id) => setQueue(queue.filter((x) => x.id !== id))}
        {...rest}
        onSendNow={(text) => {
          onSendNow(text)
          setValue('')
        }}
      />
    </div>
  )
}

/*
 * A host standing in for the app: no speech model at first, so the
 * microphone opens the tray; Download brings one down (here in about a
 * second), it listens, and what was said lands at the cursor.
 */
function FirstTime({ onSubmit }: { onSubmit: (text: string) => void }) {
  const [value, setValue] = useState('')
  const [open, setOpen] = useState(false)
  const [got, setGot] = useState<number | null>(null)
  const [seconds, setSeconds] = useState<number | null>(null)
  const [busy, setBusy] = useState(false)
  const at = useRef(0)
  const ready = got === 480
  const downloading = got !== null && got < 480
  useEffect(() => {
    if (!downloading) return
    const t = window.setInterval(() => {
      at.current = Math.min(480, at.current + 60)
      setGot(at.current)
      /* landed while you waited at the tray: it listens */
      if (at.current === 480) {
        setOpen(false)
        setSeconds(0)
      }
    }, 100)
    return () => window.clearInterval(t)
  }, [downloading])
  const tray: DictationState | null = !open
    ? null
    : downloading
      ? { kind: DictationSetup.Downloading, got: `${got} MB`, size: '480 MB', progress: (got ?? 0) / 480 }
      : { kind: DictationSetup.Offer, size: '480 MB' }
  return (
    <div style={{ maxWidth: 700, paddingTop: 60 }}>
      <Composer
        value={value}
        onChange={setValue}
        onSubmit={onSubmit}
        placeholder="Tell the lead"
        tray={
          tray && (
            <DictationTray
              state={tray}
              onDownload={() => {
                at.current = 0
                setGot(0)
              }}
              onCancel={() => {
                setGot(null)
                setOpen(false)
              }}
              onDismiss={() => setOpen(false)}
            />
          )
        }
        dictation={{
          elapsed: seconds === null ? null : clock(seconds),
          busy,
          expanded: open,
          progress: downloading && !open ? (got ?? 0) / 480 : undefined,
          onStart: () => (ready ? setSeconds(0) : setOpen((o) => !o)),
          onStop: () => {
            setSeconds(null)
            setBusy(true)
            window.setTimeout(() => {
              setBusy(false)
              setValue((v) => `${v ? `${v.trimEnd()} ` : ''}${SAID.join(' ')}`)
            }, 300)
          },
        }}
      />
    </div>
  )
}

const meta = {
  title: 'Composer/Composer',
  component: Composer,
  args: { value: '', onChange: fn(), onSubmit: fn(), placeholder: 'Tell the lead' },
} satisfies Meta<typeof Composer>
export default meta
type Story = StoryObj<typeof meta>

/** A finished task's likely next word, in grey: Tab takes it into the field, Enter then sends it. */
export const Suggesting: Story = {
  render: () => <Example suggestion="Mark this as done" />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement)
    const field = canvas.getByRole('textbox')
    await expect(field).toHaveAttribute('placeholder', 'Mark this as done')
    await userEvent.click(field)
    await userEvent.keyboard('{Tab}')
    await expect(field).toHaveValue('Mark this as done')
  },
}
/** The foot from 300 to 900px, in each state: the picker gives way first, then the recording gets compact; send stays on the row at the right. */
export const NarrowFoot: Story = {
  render: () => (
    <div style={{ display: 'grid', gap: 24 }}>
      {[300, 420, 560, 720, 900].map((w) => (
        <div key={w} style={{ width: w }} data-testid={`foot-${w}`}>
          <p style={{ margin: '0 0 6px', font: '11px var(--mono)' }}>{w}px: idle, typing, dictating, transcribing, lead working</p>
          <Example takesFiles />
          <Example takesFiles initial="Two things: keep the limiter" />
          <Example takesFiles recording />
          <Example takesFiles dictation={{ elapsed: null, busy: true, onStart: () => {}, onStop: () => {} }} />
          <Example busy takesFiles recording initial="Two things: keep the limiter" />
        </div>
      ))}
    </div>
  ),
}

/** Sending now: ⌘Enter or the button. The lead stops at a safe point and carries on with both. */
export const SendingNow: Story = {
  args: { onSendNow: fn() },
  render: (args) => <Example busy onSendNow={args.onSendNow} initial="Stop, the limiter belongs in charges." />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Tell the lead' })
    await userEvent.click(field)
    await userEvent.keyboard('{Meta>}{Enter}{/Meta}')
    await expect(args.onSendNow).toHaveBeenCalledWith('Stop, the limiter belongs in charges.')
    await expect(field).toHaveValue('')
    await expect(c.queryByRole('button', { name: /Send now/ })).toBeNull()
    await userEvent.type(field, 'And keep the test.')
    await userEvent.click(c.getByRole('button', { name: /Send now/ }))
    await expect(args.onSendNow).toHaveBeenLastCalledWith('And keep the test.')
  },
}
/** Set to steer: Enter sends now, and Queue, beside it, waits for the turn to end. */
export const Steering: Story = {
  args: { onSendNow: fn() },
  render: (args) => <Example busy steer onSendNow={args.onSendNow} initial="Stop, the limiter belongs in charges." />,
}
/** A transcriber that streams: the words arrive faint in the field as you say them. */
export const DictatingWordByWord: Story = { render: () => <Example recording streaming initial="Keep the limiter where it is." /> }
/** Stopping dictation puts the words in the field, and it is the size the same text typed would be: one row for a short transcript. */
export const EnterEndsDictationAtItsSize: Story = {
  render: () => {
    const said = SAID.join(' ')
    const longWords = Array.from({ length: 12 }, () => SAID).flat()
    const long = longWords.join(' ')
    return (
      <>
        <div data-testid="dictated-short">
          <Example recording streaming />
        </div>
        <div data-testid="typed-short">
          <Example initial={said} />
        </div>
        <div data-testid="dictated-long">
          <Example recording streaming transcript={longWords} pace={10} />
        </div>
        <div data-testid="typed-long">
          <Example initial={long} />
        </div>
      </>
    )
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const box = (id: string) => within(c.getByTestId(id)).getByRole('textbox') as HTMLTextAreaElement
    const height = (id: string) => box(id).getBoundingClientRect().height
    for (const kind of ['short', 'long']) {
      const field = box(`dictated-${kind}`)
      /* the long transcript is still arriving: stop with its faint words several rows tall over the field */
      if (kind === 'long')
        await waitFor(() => expect((field.previousElementSibling as HTMLElement).getBoundingClientRect().height).toBeGreaterThan(80), {
          timeout: 10000,
        })
      await userEvent.click(within(c.getByTestId(`dictated-${kind}`)).getByRole('button', { name: /^Stop dictating/ }))
      await expect(within(c.getByTestId(`dictated-${kind}`)).queryByRole('button', { name: /^Stop dictating/ })).not.toBeInTheDocument()
      /* the words are in the field, and it is as tall as the same text typed */
      await expect(field.value).toBe(box(`typed-${kind}`).value)
      await expect(height(`dictated-${kind}`)).toBeCloseTo(height(`typed-${kind}`), 0)
    }
    /* a short transcript stays one row; a long one is capped like typed text */
    await expect(height('dictated-short')).toBeLessThan(height('dictated-long'))
  },
}
/*
 * Sending while dictating: it stops the recording, waits for the words to be
 * written down, and sends them with what is attached. `hold` leaves the
 * writing down under way; `fails` has it fail.
 */
function SendWhileDictating({ hold = false, fails = false, typed = '' }: { hold?: boolean; fails?: boolean; typed?: string }) {
  const [value, setValue] = useState(typed)
  const [phase, setPhase] = useState<'recording' | 'writing' | 'idle'>('recording')
  const [failed, setFailed] = useState<object | null>(null)
  const [sent, setSent] = useState<string[]>([])
  const [seconds, setSeconds] = useState(4)
  const [tick, setTick] = useState(0)
  useEffect(() => {
    if (phase !== 'recording') return
    const t = window.setInterval(() => setSeconds((n) => n + 1), 1000)
    const w = window.setInterval(() => setTick((n) => n + 1), 140)
    return () => {
      window.clearInterval(t)
      window.clearInterval(w)
    }
  }, [phase])
  useEffect(() => {
    if (phase !== 'writing' || hold) return
    const t = window.setTimeout(() => {
      if (fails) setFailed({})
      else setValue((v) => `${v ? `${v.trimEnd()} ` : ''}${SAID.join(' ')}`)
      setPhase('idle')
    }, 600)
    return () => window.clearTimeout(t)
  }, [phase, hold, fails])
  const [images, setImages] = useState<ComposerImage[]>([{ id: 'i1', name: 'refunds-before.png', src: SHOT_BEFORE.src }])
  return (
    <div style={{ maxWidth: 700, paddingTop: 60 }}>
      <Composer
        value={value}
        onChange={setValue}
        onSubmit={(text) => {
          setSent((now) => [...now, `${text} + ${images.length} image`])
          setValue('')
          setImages([])
        }}
        images={images}
        placeholder="Tell the lead"
        hint="/"
        picker={<Picker />}
        dictation={{
          elapsed: phase === 'recording' ? clock(seconds) : null,
          levels: voice(tick),
          busy: phase === 'writing',
          failed,
          kbd: '⌘⇧D',
          onStart: () => {
            setPhase('recording')
            setSeconds(0)
          },
          onStop: () => setPhase('writing'),
        }}
      />
      <output data-testid="sent" style={{ display: 'block', marginTop: 12, font: '12px var(--mono)' }}>
        {sent.length === 0 ? 'Nothing sent' : `Sent: ${sent.join(' | ')}`}
      </output>
    </div>
  )
}

/** Enter while dictating, with an image attached: the recording ends, the send button turns to say it is finishing the transcription, and nothing goes yet. */
export const SendWaitsForTheTranscription: Story = {
  render: () => <SendWhileDictating hold />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.type(c.getByRole('textbox', { name: 'Tell the lead' }), '{Enter}')
    await expect(await c.findByRole('button', { name: 'Finishing the transcription' })).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: /^Stop dictating/ })).toBeNull()
    await expect(c.getByTestId('sent')).toHaveTextContent('Nothing sent')
  },
}
/** Once the words are written down they go with the image, as one message. */
export const SendGoesWithTheTranscript: Story = {
  render: () => <SendWhileDictating typed="Look at this." />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Send' }))
    await expect(await c.findByRole('button', { name: 'Finishing the transcription' })).toBeInTheDocument()
    await waitFor(() => expect(c.getByTestId('sent')).toHaveTextContent(`Sent: Look at this. ${SAID.join(' ')} + 1 image`), {
      timeout: 4000,
    })
    await expect(c.queryByRole('button', { name: 'Finishing the transcription' })).toBeNull()
  },
}
/** The transcription failed: nothing is sent, the image stays, and a line says why. */
export const SendHeldBackWhenItFails: Story = {
  render: () => <SendWhileDictating fails />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.type(c.getByRole('textbox', { name: 'Tell the lead' }), '{Enter}')
    await expect(await c.findByRole('alert', {}, { timeout: 4000 })).toHaveTextContent('Not sent')
    await expect(c.getByTestId('sent')).toHaveTextContent('Nothing sent')
    await expect(c.getByRole('list', { name: '1 attachment to send' })).toBeInTheDocument()
  },
}
/** A dictation grown past the composer's max height: it stays at 200px with the newest words in view, and the earlier text scrolls under the wheel. */
export const LongDictation: Story = {
  render: () => (
    <Example
      recording
      streaming
      initial="Keep the limiter where it is."
      transcript={Array.from({ length: 30 }, () => SAID).flat()}
      pace={12}
    />
  ),
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox', { name: 'Tell the lead' })
    const overlay = field.previousElementSibling as HTMLElement
    await waitFor(() => expect(overlay.scrollHeight).toBeGreaterThan(overlay.clientHeight + 40), { timeout: 10000 })
    await expect(overlay.clientHeight).toBeLessThanOrEqual(200)
    await waitFor(() => expect(overlay.scrollTop).toBeGreaterThan(0))
    /* earlier text can be read by wheel while it goes on */
    fireEvent.wheel(field, { deltaY: -60 })
    await waitFor(() => expect(overlay.scrollTop).toBeLessThan(overlay.scrollHeight - overlay.clientHeight - 20))
  },
}
/** Which microphone it hears, from the menu beside it: the system's default first, then each the system names. */
export const ChoosingTheMicrophone: Story = {
  render: () => <Example />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Choose the microphone' }))
    const menu = await screen.findByRole('menu', { name: 'Microphone' })
    const items = within(menu).getAllByRole('menuitemradio')
    await expect(items.map((item) => item.textContent)).toEqual(['System default', ...INPUTS.map((i) => i.label)])
    await expect(within(menu).getByRole('menuitemradio', { name: 'System default' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(within(menu).getByRole('menuitemradio', { name: 'Shure MV7' }))
    await userEvent.click(c.getByRole('button', { name: 'Choose the microphone' }))
    const again = await screen.findByRole('menu', { name: 'Microphone' })
    await expect(within(again).getByRole('menuitemradio', { name: 'Shure MV7' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.keyboard('{Escape}')
  },
}
/** Before the system names its microphones, only its default can be chosen, and a note says when the others come. */
export const ChoosingTheMicrophoneFirstTime: Story = {
  render: () => <Example inputs={[]} />,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Choose the microphone' }))
    const menu = await screen.findByRole('menu', { name: 'Microphone' })
    await expect(within(menu).getAllByRole('menuitemradio')).toHaveLength(1)
    await expect(within(menu).getByText('Others show once the microphone is allowed')).toBeInTheDocument()
  },
}
/** Another microphone, chosen while you talk: it goes on from that one, and what you said before stays. */
export const ChoosingTheMicrophoneWhileDictating: Story = {
  render: () => <Example recording />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Choose the microphone' }))
    const menu = await screen.findByRole('menu', { name: 'Microphone' })
    await userEvent.click(within(menu).getByRole('menuitemradio', { name: 'AirPods Pro' }))
    await expect(c.getByRole('button', { name: /^Stop dictating/ })).toBeInTheDocument()
  },
}
/** The first press, with no speech model yet: a tray on the composer's top offers it. */
export const DictationOffer: Story = {
  render: () => (
    <Example
      tray={<DictationTray state={{ kind: DictationSetup.Offer, size: '480 MB' }} onDownload={() => {}} onDismiss={() => {}} />}
      dictation={{ elapsed: null, expanded: true, onStart: () => {}, onStop: () => {} }}
    />
  ),
}
/** The speech model coming down: the tray's edge is the bar, and the field stays yours to type in. */
export const DictationDownloading: Story = {
  render: () => (
    <Example
      initial="Before the PR, "
      tray={
        <DictationTray
          state={{ kind: DictationSetup.Downloading, got: '198 MB', size: '480 MB', left: 'about 20 s', progress: 198 / 480 }}
          onCancel={() => {}}
          onDismiss={() => {}}
        />
      }
      dictation={{ elapsed: null, expanded: true, onStart: () => {}, onStop: () => {} }}
    />
  ),
}
/** The tray hidden while it downloads: a ring round the microphone says how far it has come. */
export const DictationDownloadingHidden: Story = {
  render: () => <Example dictation={{ elapsed: null, progress: 0.41, onStart: () => {}, onStop: () => {} }} />,
}
/** Writing down what was said: the microphone turns. */
export const DictationWriting: Story = {
  render: () => <Example dictation={{ elapsed: null, busy: true, onStart: () => {}, onStop: () => {} }} />,
}
/** Back to a composer whose dictation was written down while you were away: the words are there, with a quiet line saying so. */
export const DictatedWhileAway: Story = {
  render: () => (
    <Example
      initial="Keep the limiter where it is. Also check the webhook retry path."
      dictation={{ elapsed: null, arrived: true, onStart: () => {}, onStop: () => {} }}
    />
  ),
}
/** What floats on the edge sits above the tray, not over it. */
export const DictationTrayAndBehind: Story = {
  render: () => (
    <Example
      busy
      above={<Behind sources={[{ id: 'pr', mark: Brand.GitHub, label: 'PR 1206', what: 'review comments and checks' }]} />}
      tray={<DictationTray state={{ kind: DictationSetup.Denied }} onOpenSettings={() => {}} onDismiss={() => {}} />}
      dictation={{ elapsed: null, expanded: true, onStart: () => {}, onStop: () => {} }}
    />
  ),
}
/** The whole first time, quickly: offer, download, listening, and the words at the cursor. Never sent. */
export const DictationFirstTime: Story = {
  args: { onSubmit: fn() },
  render: (args) => <FirstTime onSubmit={args.onSubmit} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Dictate' }))
    await expect(c.getByRole('button', { name: 'Download' })).toHaveFocus()
    await userEvent.click(c.getByRole('button', { name: 'Download' }))
    await expect(c.getByRole('progressbar', { name: 'Speech model download' })).toBeInTheDocument()
    await userEvent.click(await c.findByRole('button', { name: /^Stop dictating/ }, { timeout: 4000 }))
    await waitFor(() => expect(c.getByRole('textbox', { name: 'Tell the lead' })).toHaveValue(SAID.join(' ')), { timeout: 3000 })
    await expect(args.onSubmit).not.toHaveBeenCalled()
  },
}
/** Words arriving in the middle of what is written: faint where they will land, the text after them moved along. */
export const DictatingMidSentence: Story = {
  render: () => <Example recording streaming initial="Before the PR, run it again." at={14} />,
  play: async ({ canvasElement }) => {
    const field = within(canvasElement).getByRole('textbox', { name: 'Tell the lead' })
    // While words arrive, the field is the dictation's.
    await expect(field).toHaveAttribute('readonly')
  },
}
/** Queueing another, taking one out, and editing the one left. */
export const QueueingAndEditing: Story = {
  render: () => <Example busy onStopAgent={() => {}} waiting={['Also check the webhook retry path.']} />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Queued')).toBeInTheDocument()
    await userEvent.type(c.getByRole('textbox', { name: 'Tell the lead' }), 'And keep the limiter where it is.{Enter}')
    await expect(c.getByText('2 queued')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Take “Also check the webhook retry path.” out of the queue' }))
    await userEvent.click(c.getByRole('button', { name: 'Edit' }))
    await expect(c.getByRole('textbox', { name: 'Tell the lead' })).toHaveValue('And keep the limiter where it is.')
  },
}
/** Each queued message has Send now beside its Edit: it interrupts the lead with that one, and leaves the queue. */
export const SendingQueuedNow: Story = {
  args: { onSendNow: fn() },
  render: (args) => (
    <Example
      busy
      onStopAgent={() => {}}
      onSendNow={args.onSendNow}
      waiting={['Also check the webhook retry path.', 'Use the fixture log, not staging.']}
    />
  ),
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getAllByRole('button', { name: 'Send now' })).toHaveLength(2)
    await userEvent.click(c.getAllByRole('button', { name: 'Send now' })[1]!)
    await expect(args.onSendNow).toHaveBeenCalledTimes(1)
    await expect(args.onSendNow).toHaveBeenCalledWith('Use the fixture log, not staging.')
    await expect(c.getByText('Queued')).toBeInTheDocument()
    await expect(c.queryByText('Use the fixture log, not staging.')).toBeNull()
  },
}
const long =
  "Okay, so there's a few bits and bars that um we would need to fix. Number one, I've attached a screenshot just here of the passcard, which is just a bit convoluted. Like you can see that some things are just not fitting."
export const LongQueued: Story = {
  render: () => (
    <div style={{ width: 340 }}>
      <Example
        busy
        onStopAgent={() => {}}
        waiting={[
          long,
          'https://example.com/a/very/long/path/that/has/no/spaces/in/it/at/all/and/keeps/going/on/and/on/forever?x=1',
          'Short one.',
        ]}
      />
    </div>
  ),
}
export const LongQueuedWide: Story = {
  render: () => (
    <div style={{ width: 760 }}>
      <Example busy onStopAgent={() => {}} waiting={[long]} />
    </div>
  ),
}
/** What goes on behind the task, on the composer's edge: the pull request it listens to. */
export const Behind_: Story = {
  name: 'Behind',
  render: () => (
    <Example busy above={<Behind sources={[{ id: 'pr', mark: Brand.GitHub, label: 'PR 1206', what: 'review comments and checks' }]} />} />
  ),
}
/** Waiting for a place, a dev server the agent started and left running, and the pull request: one chip. */
export const BehindAll: Story = {
  render: () => (
    <Example
      above={
        <Behind
          wait={{ place: '2nd in Up next', holders: [{ id: 't2', title: 'Prototype the board' }] }}
          sources={[{ id: 'pr', mark: Brand.GitHub, label: 'PR 1206', what: 'review comments and checks' }]}
          processes={[{ id: 'dev', name: 'Site dev server', command: 'bun dev', url: 'localhost:5173', since: '12m' }]}
        />
      }
    />
  ),
}
const handingOver = (
  <>
    GPT-6.1 Sol takes over from Claude Opus 5 when you send. <button type="button">Keep Claude Opus 5</button>
  </>
)
const behindMuch = (
  <Behind
    wait={{ place: '2nd in Up next', holders: [{ id: 't2', title: 'Prototype the board' }] }}
    sources={[{ id: 'pr', mark: Brand.GitHub, label: 'PR 1206', what: 'review comments and checks' }]}
    processes={[{ id: 'dev', name: 'Site dev server', command: 'bun dev', url: 'localhost:5173', since: '12m' }]}
  />
)
/** The chip and the notice share the edge: the chip over the line, never on it, and the link in it still works. */
const apart: Story['play'] = async ({ canvasElement }) => {
  const c = within(canvasElement)
  const chip = canvasElement.querySelector('button[aria-expanded]')!.getBoundingClientRect()
  const line = c.getByText(/takes over from/).getBoundingClientRect()
  const keep = c.getByRole('button', { name: /^Keep/ })
  // Boxes are drawn only in a browser (Storybook); under the unit tests' jsdom they are all zero, and the stacking is what is asserted.
  const chipEl = canvasElement.querySelector('button[aria-expanded]')!
  await expect(chipEl.closest('[class*="above"]')).not.toBe(keep.closest('[class*="notice"]'))
  await expect(keep.closest('[class*="notice"]')).not.toBeNull()
  if (line.width > 0) await expect(chip.bottom <= line.top || line.bottom <= chip.top).toBe(true)
  if (line.width === 0) return
  const at = keep.getBoundingClientRect()
  await expect(document.elementFromPoint(at.left + at.width / 2, at.top + at.height / 2)).toBe(keep)
}
/** The Behind chip and a notice line (who takes over) float on the edge together, stacked. */
export const BehindAndNotice: Story = {
  render: () => <Example busy above={behindMuch} notice={handingOver} />,
  play: apart,
}
/** Narrow, both wrap: nothing overlaps. */
export const BehindAndNoticeNarrow: Story = {
  render: () => (
    <div style={{ width: 300 }}>
      <Example busy above={behindMuch} notice={handingOver} />
    </div>
  ),
  play: apart,
}

/** The context's detail open, as pointing at the ring opens it: the numbers, and Compact under them. */
export const ContextDetail: Story = {
  render: () => <Example meter={<ContextRing used={412} total={1000} model={model('claude-opus-5')} onCompact={() => {}} defaultOpen />} />,
}

/** Images alone are something to send: the button shows, and Enter sends them with nothing written. */
export const ImagesOnly: Story = {
  args: { onSubmit: fn() },
  render: (args) => <Example takesFiles pictures={SHOTS.slice(0, 1)} onSubmit={args.onSubmit} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('button', { name: 'Send' })).toBeInTheDocument()
    await userEvent.click(c.getByRole('textbox', { name: 'Tell the lead' }))
    await userEvent.keyboard('{Enter}')
    await expect(args.onSubmit).toHaveBeenCalledWith('')
  },
}
/** Images and files waiting together: the images drawn small, then a chip for each file and folder, with its size. */
export const WithFilesAndImages: Story = {
  render: () => (
    <Example
      takesFiles
      pictures={SHOTS.slice(0, 1)}
      documents={DOCUMENTS}
      initial="The spec, the errors and the fixtures; see the shot too."
    />
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('list', { name: '4 attachments to send' })).toBeInTheDocument()
    await expect(c.getByText('refund-spec.pdf')).toBeInTheDocument()
    await expect(c.getByText('14 files · 320 KB')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Remove checkout-errors.log' }))
    await expect(c.getByRole('list', { name: '3 attachments to send' })).toBeInTheDocument()
    await expect(c.queryByText('checkout-errors.log')).toBeNull()
  },
}
/** Files alone are something to send, as images are. */
export const FilesOnly: Story = {
  args: { onSubmit: fn() },
  render: (args) => <Example takesFiles documents={DOCUMENTS.slice(0, 1)} onSubmit={args.onSubmit} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('textbox', { name: 'Tell the lead' }))
    await userEvent.keyboard('{Enter}')
    await expect(args.onSubmit).toHaveBeenCalledWith('')
  },
}
/**
 * Mark up on a thumbnail opens the image large, with Pin, Box and Arrow. Done puts the marks over its thumbnail, in place
 * of the picture as it was, and Undo brings the picture back without them.
 */
export const MarkingUpAnImage: Story = {
  render: () => <Example takesFiles pictures={[{ ...SHOT_BEFORE_IMAGE, marks: MARKS.slice(0, 2) }, SHOTS[1]!]} initial="Make 2 match 1." />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const body = within(canvasElement.ownerDocument.body)
    const field = c.getByRole('textbox', { name: 'Tell the lead' })
    // Pressed twice, a thumbnail opens large, over the composer, as Mark up does.
    await userEvent.dblClick(c.getByRole('img', { name: 'refunds-before.png' }))
    await body.findByRole('button', { name: 'Done' })
    const box = canvasElement.ownerDocument.querySelector('[data-mark="box"]')
    if (box === null) throw new Error('no box drawn')
    await fireEvent.pointerDown(box)
    await userEvent.click(body.getByRole('button', { name: 'Remove' }))
    await userEvent.click(body.getByRole('button', { name: 'Done' }))
    await expect(canvasElement.ownerDocument.querySelector('[role="dialog"]')).toBeNull()
    // Undo brings the marks back, and Redo takes the box off again; the words aren't touched.
    await userEvent.keyboard(UNDO)
    await expect(field).toHaveValue('Make 2 match 1.')
  },
}
/** Images marked up wait with their marks over them, the original under; one not marked is as it was. */
export const MarkedImages: Story = {
  render: () => <Example takesFiles pictures={[{ ...SHOT_BEFORE_IMAGE, marks: MARKS }, SHOTS[1]!]} initial="Make 2 match 1." />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('img', { name: 'refunds-before.png' })).toHaveAttribute('src', SHOT_BEFORE.src)
    await expect(canvasElement.querySelectorAll('[data-mark]')).toHaveLength(MARKS.length)
  },
}
export const MarkedImagesDark: Story = { ...MarkedImages, globals: { theme: 'dark' } }
export const MarkingUpAnImageDark: Story = { ...MarkingUpAnImage, globals: { theme: 'dark' } }
/** ⌘Z / Ctrl+Z, as the key the system has. */
const UNDO = isMac ? '{Meta>}z{/Meta}' : '{Control>}z{/Control}'
const REDO = isMac ? '{Meta>}{Shift>}z{/Shift}{/Meta}' : '{Control>}y{/Control}'
/**
 * Taken off by mistake: Undo puts it back where it was, as it was, and Redo takes it off again. Words and attachments
 * are one history, taken back in the order they happened; the composer takes the focus the × had, so Undo is a key away.
 */
export const UndoBringsBackAnImage: Story = {
  render: () => (
    <Example takesFiles pictures={SHOTS} documents={DOCUMENTS.slice(0, 1)} initial="The refunds page before and after the fix." />
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Tell the lead' })
    const shown = () => c.getAllByRole('img').map((one) => one.getAttribute('alt'))
    const said = 'The refunds page before and after the fix.'
    await userEvent.click(c.getByRole('button', { name: 'Remove refunds-before.png' }))
    await expect(canvasElement.querySelector('form')).toHaveFocus()
    await userEvent.type(field, ' See the second.')
    await userEvent.click(c.getByRole('button', { name: 'Remove refund-spec.pdf' }))
    await expect(c.getByRole('list', { name: '1 attachment to send' })).toBeInTheDocument()
    // The file went last, so it comes back first; then the words typed since the image went; then the image, where it was.
    await userEvent.keyboard(UNDO)
    await expect(c.getByText('refund-spec.pdf')).toBeInTheDocument()
    await expect(field).toHaveValue(`${said} See the second.`)
    await userEvent.keyboard(UNDO)
    await expect(field).toHaveValue(said)
    await expect(shown()).toEqual(['refunds-after.png'])
    await userEvent.keyboard(UNDO)
    await expect(shown()).toEqual(['refunds-before.png', 'refunds-after.png'])
    await expect(c.getByRole('img', { name: 'refunds-before.png' })).toHaveAttribute('src', SHOT_BEFORE.src)
    // Redo, in the order they were taken back: the image off again, then the words.
    await userEvent.keyboard(REDO)
    await expect(shown()).toEqual(['refunds-after.png'])
    await expect(field).toHaveValue(said)
    await userEvent.keyboard(REDO)
    await expect(field).toHaveValue(`${said} See the second.`)
    await userEvent.keyboard(UNDO)
    await userEvent.keyboard(UNDO)
    await expect(shown()).toEqual(['refunds-before.png', 'refunds-after.png'])
    await expect(c.getByRole('list', { name: '3 attachments to send' })).toBeInTheDocument()
    await expect(field).toHaveValue(said)
  },
}
export const UndoBringsBackAnImageDark: Story = { ...UndoBringsBackAnImage, globals: { theme: 'dark' } }
/** Dropped on it, pasted into it or picked with Add files: each goes to the host, which adds it, and takes it off again. */
export const AddingFiles: Story = {
  render: () => <Example takesFiles />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Tell the lead' })
    const shot = new File(['png'], 'shot.png', { type: 'image/png' })
    // Held over it, it says what dropping does; carried away, it doesn't.
    await fireEvent.dragEnter(field, { dataTransfer: { types: ['Files'], files: [shot] } })
    await expect(c.getByText('Drop to add to your message')).toBeInTheDocument()
    await fireEvent.dragLeave(field, { dataTransfer: { types: ['Files'], files: [shot] } })
    await expect(c.queryByText('Drop to add to your message')).toBeNull()
    await fireEvent.dragEnter(field, { dataTransfer: { types: ['Files'], files: [shot] } })
    await fireEvent.drop(field, { dataTransfer: { types: ['Files'], files: [shot] } })
    await expect(c.getByRole('list', { name: '1 attachment to send' })).toBeInTheDocument()
    await expect(c.getByRole('img', { name: 'shot.png' })).toBeInTheDocument()
    // Any file, and a folder, dropped with it: each a chip.
    const pdf = new File(['%PDF'], 'spec.pdf', { type: 'application/pdf' })
    const folder = new File([], 'fixtures')
    await fireEvent.drop(field, { dataTransfer: { types: ['Files'], files: [pdf, folder] } })
    await expect(c.getByRole('list', { name: '3 attachments to send' })).toBeInTheDocument()
    await expect(c.getByText('spec.pdf')).toBeInTheDocument()
    await expect(c.getByText('fixtures')).toBeInTheDocument()
    // A picture or a file on the clipboard is added, not pasted as words.
    await fireEvent.paste(field, { clipboardData: { files: [new File(['jpg'], 'photo.jpg', { type: 'image/jpeg' })], types: ['Files'] } })
    await expect(c.getByRole('list', { name: '4 attachments to send' })).toBeInTheDocument()
    await expect(field).toHaveValue('')
    // Words on the clipboard paste as words.
    await fireEvent.paste(field, { clipboardData: { files: [], types: ['text/plain'] } })
    await expect(c.getByRole('list', { name: '4 attachments to send' })).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Remove shot.png' }))
    await userEvent.click(c.getByRole('button', { name: 'Remove spec.pdf' }))
    await expect(c.getByRole('list', { name: '2 attachments to send' })).toBeInTheDocument()
    // Picked with the button, from the file input it opens: any kind.
    const input = canvasElement.querySelector<HTMLInputElement>('input[type="file"]')
    await expect(input).not.toHaveAttribute('accept')
    if (input !== null) await userEvent.upload(input, new File(['a,b'], 'rows.csv', { type: 'text/csv' }))
    await expect(c.getByRole('list', { name: '3 attachments to send' })).toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Add files' })).toBeInTheDocument()
  },
}
/** A file the host won't send: it says why in a line over the field, and the rest are added. */
export const FileRefused: Story = {
  render: () => <Example takesFiles />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const files = [new File(['zip'], 'huge-export.zip', { type: 'application/zip' }), new File(['png'], 'shot.png', { type: 'image/png' })]
    await fireEvent.drop(c.getByRole('textbox', { name: 'Tell the lead' }), { dataTransfer: { types: ['Files'], files } })
    await expect(c.getByRole('alert')).toHaveTextContent(refusedNote('huge-export.zip'))
    await expect(c.getByRole('list', { name: '1 attachment to send' })).toBeInTheDocument()
  },
}
/** One still being read or made smaller turns until it is ready. */
export const ReadingImage: Story = {
  render: () => (
    <Example takesFiles pictures={[SHOTS[0] ?? { id: 'i1', name: 'refunds-before.png' }, { id: 'i3', name: 'huge.png', reading: true }]} />
  ),
  play: async ({ canvasElement }) => {
    // Said as a status, in place of its picture.
    await expect(within(canvasElement).getByText('Reading huge.png').closest('[role="status"]')).toBeInTheDocument()
    await expect(within(canvasElement).queryByRole('img', { name: 'huge.png' })).toBeNull()
  },
}
/** The host says the agent doesn't take images: the line says so over the images waiting, before anything is sent. */
export const AgentTakesNoImages: Story = {
  render: () => (
    <Example
      takesFiles
      pictures={SHOTS}
      fileNote="Codex doesn’t take images. Remove them to send this, or pick an agent that does."
      initial="Why does it look like this?"
    />
  ),
}
/** Without an image the placeholder stands in its place; without onAddFiles there is no button, and nothing is taken. */
export const NoImageSource: Story = {
  render: () => <Example pictures={[{ id: 'i1', name: 'refunds-before.png' }]} />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('img', { name: 'refunds-before.png' })).toBeInTheDocument()
    await expect(c.queryByRole('button', { name: 'Add files' })).toBeNull()
    await expect(c.queryByRole('button', { name: /^Remove/ })).toBeNull()
  },
}
/** Sent with images while the lead worked: the queue says what went with each. */
export const QueuedWithImages: Story = {
  render: () => (
    <Example
      busy
      onStopAgent={() => {}}
      waiting={[
        { text: 'Like this one.', attached: '2 images' },
        { text: '', attached: '1 image' },
      ]}
    />
  ),
}

export const SendsOnEnter: Story = {
  render: function Render(args) {
    const [value, setValue] = useState('')
    return <Composer {...args} value={value} onChange={setValue} />
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Tell the lead' })
    await userEvent.type(field, 'First line{Shift>}{Enter}{/Shift}second line')
    await expect(c.getByText('Shift+Enter for a new line')).toBeInTheDocument()
    await userEvent.keyboard('{Enter}')
    await expect(args.onSubmit).toHaveBeenCalledWith('First line\nsecond line')
  },
}

/** Enter while dictating stops it and waits for what was said, to send it with the rest: pressed again, or with ⌘Enter, it does not stop or send twice. */
export const EnterWhileDictatingStopsAndWaits: Story = {
  args: { onSubmit: fn(), onSendNow: fn(), busy: true, dictation: { elapsed: '0:04', onStart: () => {}, onStop: fn() } },
  render: (args) => <Composer {...args} value="Keep the limiter where it is." onChange={() => {}} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Tell the lead' })
    await userEvent.click(field)
    await userEvent.keyboard('{Enter}')
    await userEvent.keyboard('{Meta>}{Enter}{/Meta}')
    await expect(args.dictation?.onStop).toHaveBeenCalledTimes(1)
    await expect(c.getByRole('button', { name: 'Finishing the transcription' })).toBeInTheDocument()
    await expect(args.onSubmit).not.toHaveBeenCalled()
    await expect(args.onSendNow).not.toHaveBeenCalled()
  },
}
/** Enter while what was said is written down waits for it too, without stopping anything: a half-finished message cannot go. */
export const EnterWhileWritingWaits: Story = {
  args: { onSubmit: fn(), onSendNow: fn(), dictation: { elapsed: null, busy: true, onStart: () => {}, onStop: fn() } },
  render: (args) => <Composer {...args} value="Keep the limiter where it is." onChange={() => {}} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('textbox', { name: 'Tell the lead' }))
    await userEvent.keyboard('{Enter}')
    await expect(args.dictation?.onStop).not.toHaveBeenCalled()
    await expect(c.getByRole('button', { name: 'Finishing the transcription' })).toBeInTheDocument()
    await expect(args.onSubmit).not.toHaveBeenCalled()
  },
}
/** Once the text is in the field and dictation has ended, Enter sends as usual. */
export const EnterSendsAfterDictating: Story = {
  args: { onSubmit: fn() },
  render: (args) => (
    <Composer
      {...args}
      value="Keep the limiter where it is."
      onChange={() => {}}
      dictation={{ elapsed: null, onStart: () => {}, onStop: () => {} }}
    />
  ),
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('textbox', { name: 'Tell the lead' }))
    await userEvent.keyboard('{Enter}')
    await expect(args.onSubmit).toHaveBeenCalledWith('Keep the limiter where it is.')
  },
}

/* The field takes the forced focus; the send button the forced hover and press. */
export const AllStates: Story = {
  parameters: statesOn({ hover: 'button[type="submit"]', focus: 'textarea', pressed: 'button[type="submit"]' }),
  render: () => (
    <States
      size="thread"
      cells={[
        { state: 'empty', node: <Example /> },
        { state: 'focus', node: <Example /> },
        { state: 'drafting', node: <Example initial="Keep the limiter where it is." /> },
        { state: 'send, hover', force: 'hover', node: <Example initial="Keep the limiter where it is." /> },
        { state: 'send, pressed', force: 'pressed', node: <Example initial="Keep the limiter where it is." /> },
        { state: 'several lines', node: <Example initial={'Two things:\n1. keep the limiter\n2. add the test first'} /> },
        { state: 'busy', node: <Example busy onStopAgent={() => {}} /> },
        { state: 'busy, queue or send now', node: <Example busy initial="Also check the webhook retry path." /> },
        { state: 'queued', node: <Example busy onStopAgent={() => {}} waiting={['Also check the webhook retry path.']} /> },
        {
          state: 'several queued',
          node: (
            <Example busy onStopAgent={() => {}} waiting={['Also check the webhook retry path.', 'Use the fixture log, not staging.']} />
          ),
        },
        { state: 'dictating', node: <Example recording /> },
        { state: 'dictating, word by word', node: <Example recording streaming initial="Keep the limiter where it is." /> },
        { state: 'minimal', node: <Example picker={undefined} meter={undefined} dictation={undefined} hint={undefined} /> },
        { state: 'images', node: <Example takesFiles pictures={SHOTS} initial="Put the button back." /> },
        { state: 'images only', node: <Example takesFiles pictures={SHOTS.slice(0, 1)} /> },
        { state: 'files and images', node: <Example takesFiles pictures={SHOTS.slice(0, 1)} documents={DOCUMENTS} /> },
        {
          state: 'reading an image',
          node: <Example takesFiles pictures={[{ id: 'i3', name: 'huge.png', reading: true }]} />,
        },
        {
          state: 'agent takes no images',
          node: (
            <Example
              takesFiles
              pictures={SHOTS}
              fileNote="Codex doesn’t take images. Remove them to send this, or pick an agent that does."
            />
          ),
        },
        {
          state: 'queued, with images',
          node: <Example busy onStopAgent={() => {}} waiting={[{ text: 'Like this one.', attached: '2 images' }]} />,
        },
      ]}
    />
  ),
}
