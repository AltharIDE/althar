import type { Maker } from './state'

/*
 * What each model said of its own work, as it said it (entries/*.txt), and a
 * few facts of each entry. Put in as the entries come in.
 */
interface Said {
  readonly v1: string
  readonly v1Said: string
  readonly v2: string
  readonly v2Said: string
  /** What the person asks of the winner after the pick: something of the other's. */
  readonly borrow: string
  readonly v3: string
  readonly v3Said: string
  readonly part: string
  readonly partSaid: string
  readonly doing: string
}
export const NOTES: Readonly<Record<Maker, Said>> = {
  opus: {
    v1: 'The present is the page',
    v1Said: 'The present is the page: each class is a badly disguised pot you wrap, tag and write a note for.',
    v2: 'Email it on a chosen day, or print it yourself',
    v2Said:
      'You can now have it emailed to Priya on any day you pick over the next year, or choose to print it: one page that folds in half with your note inside. It sits just under your note, and the line above Pay says which you chose.',
    borrow: 'The other one had a card on an envelope that Priya gets to keep, and I miss it. Bring that in, your way.',
    v3: 'Your note is now a keepsake card on an envelope',
    v3Said:
      'Your note is now a proper card for Priya to keep, with the unwrapped pot on it, lying on an envelope lined with the same paper as the present. You still write straight onto it, and it changes with the class you pick.',
    part: 'The date leads, pots show the places left',
    partSaid: 'Every fact weighed the same; now the date leads, and three clay pots on a shelf show the places left.',
    doing: 'The present is the page: each class is a badly disguised pot you wrap, tag and write a note for.',
  },
  sol: {
    v1: 'A studio print becomes the card',
    v1Said: 'A clay-red studio print becomes a personal gift card as you choose a class and write your note.',
    v2: 'Added email delivery dates and a printable gift card',
    v2Said:
      'Pick a date for Priya’s email or print the card to give her in person. The print button opens your print dialog, and email delivery is a preview.',
    borrow: 'The other one was wrapped up, with a bow and a tag, and I miss that: it looked like a present. Bring that in, your way.',
    v3: 'Wrapped the gift in stamped paper, ribbon and a tag',
    v3Said: 'I wrapped the gift in stamped paper, tied it with a clay-red bow, and put Priya’s name on the tag.',
    part: 'The date leads, clay dots show the places left',
    partSaid: 'The date leads for quick scanning, clay dots show remaining places, and the price sits beside the booking button.',
    doing: 'A clay-red studio print becomes a personal gift card as you choose a class and write your note.',
  },
}
export const FACTS: Readonly<Record<Maker, { readonly added: number; readonly took: string }>> = {
  opus: { added: 218, took: '5m 45s' },
  sol: { added: 397, took: '6m 1s' },
}
/** What the one not chosen found in the other's page, as its reviewer (C): by whose page it is. */
export const REVIEWED: Readonly<
  Record<Maker, { readonly summary: string; readonly findings: ReadonlyArray<{ readonly title: string; readonly claim: string }> }>
> = {
  opus: {
    summary:
      'The wrapped parcel and handwritten note make the class feel like a present, and the prefilled gift details and inactive payment button need fixing.',
    findings: [
      {
        title: 'Pay £48 leads nowhere',
        claim:
          'After the giver picks a class and fills in the gift details, pressing Pay £48 at the bottom leaves them on the same page without a payment screen or feedback.',
      },
      {
        title: 'Sample names and note are already entered',
        claim:
          'The gift tag and note open with Priya, Tom, and a birthday message already entered. Changing the recipient leaves the sample sender and message in place, so the giver has to catch and replace both.',
      },
    ],
  },
  sol: {
    summary: 'A warm, clear page whose live card really feels like a present, but it leaves out how the gift reaches the friend.',
    findings: [
      {
        title: 'Nothing says how or when the friend gets it',
        claim:
          'Between the note and Pay £48, nothing says whether the card is emailed, posted or printed, when it arrives, or how the friend picks a Saturday. The preview shows a paper envelope, yet no address or email is asked for, so the giver pays without knowing what happens next.',
      },
      {
        title: 'The form comes filled with someone else’s names and note',
        claim:
          'Under Make it personal, Priya, Tom and a birthday message are real text in the fields, not hints. The giver has to delete a stranger’s words before writing their own, and one missed field puts the wrong name or message on the friend’s card.',
      },
    ],
  },
}
