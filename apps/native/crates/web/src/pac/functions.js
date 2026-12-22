/** Runs a proxy script for an address: what it said, or a name to look up first, or why it failed. Run by `pac.rs`. */
function runs(given) {
  // What a proxy script may call, as Netscape's own description has it and browsers give it.
  // A name not looked up yet ends the run, whatever the script makes of it: it is run again once it is.
  let looks = null
  const looked = (host) => {
    if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) return host
    if (!Object.hasOwn(given.found, host)) {
      looks ??= String(host)
      throw new Error('looked up')
    }
    return given.found[host]
  }
  const number = (address) => address.split('.').reduce((sum, part) => (sum * 256 + Number(part)) >>> 0, 0)
  const dnsResolve = (host) => looked(host)
  const isResolvable = (host) => looked(host) !== null
  const isInNet = (host, pattern, mask) => {
    const address = looked(host)
    return address !== null && (number(address) & number(mask)) === (number(pattern) & number(mask))
  }
  const DAYS = ['SUN', 'MON', 'TUE', 'WED', 'THU', 'FRI', 'SAT']
  const MONTHS = ['JAN', 'FEB', 'MAR', 'APR', 'MAY', 'JUN', 'JUL', 'AUG', 'SEP', 'OCT', 'NOV', 'DEC']
  /** The words before a last 'GMT', and the time as they mean it. */
  const timed = (words) => {
    const gmt = words.at(-1) === 'GMT'
    const now = new Date()
    const at = (name) => now[`get${gmt ? 'UTC' : ''}${name}`]()
    return [gmt ? words.slice(0, -1) : words, at]
  }
  const within = (now, from, to) => (from <= to ? from <= now && now <= to : now >= from || now <= to)
  const functions = {
    isPlainHostName: (host) => !host.includes('.'),
    dnsDomainIs: (host, domain) => host.endsWith(domain),
    localHostOrDomainIs: (host, whole) => host === whole || whole.startsWith(`${host}.`),
    isResolvable,
    isResolvableEx: isResolvable,
    isInNet,
    dnsResolve,
    dnsResolveEx: (host) => dnsResolve(host) ?? '',
    myIpAddress: () => given.own,
    myIpAddressEx: () => given.own,
    dnsDomainLevels: (host) => host.split('.').length - 1,
    shExpMatch: (text, pattern) =>
      new RegExp(
        `^${pattern
          .replace(/[.+^${}()|[\]\\]/g, '\\$&')
          .replace(/\*/g, '.*')
          .replace(/\?/g, '.')}$`,
      ).test(text),
    weekdayRange: (...words) => {
      const [[from, to = from], at] = timed(words)
      return within(at('Day'), DAYS.indexOf(from), DAYS.indexOf(to))
    },
    dateRange: (...words) => {
      const [parts, at] = timed(words)
      // A year, a month and a day in one number, from what is said of each; what isn't said is as it is now.
      const kind = (part) => (typeof part === 'string' ? 'month' : part > 31 ? 'year' : 'day')
      const now = { year: at('FullYear'), month: at('Month'), day: at('Date') }
      const half = parts.length === 1 ? 1 : parts.length / 2
      const [from, to] = [parts.slice(0, half), parts.length === 1 ? parts : parts.slice(half)]
      const said = (some) => Object.fromEntries(some.map((part) => [kind(part), kind(part) === 'month' ? MONTHS.indexOf(part) : part]))
      const kinds = from.map(kind)
      const whole = (date) => ['year', 'month', 'day'].filter((one) => kinds.includes(one)).reduce((sum, one) => sum * 100 + date[one], 0)
      return within(whole(now), whole(said(from)), whole(said(to)))
    },
    timeRange: (...words) => {
      const [parts, at] = timed(words)
      const now = at('Hours') * 3600 + at('Minutes') * 60 + at('Seconds')
      if (parts.length === 1) return at('Hours') === parts[0]
      const half = parts.length / 2
      const second = (some) => (some[0] ?? 0) * 3600 + (some[1] ?? 0) * 60 + (some[2] ?? 0)
      return within(now, second(parts.slice(0, half)), second(parts.slice(half)))
    },
    alert: () => undefined,
  }
  try {
    const names = Object.keys(functions)
    const find = new Function(
      ...names,
      `${given.script}\n;return typeof FindProxyForURLEx === 'function' ? FindProxyForURLEx : FindProxyForURL`,
    )
    const said = find(...names.map((name) => functions[name]))(given.url, given.host)
    if (looks !== null) return { looks }
    return { said: said === null || said === undefined ? '' : String(said) }
  } catch (why) {
    return looks === null ? { failed: String(why) } : { looks }
  }
}
