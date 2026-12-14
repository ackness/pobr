import type { ComponentProps } from "react"
import { Input as InputPrimitive } from "@ui-sdk/react/input"
import { cn } from "cn"

const NATIVE_ONLY_TYPES = new Set(["checkbox", "file", "radio", "range"])

const INPUT_CLASS =
  "h-8 w-full min-w-0 rounded-2xl border border-border bg-input/50 dark:border-input/80 px-2.5 py-1 text-base transition-[color,box-shadow] duration-200 outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-sm file:font-medium file:text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-sm dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40"

function Input({
  className,
  type,
  value,
  defaultValue,
  ...props
}: ComponentProps<"input">) {
  const classes = cn(INPUT_CLASS, className)
  if (type && NATIVE_ONLY_TYPES.has(type)) {
    return (
      <input
        type={type}
        value={value}
        defaultValue={defaultValue}
        data-slot="input"
        className={classes}
        {...props}
      />
    )
  }
  return (
    <InputPrimitive
      type={type}
      value={value === undefined ? undefined : String(value)}
      defaultValue={defaultValue === undefined ? undefined : String(defaultValue)}
      className={classes}
      {...props}
    />
  )
}

export { Input }
