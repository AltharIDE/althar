import { describe, expect, it } from 'vitest'

import { callbackIn, callbackOf } from '../../src/signIn/signInCallback'

const page = (redirect: string, more = '&state=s1') =>
  `https://accounts.google.com/o/oauth2/v2/auth?redirect_uri=${encodeURIComponent(redirect)}${more}`

describe('where a sign-in comes back to', () => {
  it('reads it from the page’s own address, on loopback only', () => {
    expect(callbackOf(page('http://127.0.0.1:54761/'))).toEqual({
      address: '127.0.0.1',
      port: 54761,
      origin: 'http://127.0.0.1:54761',
      path: '/',
      state: 's1',
    })
    expect(callbackOf(page('http://localhost:1455/auth/callback'))).toMatchObject({
      address: '127.0.0.1',
      port: 1455,
      path: '/auth/callback',
    })
    expect(callbackOf(page('http://[::1]:8000/'))).toMatchObject({ address: '::1', port: 8000 })
  })

  it('takes no other host, no port it doesn’t name, and no page without a state', () => {
    for (const link of [
      page('http://192.168.1.4:54761/'),
      page('http://127.0.0.1.example.com:54761/'),
      page('http://constructor:54761/'),
      page('http://__proto__:54761/'),
      page('https://127.0.0.1:54761/'),
      page('http://127.0.0.1/'),
      page('http://127.0.0.1:0/'),
      page('http://127.0.0.1:99999/'),
      page('http://user:word@127.0.0.1:54761/'),
      page('http://127.0.0.1:54761/', ''),
      page('http://127.0.0.1:54761/', '&state='),
      page('http://127.0.0.1:54761/', '&state=a&state=b'),
      page('http://127.0.0.1:54761/').replace('https:', 'http:'),
      'https://claude.com/cai/oauth/authorize?code=true&state=s1&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback',
      'https://accounts.google.com/o/oauth2/v2/auth?state=s1',
      'not an address',
    ])
      expect(callbackOf(link), link).toBeNull()
  })

  it('takes this sign-in’s own request, by its path or the whole address, and nothing else', () => {
    const expected = callbackOf(page('http://127.0.0.1:54761/back'))!
    const own = '/back?state=s1&code=4%2F0abc&scope=a+b'
    expect(callbackIn(expected, own)).toBe(own)
    expect(callbackIn(expected, ` http://127.0.0.1:54761${own}#x `)).toBe(own)
    expect(callbackIn(expected, `127.0.0.1:54761${own}`)).toBe(own)
    // Turned down in the browser: the agent hears that too.
    expect(callbackIn(expected, '/back?error=access_denied&state=s1')).toBe('/back?error=access_denied&state=s1')
    for (const asked of [
      '/favicon.ico',
      '/back',
      '/back?state=s2&code=x',
      '/back?state=s1&state=s2&code=x',
      '/?state=s1&code=x',
      '//example.com/back?state=s1',
      `http://127.0.0.1:54762${own}`,
      `http://localhost:54761${own}`,
      `https://127.0.0.1:54761${own}`,
      `http://user@127.0.0.1:54761${own}`,
      `${own}${'x'.repeat(4_096)}`,
      '4/0abc',
      '',
    ])
      expect(callbackIn(expected, asked), asked).toBeNull()
  })
})
