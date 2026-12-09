// Lucide vector icons via `nsh-icon` + `nsh-icon-lucide`, tinted with a theme token or custom color.

import { type ColorValue, type StyleProp, type ViewStyle } from "nsh";
import { Icon as NshIcon } from "nsh-icon";
import { ICON_SIZE, iconStrokeWidth, type IconSize } from "./tokens";
import {
  Activity,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  AtSign,
  Bold,
  Bookmark,
  BookOpen,
  Bot,
  Check,
  CheckCheck,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Circle,
  CircleAlert,
  CircleCheck,
  CircleDashed,
  CircleUser,
  Code,
  CodeXml,
  Combine,
  Compass,
  Copy,
  Crown,
  Database,
  Download,
  Ellipsis,
  ExternalLink,
  FileCode,
  FileDown,
  FilePenLine,
  FileText,
  FilterX,
  Flag,
  Folder,
  FolderOpen,
  FolderPlus,
  Globe,
  GripVertical,
  Hash,
  Heading,
  History,
  Image,
  Info,
  Italic,
  Keyboard,
  LibraryBig,
  Link,
  List,
  ListOrdered,
  ListPlus,
  Lock,
  LockOpen,
  Mail,
  MailOpen,
  Maximize2,
  Minus,
  NotebookPen,
  Package,
  Palette,
  PanelLeft,
  PanelRight,
  Paperclip,
  Pause,
  Pencil,
  PencilRuler,
  Pin,
  PinOff,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Rss,
  Scale,
  Search,
  SearchX,
  Settings,
  ShieldCheck,
  Sigma,
  SlidersHorizontal,
  Sparkles,
  Square,
  SquareCode,
  Stamp,
  Star,
  Table,
  Terminal,
  Trash2,
  TriangleAlert,
  Trophy,
  Upload,
  User,
  Wrench,
  X,
} from "nsh-icon-lucide";

const ICONS = {
  activity: Activity,
  arrowDown: ArrowDown,
  arrowLeft: ArrowLeft,
  arrowRight: ArrowRight,
  arrowUp: ArrowUp,
  atSign: AtSign,
  bold: Bold,
  bookmark: Bookmark,
  bookOpen: BookOpen,
  bot: Bot,
  check: Check,
  checkCheck: CheckCheck,
  chevronDown: ChevronDown,
  chevronLeft: ChevronLeft,
  chevronRight: ChevronRight,
  chevronUp: ChevronUp,
  circle: Circle,
  circleAlert: CircleAlert,
  circleCheck: CircleCheck,
  circleDashed: CircleDashed,
  circleUser: CircleUser,
  code: Code,
  codeXml: CodeXml,
  combine: Combine,
  compass: Compass,
  copy: Copy,
  crown: Crown,
  database: Database,
  download: Download,
  ellipsis: Ellipsis,
  externalLink: ExternalLink,
  fileCode: FileCode,
  fileCode2: FileCode,
  fileDown: FileDown,
  filePenLine: FilePenLine,
  fileText: FileText,
  filterX: FilterX,
  flag: Flag,
  folder: Folder,
  folderOpen: FolderOpen,
  folderPlus: FolderPlus,
  globe: Globe,
  gripVertical: GripVertical,
  hash: Hash,
  heading: Heading,
  history: History,
  image: Image,
  info: Info,
  italic: Italic,
  keyboard: Keyboard,
  libraryBig: LibraryBig,
  link: Link,
  list: List,
  listOrdered: ListOrdered,
  listPlus: ListPlus,
  lock: Lock,
  lockOpen: LockOpen,
  mail: Mail,
  mailOpen: MailOpen,
  maximize2: Maximize2,
  minus: Minus,
  notebookPen: NotebookPen,
  package: Package,
  palette: Palette,
  panelLeft: PanelLeft,
  panelRight: PanelRight,
  paperclip: Paperclip,
  pause: Pause,
  pencil: Pencil,
  pencilRuler: PencilRuler,
  pin: Pin,
  pinOff: PinOff,
  play: Play,
  plus: Plus,
  refreshCw: RefreshCw,
  rotateCcw: RotateCcw,
  rss: Rss,
  scale: Scale,
  search: Search,
  searchX: SearchX,
  settings: Settings,
  shieldCheck: ShieldCheck,
  sigma: Sigma,
  slidersHorizontal: SlidersHorizontal,
  sparkles: Sparkles,
  square: Square,
  squareCode: SquareCode,
  stamp: Stamp,
  star: Star,
  table: Table,
  terminal: Terminal,
  trash: Trash2,
  triangleAlert: TriangleAlert,
  trophy: Trophy,
  upload: Upload,
  user: User,
  wrench: Wrench,
  x: X,
} as const;

export type IconName = keyof typeof ICONS;

/** The theme tokens an icon takes its color from. */
export type IconTone =
  | "foreground"
  | "secondary-foreground"
  | "muted-foreground"
  | "primary"
  | "primary-foreground"
  | "destructive"
  | "chart-2"
  | "chart-4";

const TONE_CLASS: Record<IconTone, string> = {
  foreground: "text-foreground",
  "secondary-foreground": "text-secondary-foreground",
  "muted-foreground": "text-muted-foreground",
  primary: "text-primary",
  "primary-foreground": "text-primary-foreground",
  destructive: "text-destructive",
  "chart-2": "text-chart-2",
  "chart-4": "text-chart-4",
};

export type { IconSize };

/** A vector line icon (`sm` 14 / `md` 16 / `lg` 20, constant 1.5px visual stroke). */
export function Icon(props: {
  name: IconName;
  size?: IconSize;
  tone?: IconTone;
  /** Explicit color override when an icon uses a custom palette instead of a theme tone. */
  color?: ColorValue;
  label?: string;
  style?: StyleProp<ViewStyle>;
}) {
  const size = props.size ?? "md";
  return (
    <NshIcon
      icon={ICONS[props.name]}
      size={ICON_SIZE[size]}
      strokeWidth={iconStrokeWidth(size)}
      label={props.label}
      class={props.color !== undefined ? undefined : TONE_CLASS[props.tone ?? "secondary-foreground"]}
      style={props.color !== undefined ? [{ color: props.color } as ViewStyle, props.style] : props.style}
    />
  );
}
