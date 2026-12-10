import { useEffect } from "react";
import {
  m,
  useMotionValue,
  useReducedMotion,
  useSpring,
  useTransform,
} from "motion/react";

/**
 * A number that springs to its new value when it changes.
 * Starts at the real value (no count-up from 0 on mount — that reads as
 * decoration, not information) and respects "reduce motion".
 */
export function AnimatedNumber({
  value,
  className,
}: {
  value: number;
  className?: string;
}) {
  const reduce = useReducedMotion();
  const target = useMotionValue(value);
  const spring = useSpring(target, { stiffness: 220, damping: 30, mass: 0.6 });
  const text = useTransform(spring, (v) => Math.round(v).toLocaleString());

  useEffect(() => {
    target.set(value);
  }, [target, value]);

  if (reduce) {
    return <span className={className}>{value.toLocaleString()}</span>;
  }
  return <m.span className={className}>{text}</m.span>;
}
