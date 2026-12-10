import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * The one page heading every screen uses, so desktop (sidebar) and mobile
 * (bottom nav) share the same rhythm: title, optional one-line description,
 * optional actions on the end side.
 */
export function PageHeader({
  title,
  description,
  actions,
  className,
}: {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  className?: string;
}) {
  return (
    <header
      className={cn(
        "flex shrink-0 items-start justify-between gap-3 px-4 pb-4 pt-5 sm:px-6 sm:pt-6",
        className,
      )}
    >
      <div className="min-w-0">
        <h1 className="text-2xl font-semibold leading-tight tracking-tight sm:text-[1.75rem]">
          {title}
        </h1>
        {description && (
          <p className="mt-1 text-sm text-muted-foreground [@media(max-height:640px)]:hidden">
            {description}
          </p>
        )}
      </div>
      {actions && (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      )}
    </header>
  );
}
