import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@ui-sdk/react/popover";
import { SearchIcon } from "lucide-react";
import * as React from "react";
import { cn } from "../lib/utils";

interface EmojiEntry {
  emoji: string;
  name: string;
  keywords: string;
  category: "Frequently used" | "Reactions" | "Dev & Ship" | "Smileys";
}

const EMOJIS: EmojiEntry[] = [
  { emoji: "👍", name: "thumbs up", keywords: "+1 yes approve ok", category: "Frequently used" },
  { emoji: "👀", name: "eyes", keywords: "looking review watching", category: "Frequently used" },
  { emoji: "🚀", name: "rocket", keywords: "ship launch deploy fast", category: "Frequently used" },
  { emoji: "🔥", name: "fire", keywords: "lit hot flame", category: "Frequently used" },
  { emoji: "✅", name: "check mark", keywords: "done pass green complete", category: "Frequently used" },
  { emoji: "⚡", name: "zap", keywords: "fast speed lightning perf", category: "Frequently used" },
  { emoji: "🎉", name: "tada", keywords: "party celebrate congrats", category: "Frequently used" },
  { emoji: "❤️", name: "red heart", keywords: "love thanks appreciate", category: "Frequently used" },

  { emoji: "🙌", name: "raised hands", keywords: "hooray awesome praise", category: "Reactions" },
  { emoji: "👏", name: "clap", keywords: "applause bravo", category: "Reactions" },
  { emoji: "💯", name: "100", keywords: "perfect score agree", category: "Reactions" },
  { emoji: "🙏", name: "pray", keywords: "please thanks grateful", category: "Reactions" },
  { emoji: "👎", name: "thumbs down", keywords: "-1 no reject", category: "Reactions" },
  { emoji: "🤔", name: "thinking", keywords: "hmm consider question", category: "Reactions" },
  { emoji: "🫡", name: "salute", keywords: "aye sir yes on it", category: "Reactions" },
  { emoji: "🤝", name: "handshake", keywords: "deal agree", category: "Reactions" },

  { emoji: "🐛", name: "bug", keywords: "issue defect fix", category: "Dev & Ship" },
  { emoji: "🛠️", name: "tools", keywords: "build fix wrench", category: "Dev & Ship" },
  { emoji: "🧪", name: "test tube", keywords: "qa experiment test", category: "Dev & Ship" },
  { emoji: "🔒", name: "lock", keywords: "security auth private", category: "Dev & Ship" },
  { emoji: "📦", name: "package", keywords: "release bundle ship", category: "Dev & Ship" },
  { emoji: "🤖", name: "robot", keywords: "agent bot ai", category: "Dev & Ship" },
  { emoji: "🧠", name: "brain", keywords: "smart idea think", category: "Dev & Ship" },
  { emoji: "⚠️", name: "warning", keywords: "caution alert", category: "Dev & Ship" },

  { emoji: "😄", name: "smile", keywords: "happy grin laugh", category: "Smileys" },
  { emoji: "😂", name: "joy", keywords: "laugh lol haha", category: "Smileys" },
  { emoji: "😎", name: "sunglasses", keywords: "cool nice", category: "Smileys" },
  { emoji: "🤯", name: "mind blown", keywords: "wow crazy", category: "Smileys" },
  { emoji: "😅", name: "sweat smile", keywords: "phew relief", category: "Smileys" },
  { emoji: "🥳", name: "partying face", keywords: "celebrate", category: "Smileys" },
  { emoji: "😬", name: "grimace", keywords: "awkward yikes", category: "Smileys" },
  { emoji: "🫠", name: "melting", keywords: "tired melt", category: "Smileys" },
];

export interface EmojiPickerPopoverProps {
  onSelect: (emoji: string) => void;
  triggerLabel: string;
  triggerClassName?: string;
  children: React.ReactNode;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  align?: "start" | "center" | "end";
  side?: "top" | "bottom" | "left" | "right";
}

export function EmojiPickerPopover({
  onSelect,
  triggerLabel,
  triggerClassName,
  children,
  open: controlledOpen,
  onOpenChange: controlledOnOpenChange,
  align = "end",
  side = "top",
}: EmojiPickerPopoverProps) {
  const [uncontrolledOpen, setUncontrolledOpen] = React.useState(false);
  const open = controlledOpen ?? uncontrolledOpen;
  const setOpen = controlledOnOpenChange ?? setUncontrolledOpen;

  const [query, setQuery] = React.useState("");
  const [activeIndex, setActiveIndex] = React.useState(0);
  const searchRef = React.useRef<HTMLInputElement | null>(null);

  const filtered = React.useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return EMOJIS;
    return EMOJIS.filter(
      (item) =>
        item.name.includes(q) ||
        item.keywords.includes(q) ||
        item.emoji === q,
    );
  }, [query]);

  React.useEffect(() => {
    setActiveIndex(0);
  }, [query, open]);

  React.useEffect(() => {
    if (open) {
      setQuery("");
      requestAnimationFrame(() => searchRef.current?.focus());
    }
  }, [open]);

  const pick = (emoji: string) => {
    onSelect(emoji);
    setOpen(false);
  };

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={triggerLabel}
        title={triggerLabel}
        className={triggerClassName}
      >
        {children}
      </PopoverTrigger>
      <PopoverContent
        side={side}
        align={align}
        sideOffset={6}
        className="z-[70] w-72 rounded-xl border border-white/12 bg-[#1e2024] p-2.5 text-zinc-100 shadow-2xl shadow-black/70 focus:outline-none"
      >
        <div className="relative mb-2">
          <SearchIcon
            size={13}
            className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-zinc-500"
            aria-hidden="true"
          />
          <input
            ref={searchRef}
            type="text"
            aria-label="Search emojis"
            placeholder="Search emojis…"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowRight") {
                e.preventDefault();
                setActiveIndex((i) => Math.min(filtered.length - 1, i + 1));
              } else if (e.key === "ArrowLeft") {
                e.preventDefault();
                setActiveIndex((i) => Math.max(0, i - 1));
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setActiveIndex((i) => Math.min(filtered.length - 1, i + 8));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActiveIndex((i) => Math.max(0, i - 8));
              } else if (e.key === "Enter" && filtered[activeIndex]) {
                e.preventDefault();
                pick(filtered[activeIndex]!.emoji);
              }
            }}
            className="h-8 w-full rounded-md border border-white/10 bg-[#141619] pl-8 pr-2.5 text-xs text-zinc-100 placeholder:text-zinc-500 outline-none focus:border-white/25"
          />
        </div>

        {filtered.length === 0 ? (
          <div className="py-6 text-center text-xs text-zinc-500">
            No matching emojis
          </div>
        ) : (
          <div
            role="grid"
            aria-label="Emoji picker"
            className="grid max-h-56 grid-cols-8 gap-1 overflow-y-auto pr-0.5"
          >
            {filtered.map((item, idx) => (
              <button
                key={`${item.emoji}-${item.name}`}
                type="button"
                role="gridcell"
                title={`:${item.name.replace(/\s+/g, "_")}:`}
                aria-label={item.name}
                aria-selected={idx === activeIndex}
                onClick={() => pick(item.emoji)}
                onMouseEnter={() => setActiveIndex(idx)}
                className={cn(
                  "flex h-8 w-8 cursor-pointer items-center justify-center rounded-md text-base transition-colors",
                  idx === activeIndex
                    ? "bg-white/15 ring-1 ring-white/25"
                    : "hover:bg-white/10",
                )}
              >
                {item.emoji}
              </button>
            ))}
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
