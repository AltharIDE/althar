import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { AdapterOptions } from '../../src/credentials/credential'
import type { Hosting, Product } from '../../src/model/model'
import { addressOf, products, type TokenMade } from '../../src/products/products'
import { changeTable, findTable } from '../../src/trackers/trackers'
import { heldCall } from '../held'

/*
 * What each product is, as data, kept for the Rust to say the same of (`held`): what it is before it is connected, what
 * its host does its own way, and what its adapters can do on the hosted service and on a company's own server.
 */

const every = Object.keys(products) as ReadonlyArray<Product>

/** What a product says of itself without being given anything. */
const factsOf = heldCall('factsOf', (product: Product) => {
  const { service, name, host, tracker, hosted, selfHosted, workspaces, paced, browser, token } = products[product]
  return {
    service,
    name,
    host,
    tracker,
    hosted,
    selfHosted,
    workspaces: workspaces ?? false,
    paced: paced ?? null,
    browser: browser === null ? null : { ...browser, codeUrl: undefined, ...(browser.kind === 'device' ? { tokenUrl: undefined } : {}) },
    token: { kind: token.kind, needs: token.needs, prefixes: token.prefixes, helpForKey: token.helpForKey ?? null },
    keyChecks: token.keyChecks ?? [],
  }
})

/** What a product makes of an instance's address, and of what a token there is made for. */
const pagesOf = heldCall('pagesOf', (product: Product, webUrl: string, made: TokenMade) => {
  const info = products[product]
  const { browser, token } = info
  return {
    address: addressOf(info, webUrl),
    api: info.apiFor(webUrl),
    page: token.page(webUrl, made),
    settings: token.settings(webUrl),
    device: browser?.kind === 'device' ? [browser.codeUrl(webUrl), browser.tokenUrl(webUrl)] : null,
  }
})

/** What a host does its own way: all of it but its functions, which are held where they are tested. */
const hostingOf = heldCall('hostingOf', (product: Product) => {
  const { says, calls, changeRef: _changeRef, page: _page, mentions: _mentions, ...plain } = products[product].hosting as Hosting
  return { ...plain, says: { queueButton: says.queueButton, notRerun: says.notRerun }, searches: calls.search !== undefined }
})

/** What a product's adapters can do, connected at an address. */
const capabilitiesOf = heldCall('capabilitiesOf', (product: Product, webUrl: string) => {
  const info = products[product]
  const options: AdapterOptions = {
    fetch: () => Promise.reject(new Error('nothing is asked')),
    apiUrl: info.apiFor(webUrl),
    webUrl,
    credential: Effect.succeed({ kind: 'bearer', token: 'made-up-for-a-test' }),
    merge: () => Effect.die('nothing is merged'),
  }
  const { host, tracker } = info.make?.(options) ?? {}
  return { host: host?.capabilities ?? null, tracker: tracker?.capabilities ?? null }
})

const findTableHeld = heldCall('findTable', findTable)
const changeTableHeld = heldCall('changeTable', changeTable)

describe('what each product is, said as data', () => {
  for (const product of every) {
    it(`${product}, before it is connected`, () => {
      assert.strictEqual(factsOf(product).name, products[product].name)
      const own = products[product].hosted?.webUrl ?? 'https://meridian.atlassian.net'
      for (const webUrl of [own, `${own}/`, 'https://code.meridian.test/under//', 'https://code.meridian.test:8443', 'not an address/']) {
        const pages = pagesOf(product, webUrl, { name: `Althar on ${'a long name of a computer '.repeat(3)}`, owner: 'meridian & co' })
        assert.isFalse(pages.address.endsWith('/'))
      }
      pagesOf(product, own, { name: 'Althar' })
    })

    it(`${product}, and what its adapters can do`, () => {
      const { host, tracker } = products[product]
      const can = capabilitiesOf(product, products[product].hosted?.webUrl ?? 'https://code.meridian.test')
      assert.strictEqual(can.host !== null, host)
      assert.strictEqual(can.tracker !== null, tracker)
      capabilitiesOf(product, 'https://code.meridian.test')
    })

    if (products[product].hosting !== null)
      it(`${product}, and what its host does its own way`, () => {
        assert.isAbove(hostingOf(product).allowance.hourly, 0)
      })
  }

  it('the trackers’ tables, as agents read them', () => {
    assert.include(findTableHeld(), '| ClickUp |')
    assert.include(changeTableHeld(), '| ClickUp |')
  })
})
