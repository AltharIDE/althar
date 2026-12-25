/*
 * What people really write, in place of the seeded homes' plain words (`--words`): names, titles, messages, a branch and
 * files that are hard to draw. Each set holds other kinds, so that every screen is seen with each:
 *
 *   long   200 letters with no space to break at
 *   asian  Chinese, Japanese, Korean and Thai, which break between letters, or between words no space parts
 *   right  Arabic and Hebrew, with English and figures inside
 *   marks  emoji with joiners and flags, combining marks, a tab and a line break in a title, quotes, a leading dash
 *
 * The homes are seeded in plain words, which the fake agents and the specs' steps know, and what was said is then put in
 * its place in the store (`seed.ts`): what each app reads, however a field would have taken it as it was typed.
 */

/** The plain words that are replaced, and by what they are called here. */
export const PLAIN = {
  project: 'kestrel',
  reviewed: 'Add a retry to the checkout call',
  drawn: 'Sell gift cards',
  changed: 'Rate-limit refunds per partner',
  automated: 'Release notes',
  automation: 'Write release notes from what merged since the last ones.',
  artifact: 'Store screens',
  version: 'The screenshots, and the mark',
  asked: 'Cache the exchange rates',
  broken: 'Keep a session alive through a deploy',
  unused: 'halyard',
  working: 'Move the sessions to Redis',
  failing: 'Round totals the way the bank does',
  question: 'Which database should the cache use?',
  answer: 'The rates change hourly, so a cache would save most of the calls to the provider.',
  built: 'Checkout retries once when the payment call fails, in `src/checkout.ts`',
  description: 'Checkout gave up on the first failed payment call, so a dropped connection lost the order.',
  finding: 'The heading is wrong.',
  settled: 'Fixed the heading.',
  did: 'Did the task.',
} as const
export type Phrase = keyof typeof PLAIN

export interface Hard {
  readonly says: Readonly<Record<Phrase, string>>
  /** The end of a branch's name, after `althar/`. */
  readonly branch: string
  /** A file's name, without its folder. */
  readonly file: string
  /** What finds the task `changed` in the finder. */
  readonly finds: string
}

/** `start`, and on without a space to 200 letters. */
const unbroken = (start: string) => `${start}${'RefundsForPartnersWhoNeverPickUpThePhone'.repeat(5)}`.slice(0, 200)

/** A file's name as this computer can have it: Windows takes no `"` in one, a branch's among them, and has a curly one. */
const allowed = (name: string) => (process.platform === 'win32' ? name.replaceAll('"', '”') : name)

export const HARD: Readonly<Record<string, Hard>> = {
  long: {
    says: {
      project: unbroken('Kestrel'),
      reviewed: unbroken('Retry'),
      drawn: unbroken('GiftCards'),
      changed: unbroken('Limit'),
      // As long as its field takes one: the runtime reads none longer.
      automated: unbroken('Notes').slice(0, 60),
      automation: `${unbroken('Write')} ${unbroken('Then')}`,
      artifact: unbroken('Screens'),
      version: unbroken('Mark'),
      asked: unbroken('Cache'),
      broken: unbroken('Session'),
      unused: unbroken('Halyard'),
      working: unbroken('Sessions'),
      failing: unbroken('Round'),
      question: unbroken('Which'),
      answer: `https://partners.example/${unbroken('rates')}?of=${unbroken('all')}`,
      built: `\`src/${unbroken('checkout')}.ts\` ${unbroken('Retries')}`,
      description: unbroken('Dropped'),
      finding: unbroken('Heading'),
      settled: unbroken('Fixed'),
      did: unbroken('Did'),
    },
    branch: unbroken('limit-refunds'),
    file: `${unbroken('limits')}.ts`,
    finds: 'LimitRefunds',
  },
  asian: {
    says: {
      project: '红隼商店的合作伙伴接口与退款服务',
      reviewed: '支付接口第一次调用失败后自动重试一次，并在第二次失败时向顾客说明原因',
      drawn: 'ギフトカードを販売できるようにして、購入者にメールで残高を知らせる',
      changed: '파트너마다 환불 요청을 1분에 열 번으로 제한하고 넘으면 기다리게 하기',
      automated: 'บันทึกการเปลี่ยนแปลงของทุกสัปดาห์',
      automation: 'เขียนบันทึกการเปลี่ยนแปลงจากงานที่รวมเข้าไปตั้งแต่ครั้งล่าสุดแล้วส่งให้ทีมอ่านก่อนวันจันทร์',
      artifact: 'ストアの画面と新しいロゴ',
      version: '截图和标志，按新的颜色重新画过',
      asked: 'เก็บอัตราแลกเปลี่ยนไว้ในแคชเพื่อลดจำนวนครั้งที่เรียกผู้ให้บริการ',
      broken: 'デプロイ中もセッションを維持し、利用者がもう一度ログインしなくて済むようにする',
      unused: '한밤중의도서관프로젝트',
      working: '把所有会话迁移到 Redis，迁移期间不能让任何人重新登录',
      failing: '合計の丸め方を銀行と同じにして、一円の誤差もなくす',
      question: '缓存应该使用哪一个数据库？现有的生产环境已经在运行其中一个。',
      answer:
        '汇率每小时变化一次，所以缓存可以省下大部分对服务商的调用。환율은 매시간 바뀌므로 캐시가 호출을 대부분 줄여 줍니다。為替レートは一時間ごとに変わります。',
      built: '付款调用失败时，结账会重试一次（见 `src/checkout.ts`），不会重复扣款',
      description: '第一次付款调用失败时结账就放弃了，所以连接一断，订单就丢了。現在は一度だけ再試行します。',
      finding: '見出しが間違っています。正しい名前に直してください。',
      settled: '제목을 고쳤습니다.',
      did: '任务完成了。',
    },
    branch: '限制每个合作伙伴的退款次数',
    file: '退款限制と返金の制限.ts',
    finds: '파트너마다',
  },
  right: {
    says: {
      project: 'متجر العاسوق',
      reviewed: 'إعادة محاولة الدفع عبر checkout مرة واحدة عند الفشل وشرح السبب للعميل قبل إلغاء الطلب',
      drawn: 'מכירת כרטיסי מתנה באתר, עם הודעת email לקונה על היתרה',
      changed: 'تحديد طلبات الاسترداد إلى 10 في الدقيقة لكل شريك من شركاء Kestrel API',
      automated: 'הערות גרסה 2.4 לצוות',
      automation: 'اكتب ملاحظات الإصدار مما تم دمجه منذ آخر مرة، ثم أرسلها إلى فريق Kestrel قبل الساعة 9:00.',
      artifact: 'شاشات المتجر v2',
      version: 'לקטות המסך, והסימן החדש',
      asked: 'שמירת שערי המטבע ב-cache כדי לחסוך קריאות לספק (כ-80%)',
      broken: 'الحفاظ على الجلسة أثناء النشر deploy حتى لا يسجل المستخدم الدخول مرة أخرى',
      unused: 'מיתר',
      working: 'העברת כל ה-sessions ל-Redis בלי לנתק אף אחד',
      failing: 'تقريب المجاميع كما يفعل البنك حتى لا يضيع 0.01 يورو',
      question: 'באיזה מסד נתונים צריך ה-cache להשתמש, Postgres או Redis?',
      answer: 'تتغير الأسعار كل ساعة، لذا سيوفر cache معظم المكالمات إلى المزود (حوالي 80%).',
      built: 'تعيد صفحة الدفع المحاولة مرة واحدة عند الفشل، في `src/checkout.ts`',
      description: 'הקופה ויתרה אחרי הכישלון הראשון של קריאת התשלום, ולכן חיבור שנותק איבד את ההזמנה.',
      finding: 'العنوان في README خاطئ.',
      settled: 'הכותרת תוקנה.',
      did: 'تمت المهمة.',
    },
    branch: 'تحديد-الاسترداد',
    file: 'حدود-الاسترداد-v2.ts',
    finds: 'الاسترداد',
  },
  marks: {
    says: {
      project: '👩🏽‍💻 Kestrel 🇭🇺🇯🇵',
      reviewed: 'Retry 👨‍👩‍👧‍👦 checkout 🏳️‍🌈 once,\nthen say why\tto the 1️⃣ customer',
      drawn: '"Sell" ‘gift’ «cards» \'& <b>say</b> 100% \\n',
      changed: '-Z̷̢͔a̸l̵g̶o̴ limits: ế ḗ é n̂̃ ह क्षि ทั่ว',
      automated: '🇭🇺🇭🇺🇭🇺 Notes\tof the week',
      automation: 'Write 👩🏽‍🚀 notes,\n\nthen:\n\t- say "why"\n\t- keep   the   spaces',
      artifact: 'Screens 🧑🏿‍🤝‍🧑🏻 "v2"',
      version: 'The mark ✍🏾\nand the screenshots',
      asked: '--cache "rates" \'daily\' 💱💱🏽 e\u0301 ñ',
      broken: 'Keep\ta session\nalive 🫱🏻‍🫲🏿 through a deploy',
      unused: '-halyard "quoted" 🪢',
      working: 'Move\tsessions 🧳\nto "Redis"',
      failing: 'Round 1️⃣.5️⃣ totals\nas the 🏦 does',
      question: 'Which 🗄️ "database"\nshould the cache use?',
      answer: 'The rates 📈 change hourly: 👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦 Z̷̢͔a̸l̵g̶o̴, 1️⃣2️⃣3️⃣ and 🏴󠁧󠁢󠁥󠁮󠁧󠁿.',
      built: 'Checkout 🛒 retries\nonce, in `src/checkout.ts`',
      description: 'A dropped 📵 connection "lost" the order\u00a0— é, ñ, ü as two letters each.',
      finding: 'The “heading” 🙈 is wrong.',
      settled: 'Fixed ✅ the heading.',
      did: 'Did 👍🏿 the task.',
    },
    branch: allowed('👨‍👩‍👧‍👦-límits-"quoted"'),
    file: allowed('-"it\'s" 👨‍👩‍👧 límits.ts'),
    finds: 'limits',
  },
}

/** The set the homes are in, or none: the plain words. */
export let WORDS: Hard | undefined

/** Has the homes say `set`: asked before anything reads what they say (windows.ts). */
export const use = (set: string) => {
  WORDS = HARD[set]
}

/** What the homes say for a plain phrase. */
export const says = (phrase: Phrase): string => WORDS?.says[phrase] ?? PLAIN[phrase]

/** Finds a name that starts with `words`, is them or has them in it, however its spaces, tabs and line breaks are read. */
export const named = (words: string, how: 'starts' | 'is' | 'has' = 'starts') => {
  const escaped = words
    .trim()
    .split(/\s+/)
    .map((word) => word.replaceAll(/[.*+?^${}()|[\]\\/-]/g, '\\$&'))
  return new RegExp(`${how === 'has' ? '' : '^\\s*'}${escaped.join('\\s+')}${how === 'is' ? '\\s*$' : ''}`)
}
