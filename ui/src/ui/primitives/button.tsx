import type { ComponentProps } from "react";
import { cn } from "@/ui/utils";

const VARIANTS = {
  default: "border-edge bg-raise px-3.5 text-fg not-disabled:hover:border-wire desktop:px-3",
  primary: "border-amber bg-amber px-5 font-semibold text-on-amber not-disabled:hover:opacity-90",
  danger: "border-bin bg-bin px-5 font-semibold text-on-amber not-disabled:hover:opacity-90",
  link: "border-transparent px-1 text-link not-disabled:hover:underline",
};

type Variant = keyof typeof VARIANTS;
type ButtonProps = ComponentProps<"button"> & { variant?: Variant };

export const buttonLook = (variant: Variant = "default", className?: string) =>
  cn(
    "inline-flex h-11 items-center justify-center gap-2 rounded-[5px] border text-sm disabled:opacity-60 aria-disabled:cursor-default aria-disabled:opacity-60 motion-safe:transition-colors tablet:h-10 tablet:text-[13px] desktop:h-[30px] desktop:text-xs",
    VARIANTS[variant],
    className,
  );

export function Button({ className, variant, type = "button", ...props }: ButtonProps) {
  return <button type={type} className={buttonLook(variant, className)} {...props} />;
}
