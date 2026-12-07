import type { TableRef } from '../../thread/Shell/Shell'

/*
 * Tables an agent hands back as CSV, for the stories of a table's card and
 * its panel: a small one, whole on its card; a wide one, of more columns
 * than its card shows; and a long one, read a page at a time.
 */

/** Refunds by day: four rows of four columns, its numbers to the right. */
export const refundsByDay: TableRef = {
  head: ['day', 'refunds', 'amount', 'partner'],
  rows: [
    ['2026-11-02', '14', '$1,204.50', 'Acme Payments'],
    ['2026-11-03', '9', '$880.00', 'Northwind'],
    ['2026-11-04', '21', '$2,310.75', 'Acme Payments'],
    ['2026-11-05', '6', '$402.10', 'Globex, Ltd.'],
  ],
  total: 4,
}

const PARTNERS = ['Acme Payments', 'Northwind', 'Globex, Ltd.', 'Initech', 'Umbrella', 'Stark Retail']
const REGIONS = ['eu-west-1', 'us-east-1', 'ap-south-1']

/** Each partner's usage, a column for each of what it is billed for: more columns than a card shows. */
export const usageByPartner: TableRef = {
  head: [
    'partner',
    'region',
    'plan',
    'charges',
    'refunds',
    'disputes',
    'webhooks',
    'api_calls',
    'p95_ms',
    'errors',
    'retries',
    'billed',
    'since',
    'contact',
  ],
  rows: PARTNERS.map((partner, at) => [
    partner,
    REGIONS[at % REGIONS.length] ?? '',
    at % 2 === 0 ? 'Scale' : 'Growth',
    String(12_000 + at * 3_417),
    String(140 + at * 37),
    String(at * 3),
    String(48_000 + at * 1_250),
    String(1_200_000 + at * 98_311),
    String(180 + at * 22),
    String(at * 11),
    String(at * 29),
    `$${(4_210.5 + at * 812.25).toFixed(2)}`,
    `2025-0${(at % 9) + 1}-14`,
    `billing@${partner.toLowerCase().replaceAll(/[^a-z]+/g, '')}.example`,
  ]),
  total: PARTNERS.length,
}

/** Every refund in a month, one a row: a long table, of which only the first page is read. */
export const refundsInMonth = (read = 200, total = 12_480): TableRef => ({
  head: ['id', 'charge', 'amount', 'reason', 'created'],
  rows: Array.from({ length: read }, (_, at) => [
    `re_${String(100_000 + at)}`,
    `ch_${String(900_000 - at * 7)}`,
    `${((at * 37) % 500) + 0.99}`,
    at % 5 === 0 ? 'Duplicate charge, refunded in full after the partner asked' : at % 3 === 0 ? 'fraudulent' : 'requested_by_customer',
    `2026-11-${String((at % 28) + 1).padStart(2, '0')}T${String(at % 24).padStart(2, '0')}:14:00Z`,
  ]),
  total,
})
