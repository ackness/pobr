import type { ComponentProps } from "react"
import * as PopoverPrimitive from "@ui-sdk/react/popover"
import { cn } from "cn"

function Popover({
  ...props
}: ComponentProps<typeof PopoverPrimitive.Popover>) {
  return <PopoverPrimitive.Popover {...props} />
}

function PopoverTrigger({
  ...props
}: ComponentProps<typeof PopoverPrimitive.PopoverTrigger>) {
  return <PopoverPrimitive.PopoverTrigger {...props} />
}

function PopoverContent({
  className,
  align = "center",
  alignOffset = 0,
  side = "bottom",
  sideOffset = 4,
  ...props
}: ComponentProps<typeof PopoverPrimitive.PopoverContent>) {
  return (
    <PopoverPrimitive.PopoverContent
      align={align}
      alignOffset={alignOffset}
      side={side}
      sideOffset={sideOffset}
      className={cn(
        "flex w-72 origin-(--transform-origin) flex-col gap-4 rounded-3xl bg-popover p-4 text-sm text-popover-foreground shadow-lg ring-1 ring-foreground/5 outline-hidden duration-100 data-starting-style:opacity-0 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:fill-mode-forwards data-closed:zoom-out-95",
        className
      )}
      {...props}
    />
  )
}

function PopoverTitle({
  className,
  ...props
}: ComponentProps<typeof PopoverPrimitive.PopoverTitle>) {
  return (
    <PopoverPrimitive.PopoverTitle
      className={cn("text-base font-medium", className)}
      {...props}
    />
  )
}

function PopoverDescription({
  className,
  ...props
}: ComponentProps<typeof PopoverPrimitive.PopoverDescription>) {
  return (
    <PopoverPrimitive.PopoverDescription
      className={cn("text-muted-foreground", className)}
      {...props}
    />
  )
}

export {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
}
