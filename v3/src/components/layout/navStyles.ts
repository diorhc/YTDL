/**
 * Shared look of the navigation on every screen size: the desktop sidebar and
 * the phone bottom bar are the same floating panel with the same items, so
 * they read as one design that only changes orientation.
 */

/** Floating panel that holds the nav items (same surface as cards). */
export const NAV_PANEL = "surface-fill rounded-surface";

/** Snappy spring for the active pill, no overshoot on navigation. */
export const NAV_SPRING = {
  type: "spring",
  stiffness: 520,
  damping: 42,
  mass: 0.8,
} as const;

/** Base classes of a nav item (press feedback, focus ring). */
export const NAV_ITEM =
  "relative rounded-xl outline-none transition-[color,background-color,transform] duration-150 ease-out active:scale-[0.94] motion-reduce:active:scale-100 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background";

export const NAV_ITEM_ACTIVE = "text-primary-foreground";

export const NAV_ITEM_IDLE =
  "text-sidebar-foreground/55 hover:bg-sidebar-foreground/[0.07] hover:text-sidebar-foreground";

/** The sliding pill behind the active item. */
export const NAV_PILL =
  "absolute inset-0 rounded-xl bg-primary shadow-md shadow-primary/25";
