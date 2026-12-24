import { cn } from "@/ui/utils";

export function Skeleton({ className }: { className?: string }) {
  return <span aria-hidden className={cn("block h-3 rounded-[3px] bg-raise motion-safe:animate-pulse", className)} />;
}
