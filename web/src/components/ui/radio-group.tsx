import type { ComponentProps } from "react"
import * as RadioPrimitive from "@ui-sdk/react/radio"
import { cn } from "cn"

function RadioGroup<T extends string = string>({
  className,
  ...props
}: Omit<ComponentProps<typeof RadioPrimitive.RadioGroup<T>>, "className"> & {
  className?: string
}) {
  return (
    <RadioPrimitive.RadioGroup
      className={cn("grid gap-2", className)}
      {...props}
    />
  )
}

function RadioGroupItem({
  className,
  ...props
}: Omit<ComponentProps<typeof RadioPrimitive.Radio>, "className"> & {
  className?: string
}) {
  return (
    <RadioPrimitive.Radio
      className={cn(
        "peer relative inline-flex size-4 shrink-0 items-center justify-center rounded-full border border-input bg-input/30 outline-none transition-colors focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50 data-checked:border-primary data-checked:bg-primary data-checked:text-primary-foreground",
        className
      )}
      {...props}
    >
      <RadioPrimitive.RadioIndicator className="size-1.5 rounded-full bg-current" />
    </RadioPrimitive.Radio>
  )
}

export { RadioGroup, RadioGroupItem }
