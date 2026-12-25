import {
  Activity,
  AppWindow,
  Archive,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Attachment,
  Bell,
  Book,
  ChatBubble,
  ChatLines,
  ChatPlusIn,
  Check,
  Clock,
  Cloud,
  ClockRotateRight,
  CoffeeCup,
  CursorPointer,
  Community,
  Compress,
  Computer,
  Cookie,
  Copy,
  Download,
  DragHandGesture,
  Edit,
  EditPencil,
  Expand,
  FilterList,
  Flask,
  Folder,
  Frame,
  InfoCircle,
  Key,
  GitBranch,
  GitCommit,
  GitCompare,
  GitMerge,
  GitPullRequest,
  Globe,
  HalfMoon,
  HomeSimple,
  KanbanBoard,
  Laptop,
  LightBulb,
  LinkSlash,
  List,
  Lock,
  LogOut,
  LongArrowDownLeft,
  Mail,
  MediaImage,
  Microphone,
  NavArrowDown,
  NavArrowLeft,
  NavArrowRight,
  NavArrowUp,
  OneFingerSelectHandGesture,
  OpenNewWindow,
  Page,
  Palette,
  PageMinus,
  PagePlus,
  PageRight,
  Pause,
  PauseSolid,
  Pin,
  PinSlash,
  Play,
  PlaySolid,
  Plus,
  Prohibition,
  Quote,
  Refresh,
  Search,
  Server,
  SmartphoneDevice,
  ServerConnection,
  Settings,
  ShieldCheck,
  SidebarExpand,
  Sort,
  SoundHigh,
  Sparks,
  Square,
  TaskList,
  Terminal,
  Tools,
  TriangleFlag,
  User,
  ViewGrid,
  WarningCircle,
  WifiOff,
  Xmark,
  ZoomIn,
  ZoomOut,
} from 'iconoir-react'
import { type ComponentType, createElement, type SVGProps } from 'react'

/*
 * One icon set, one optical weight: Iconoir (MIT), outlined, round caps. The
 * names here are what an icon means in Althar, not what it draws, so a
 * component asks for `pr` and this table decides the drawing. Icons are
 * decoration: whatever holds one names itself.
 */
/* Three dots, as the prototype draws them. Iconoir's are pinpricks at 14px,
   which read as two faint marks beside a title. */
const dot = (cx: number) => createElement('circle', { key: cx, cx, cy: 12, r: 1.5, fill: 'currentColor' })
function MoreDots(props: SVGProps<SVGSVGElement>) {
  return createElement(
    'svg',
    { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeLinecap: 'round', ...props },
    dot(5.5),
    dot(12),
    dot(18.5),
  )
}

/* Two columns of three dots: a handle to drag something by, drawn as the three dots are. */
const grip = (cx: number, cy: number) => createElement('circle', { key: `${cx}:${cy}`, cx, cy, r: 1.5, fill: 'currentColor' })
function Grip(props: SVGProps<SVGSVGElement>) {
  return createElement(
    'svg',
    { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeLinecap: 'round', ...props },
    [9, 15].flatMap((cx) => [5.5, 12, 18.5].map((cy) => grip(cx, cy))),
  )
}

export const ICONS = {
  work: TaskList,
  knowledge: Book,
  artifact: Archive,
  chevron: NavArrowRight,
  chevronL: NavArrowLeft,
  chevronD: NavArrowDown,
  chevronU: NavArrowUp,
  arrow: ArrowRight,
  close: Xmark,
  /** Back to an earlier point: a loop in the graph, a changed intent. */
  corner: LongArrowDownLeft,
  check: Check,
  answer: ChatBubble,
  stop: Prohibition,
  hold: Pause,
  plus: Plus,
  branch: GitBranch,
  pin: Pin,
  /** Takes a pin off: what was pinned goes back among the rest. */
  unpin: PinSlash,
  mic: Microphone,
  search: Search,
  zoomIn: ZoomIn,
  zoomOut: ZoomOut,
  /** Stop, as on a media control. */
  square: Square,
  pencil: EditPencil,
  more: MoreDots,
  /** A handle to drag something into another place by. */
  grip: Grip,
  gear: Settings,
  file: Page,
  folder: Folder,
  terminal: Terminal,
  edit: Edit,
  create: PagePlus,
  remove: PageMinus,
  move: PageRight,
  tool: Tools,
  globe: Globe,
  /** The computer is offline. */
  offline: WifiOff,
  /** An MCP server. */
  plug: ServerConnection,
  /** A workspace: one of the person's own computers that keeps Althar's work, reached over SSH. */
  home: Server,
  /** A phone a workspace opens on: pairing one, and those it has paired. */
  phone: SmartphoneDevice,
  /** This computer, as one of the workspaces. */
  computer: Laptop,
  /** The workspace, among the computers it runs work on: it keeps the projects. */
  house: HomeSimple,
  /** A worker: a computer the workspace runs tasks on. */
  worker: Computer,
  /** Althar Cloud, where a workspace may run tasks that would wait. */
  cloud: Cloud,
  /** A workspace's connection that dropped. */
  unlinked: LinkSlash,
  /** The person, as their Althar account knows them: their profile. */
  person: User,
  /** A way to sign in to Althar: a passkey. */
  key: Key,
  /** An email address, and a code sent to it. */
  mail: Mail,
  /** Signs out of Althar on this computer. */
  signOut: LogOut,
  agents: Community,
  copy: Copy,
  clip: Attachment,
  image: MediaImage,
  /** light or dark */
  theme: HalfMoon,
  think: LightBulb,
  list: List,
  quote: Quote,
  down: ArrowDown,
  lock: Lock,
  compress: Compress,
  /** Opens something bigger, as a diagram over the window. */
  expand: Expand,
  up: ArrowUp,
  /** When something happens on a schedule. */
  clock: Clock,
  /** An automation: work that starts by itself. */
  automation: ClockRotateRight,
  /** A goal: what a lead keeps working toward on its own. */
  goal: TriangleFlag,
  /** Keeps the Mac awake while work runs. */
  cup: CoffeeCup,
  /** How hard the computer works. */
  load: Activity,
  /** Notifications. */
  bell: Bell,
  /** A sound, as a notification plays it. */
  sound: SoundHigh,
  /** Plays something once, to hear it. */
  play: Play,
  pause: Pause,
  /** A moving picture's own pause and play, solid as a player's are (the outline pause reads as "00" small). */
  stillPicture: PauseSolid,
  playPicture: PlaySolid,
  /** Waits for something else to merge first. */
  after: GitMerge,
  external: OpenNewWindow,
  /** Fetches something to this computer: an agent Althar can download. */
  download: Download,
  pr: GitPullRequest,
  /** Two changes that touch the same lines, and resolving them: merge conflicts. */
  conflict: GitCompare,
  /** A tracker's issues, moving through its statuses as their tasks go. */
  issues: KanbanBoard,
  /** What narrows something to some of what it would take. */
  filter: FilterList,
  /** The order a list is in, and choosing another. */
  sort: Sort,
  /** Loads a page again. */
  reload: Refresh,
  /** Points at something on a page, to comment on it for the lead. */
  comment: ChatPlusIn,
  /** A chat: a conversation with Althar on no project. */
  chat: ChatLines,
  /** Puts something away where it is kept but no longer listed with the rest: a chat gone quiet. */
  archive: Archive,
  /** A page's own session, kept apart from Althar's and the person's browser's. */
  session: ShieldCheck,
  /** The size a page is laid out at. */
  viewport: Frame,
  /** A page in a tab of its own. */
  tab: AppWindow,
  /** A page back beside the conversation it came from. */
  beside: SidebarExpand,
  /** What sites keep: cookies and storage. */
  cookie: Cookie,
  /** One of the project's canvases: what its agents drew for the person to look at and iterate on (ADR-104). */
  canvas: Palette,
  /** A canvas of boards: designs laid side by side, every board of a page at once. */
  boards: ViewGrid,
  /** One board at a time, on a canvas of boards. */
  board: Frame,
  /** Pointing at a part of a board, to say something about it. */
  point: CursorPointer,
  /** Moving around a canvas by dragging it. */
  hand: DragHandGesture,
  /** Using a board as the page it is: its links and buttons take the press. */
  use: OneFingerSelectHandGesture,
  /** A commit, as git keeps what was saved to a repository. */
  commit: GitCommit,
  /** What something is, explained where it is pointed at. */
  info: InfoCircle,
  /** Still experimental: what works, but may change or have rough edges, as workspaces. */
  flask: Flask,
  /** Something failed: the mark before the words that say what, in the danger colour. */
  problem: WarningCircle,
  /** Althar's own news: its tab, with what's new in an update and what's coming next. */
  news: Sparks,
} satisfies Record<string, ComponentType<SVGProps<SVGSVGElement> & { strokeWidth?: number | string }>>

export type IconName = keyof typeof ICONS
export const ICON_NAMES = Object.keys(ICONS).filter((k): k is IconName => k in ICONS)
