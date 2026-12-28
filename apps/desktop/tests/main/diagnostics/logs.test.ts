// @vitest-environment node
import { describe, expect, it } from 'vitest'

import { HIDDEN, masker, scrubSecrets } from '../../../src/logs/mask'

describe('masking', () => {
  const mask = masker({
    home: '/Users/dana',
    user: 'dana',
    device: 'Danas-MacBook.local',
    names: { project: ['Kestrel', 'refunds'], repository: ['kestrel-api', 'infra', 'api', 'ui'] },
  })

  it('keeps a path’s last part and hides the folders under the home folder on the way', () => {
    expect(mask('could not open /Users/dana/Library/Application/althar.db: busy')).toBe('could not open ~/…/althar.db: busy')
    expect(mask('at run (file:///Users/dana/Code/x/dist/main.js:12:5)')).toBe('at run (file://~/…/main.js:12:5)')
    expect(mask('cwd "/Users/dana"')).toBe('cwd "~"')
    expect(mask('C:\\Users\\dana\\x')).toBe('C:\\Users\\[user]\\x')
    // Another person's home that starts the same isn't this one.
    expect(mask('/Users/danaB/file')).toBe('/Users/danaB/file')
  })

  it('hides project and repository names wherever they stand alone, each by the same stand-in', () => {
    expect(mask('git push failed in /Users/dana/Althar/kestrel/fix-login/kestrel-api')).toBe('git push failed in ~/…/[repository-1]')
    expect(mask('Kestrel: kestrel-api and infra; KESTREL again')).toBe('[project-1]: [repository-1] and [repository-2]; [project-1] again')
    // Inside another word it stays: it isn't the name there.
    expect(mask('infrastructure')).toBe('infrastructure')
    // Too common to say whose it is: kept, so the log reads.
    expect(mask('the api and the ui')).toBe('the api and the ui')
  })

  it('hides who they are on this computer, its name, and email addresses', () => {
    expect(mask('dana on Danas-MacBook.local, also Danas-MacBook, wrote to dana@example.com')).toBe(
      `${HIDDEN.user} on ${HIDDEN.device}, also ${HIDDEN.device}, wrote to ${HIDDEN.email}`,
    )
  })

  it('hides keys and tokens by their shapes and by where they sit, keeping what says what they were', () => {
    const cases: ReadonlyArray<readonly [string, string]> = [
      ['key sk-ant-api03-abcdefghijklmnop', 'key [secret]'],
      ['OPENAI sk-proj-abcdefghijklmnopqrstuvwx', 'OPENAI [secret]'],
      ['ghp_abcdefghijklmnopqrstuvwxyz0123 and github_pat_11ABCDEFG0123456789_abcdef', '[secret] and [secret]'],
      ['glpat-abcdefghijklmnopqrst', '[secret]'],
      ['lin_api_abcdefghijklmnopqrstuvwxyz', '[secret]'],
      ['AKIAABCDEFGHIJKLMNOP', '[secret]'],
      ['Authorization: Bearer abc.def-ghi_jkl.mnopqrstu', 'Authorization: [secret] [secret]'],
      ['https://user:hunter22@github.com/o/r.git', 'https://[secret]@github.com/o/r.git'],
      ['https://me@corp.test:p@ss@w0rd@github.com/o/r@v.git', 'https://[secret]@github.com/o/r@v.git'],
      ['GET /cb?code=abc123&state=x', 'GET /cb?code=[secret]&state=x'],
      ['GITHUB_TOKEN=abcdef123456 next', 'GITHUB_TOKEN=[secret] next'],
      ['{"apiKey": "abcdef123456"}', '{"apiKey": "[secret]"}'],
      ['eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U', '[secret]'],
      ['-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----', '[secret]'],
    ]
    for (const [text, hidden] of cases) expect(scrubSecrets(text).text).toBe(hidden)
    // Counts are numbers, not secrets.
    expect(scrubSecrets('input_tokens=123456 output_tokens=42').text).toBe('input_tokens=123456 output_tokens=42')
    expect(scrubSecrets('ghp_abcdefghijklmnopqrstuvwxyz0123 lin_api_abcdefghijklmnopqrstuvwxyz').found).toBe(2)
  })
})
