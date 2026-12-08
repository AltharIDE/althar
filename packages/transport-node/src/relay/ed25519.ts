/*
 * Whether an Ed25519 public key is worth trusting, which Node doesn't say
 * (the same test as Althar Cloud's). A key that encodes no point on the
 * curve, or one of its eight points of small order, proves nothing: under a
 * small-order key, a signature anyone can make satisfies the verification
 * equation for any message, and whether it is refused is up to the verifier.
 */

// The curve, edwards25519 (RFC 8032 §5.1): -x² + y² = 1 + d·x²·y², over the integers modulo p.
const p = 2n ** 255n - 19n
const mod = (a: bigint) => ((a % p) + p) % p
const pow = (base: bigint, exponent: bigint) => {
  let result = 1n
  for (let b = mod(base), e = exponent; e > 0n; b = mod(b * b), e >>= 1n) if (e & 1n) result = mod(result * b)
  return result
}
const inverse = (a: bigint) => pow(a, p - 2n)
const d = mod(-121665n * inverse(121666n))
const rootOfMinusOne = pow(2n, (p - 1n) / 4n)

interface Point {
  readonly x: bigint
  readonly y: bigint
}

/** The point 32 bytes encode, or nothing if they encode none (RFC 8032 §5.1.3). */
const decode = (bytes: Buffer): Point | undefined => {
  const sign = bytes.readUInt8(31) >> 7
  const y = BigInt(`0x${Buffer.from(bytes).reverse().toString('hex')}`) & ((1n << 255n) - 1n)
  if (y >= p) return undefined
  const u = mod(y * y - 1n)
  const v = mod(d * y * y + 1n)
  let x = mod(u * pow(v, 3n) * pow(u * pow(v, 7n), (p - 5n) / 8n))
  if (mod(v * x * x) === mod(-u)) x = mod(x * rootOfMinusOne)
  else if (mod(v * x * x) !== u) return undefined
  if (x === 0n && sign === 1) return undefined
  return { x: Number(x & 1n) === sign ? x : mod(-x), y }
}

/** A point added to itself. The curve's addition is complete, so no point needs a case of its own. */
const double = ({ x, y }: Point): Point => {
  const t = mod(d * x * x * y * y)
  return { x: mod(2n * x * y * inverse(1n + t)), y: mod((y * y + x * x) * inverse(1n - t)) }
}

/** A public key, as unpadded base64url of its 32 bytes, written the one way they can be, on the curve and not of small order. */
export const isStrongKey = (text: string): boolean => {
  if (!/^[A-Za-z0-9_-]{43}$/.test(text)) return false
  const bytes = Buffer.from(text, 'base64url')
  if (bytes.toString('base64url') !== text) return false
  const point = decode(bytes)
  if (point === undefined) return false
  const eightfold = double(double(double(point)))
  return !(eightfold.x === 0n && eightfold.y === 1n)
}
