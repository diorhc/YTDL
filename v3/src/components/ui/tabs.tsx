import * as React from "react";
import * as TabsPrimitive from "@radix-ui/react-tabs";
import { m } from "motion/react";
import { cn } from "@/lib/utils";

/**
 * Radix Tabs with a sliding active indicator.
 *
 * The root tracks the selected value (controlled or not) and shares it with
 * the triggers; the active trigger renders a `layoutId` pill that motion
 * animates from the previous tab. Each <Tabs> gets its own layout scope via
 * useId, so several tab groups on one page never steal each other's pill.
 */
type TabsCtx = { value: string | undefined; scope: string };
const TabsContext = React.createContext<TabsCtx>({
  value: undefined,
  scope: "tabs",
});

const Tabs = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Root>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.Root>
>(({ value, defaultValue, onValueChange, ...props }, ref) => {
  const scope = React.useId();
  const [inner, setInner] = React.useState(defaultValue);
  const current = value ?? inner;
  const handleChange = React.useCallback(
    (v: string) => {
      setInner(v);
      onValueChange?.(v);
    },
    [onValueChange],
  );
  const ctx = React.useMemo(
    () => ({ value: current, scope }),
    [current, scope],
  );
  return (
    <TabsContext.Provider value={ctx}>
      <TabsPrimitive.Root
        ref={ref}
        value={current}
        onValueChange={handleChange}
        {...props}
      />
    </TabsContext.Provider>
  );
});
Tabs.displayName = TabsPrimitive.Root.displayName;

const TabsList = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.List>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.List>
>(({ className, ...props }, ref) => (
  <TabsPrimitive.List
    ref={ref}
    className={cn(
      "inline-flex h-9 items-center justify-center rounded-lg bg-muted p-1 text-muted-foreground",
      className,
    )}
    {...props}
  />
));
TabsList.displayName = TabsPrimitive.List.displayName;

const indicatorTransition = {
  type: "spring",
  stiffness: 500,
  damping: 40,
  mass: 0.8,
} as const;

const TabsTrigger = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Trigger>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.Trigger>
>(({ className, children, value, ...props }, ref) => {
  const { value: active, scope } = React.useContext(TabsContext);
  const isActive = active === value;
  return (
    <TabsPrimitive.Trigger
      ref={ref}
      value={value}
      className={cn(
        "relative inline-flex items-center justify-center whitespace-nowrap rounded-md px-3 py-1 text-sm font-medium transition-colors duration-150",
        "hover:text-foreground disabled:pointer-events-none disabled:opacity-50 data-[state=active]:text-foreground",
        className,
      )}
      {...props}
    >
      {isActive && (
        <m.span
          layoutId={`${scope}-tab-indicator`}
          transition={indicatorTransition}
          className="absolute inset-0 rounded-[inherit] bg-background shadow-sm"
          aria-hidden
        />
      )}
      <span className="relative z-[1] inline-flex items-center gap-1.5">
        {children}
      </span>
    </TabsPrimitive.Trigger>
  );
});
TabsTrigger.displayName = TabsPrimitive.Trigger.displayName;

const TabsContent = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.Content>
>(({ className, ...props }, ref) => (
  <TabsPrimitive.Content
    ref={ref}
    className={cn("mt-2 focus-visible:outline-none", className)}
    {...props}
  />
));
TabsContent.displayName = TabsPrimitive.Content.displayName;

export { Tabs, TabsList, TabsTrigger, TabsContent };
