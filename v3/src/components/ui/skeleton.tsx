import { cn } from "@/lib/utils";

/** Placeholder block shown while data loads (keeps layout stable, no spinner jump). */
export function Skeleton({ className }: { className?: string }) {
  return (
    <div
      aria-hidden
      className={cn(
        "rounded-md bg-muted animate-pulse motion-reduce:animate-none",
        className,
      )}
    />
  );
}

/** Skeleton shaped like a download / feed row. */
export function RowSkeleton() {
  return (
    <div className="surface-inset flex gap-3 p-3">
      <Skeleton className="h-16 w-24 shrink-0 rounded-xl sm:h-20 sm:w-32" />
      <div className="flex flex-1 flex-col gap-2 pt-1">
        <Skeleton className="h-4 w-3/4" />
        <Skeleton className="h-3 w-1/3" />
        <Skeleton className="mt-auto h-1.5 w-full rounded-full" />
      </div>
    </div>
  );
}
